//! Where entries come from.

use std::{
    ffi::OsString,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant},
};

/// Finds entries and keeps them up to date. Chosen folders and apps are such sources, and one that
/// reads the file table of a whole drive can be added the same way.
pub trait Source: Send {
    /// Runs on a thread of its own until the desk is closed. Delivers the roots first, then
    /// everything below them, then what changes.
    fn run(self: Box<Self>, desk: Desk);
}

/// A folder where a source begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    /// Names it is found by. The first is shown. Without names it is never found itself.
    pub names: Vec<String>,
    /// How far it is from the places people work in. Entries nearer by come first.
    pub distance: u8,
}

/// What a folder holds, in packed memory.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    names: Vec<u16>,
    items: Vec<(u32, Details)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Details {
    pub folder: bool,
    pub size: u64,
    /// Last change in seconds since 1970.
    pub modified: i64,
}

impl Listing {
    pub fn push(&mut self, name: &[u16], details: Details) {
        self.names.extend(name);
        self.items.push((self.names.len() as u32, details));
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&[u16], Details)> {
        let mut begin = 0;
        self.items.iter().map(move |&(end, details)| {
            let name = &self.names[begin..end as usize];
            begin = end as usize;
            (name, details)
        })
    }
}

/// A program of the Start menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// The first name is shown, the app is found by all of them.
    pub names: Vec<String>,
    /// A path or a name in the folder of apps, ready for ShellExecute.
    pub opens: OsString,
}

#[derive(Debug)]
pub enum Delivery {
    /// All roots of the source. Those of an earlier run that are missing here are forgotten.
    Roots(Vec<Root>),
    /// From here to the end everything below these folders is delivered. What was not named by
    /// then no longer exists.
    Begin(Vec<PathBuf>),
    Folder(PathBuf, Listing),
    /// The same for a folder alone. What is named says nothing about the contents of its folders.
    Look(PathBuf, Listing),
    /// The folder stays as it was known.
    Unreadable(PathBuf),
    /// Nothing below the folder is worth finding.
    Shut(PathBuf),
    End,
    Put(PathBuf, Details),
    Gone(PathBuf),
    Renamed(PathBuf, PathBuf),
    /// Everything below a root of apps.
    Apps(PathBuf, Vec<App>),
    /// Everything up to here was delivered. The next run gets these bytes back when the index it
    /// begins with holds all of it.
    Bookmark(Vec<u8>),
}

pub(crate) enum Message {
    From(usize, Delivery),
    /// Somebody left a wish outside of this queue.
    Wish,
}

type Bell = Box<dyn Fn() + Send>;

/// Tells sources about the end of the finder and about wishes to look again.
#[derive(Default)]
pub(crate) struct Signals {
    closed: AtomicBool,
    quiet: Mutex<Option<Instant>>,
    resume: Condvar,
    pub building: AtomicBool,
    /// Some folder could not be reached.
    missing: AtomicBool,
    bells: Mutex<Vec<Bell>>,
}

impl Signals {
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        *self.quiet.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.resume.notify_all();
        self.ring();
    }

    /// Let an input burst finish before taking more work from the first scan.
    pub fn interacting(&self) {
        let mut quiet = self.quiet.lock().unwrap_or_else(PoisonError::into_inner);
        *quiet = Some(Instant::now() + Duration::from_millis(160));
    }

    pub fn yield_to_input(&self) -> bool {
        let mut quiet = self.quiet.lock().unwrap_or_else(PoisonError::into_inner);
        while !self.closed()
            && let Some(until) = *quiet
        {
            let Some(left) = until.checked_duration_since(Instant::now()) else {
                *quiet = None;
                break;
            };
            quiet = self
                .resume
                .wait_timeout(quiet, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        !self.closed()
    }

    pub fn ring(&self) {
        for bell in self
            .bells
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            bell();
        }
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn is_missing_something(&self) -> bool {
        self.missing.load(Ordering::Relaxed)
    }
}

/// Where a source delivers.
#[derive(Clone)]
pub struct Desk {
    pub(crate) source: usize,
    pub(crate) signals: Arc<Signals>,
    pub(crate) keeper: SyncSender<Message>,
    pub(crate) fresh: bool,
    pub(crate) bookmark: Option<Vec<u8>>,
}

impl Desk {
    /// Waits while the index is behind. False when no more deliveries are wanted. The last ones
    /// after the end was called are still taken.
    pub fn deliver(&self, delivery: Delivery) -> bool {
        self.keeper
            .send(Message::From(self.source, delivery))
            .is_ok()
            && !self.closed()
    }

    pub fn closed(&self) -> bool {
        self.signals.closed()
    }

    pub(crate) fn can_scan(&self) -> bool {
        if self.signals.building.load(Ordering::Acquire) {
            self.signals.yield_to_input()
        } else {
            !self.closed()
        }
    }

    /// Tells whether asking again could bring back a folder that could not be reached.
    pub(crate) fn tell_missing(&self, missing: bool) {
        self.signals.missing.store(missing, Ordering::Relaxed);
    }

    /// Whether the index began empty, so that somebody may be waiting for the first entries.
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// What the source left in [`Delivery::Bookmark`] the last time.
    pub fn bookmark(&self) -> Option<&[u8]> {
        self.bookmark.as_deref()
    }

    /// The bell rings when the desk closes, before the index is saved, and when somebody asks to look
    /// for lost folders again.
    pub fn on_ring(&self, bell: impl Fn() + Send + 'static) {
        let mut bells = self
            .signals
            .bells
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bells.push(Box::new(bell));
    }
}
