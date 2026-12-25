//! Reads folders on a few threads of low priority.

use crate::{
    disk::{self, Buffer, Contents, join, path_buf},
    folders::Plan,
    index::{Wide, starts_with_path},
    journal::{self, Mark},
    source::{Delivery, Desk},
};
use std::sync::{Condvar, Mutex, PoisonError};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_PRIORITY,
    THREAD_PRIORITY_BELOW_NORMAL,
};

/// What is to be read.
#[derive(Default)]
pub(crate) struct Job {
    /// Folders with everything below them.
    pub whole: Vec<Wide>,
    /// Drives where only the changes after a mark are of interest.
    pub since: Vec<Mark>,
}

/// Adds a folder, unless one around it is there already.
pub(crate) fn want(folders: &mut Vec<Wide>, path: Wide) {
    if !folders.iter().any(|known| starts_with_path(&path, known)) {
        folders.retain(|known| !starts_with_path(known, &path));
        folders.push(path);
    }
}

fn set_priority(priority: THREAD_PRIORITY) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), priority);
    }
}

impl Job {
    pub fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.since.is_empty()
    }

    pub fn run(self, plan: &Plan, desk: &Desk) {
        set_priority(THREAD_PRIORITY_BELOW_NORMAL);
        let mut whole = self.whole;
        for mark in &self.since {
            let wanted = |path: &[u16]| {
                plan.holds(path) || plan.roots.iter().any(|root| starts_with_path(root, path))
            };
            let Some(changes) = journal::since(mark, &|| desk.closed(), &wanted) else {
                let drive =
                    |root: &&Wide| journal::drive_of(root).is_some_and(|drive| drive == mark.drive);
                for root in plan.roots.iter().filter(drive) {
                    // Roots inside of others are left out there, so each is read by itself.
                    if !whole.contains(root) {
                        whole.push(root.clone());
                    }
                }
                continue;
            };
            let mut buffer = Buffer::new();
            desk.deliver(Delivery::Begin(Vec::new()));
            for folder in changes.touched.iter().filter(|folder| plan.holds(folder)) {
                if desk.closed() {
                    return;
                }
                if let Ok((delivery, _)) = read_one(plan, folder, &mut buffer) {
                    desk.deliver(match delivery {
                        Delivery::Folder(path, listing) => Delivery::Look(path, listing),
                        other => other,
                    });
                }
            }
            desk.deliver(Delivery::End);
            for folder in changes.arrived {
                // Each root is read by itself, also one that came with a folder around it.
                for root in plan
                    .roots
                    .iter()
                    .filter(|root| starts_with_path(root, &folder))
                {
                    if !whole.contains(root) {
                        whole.push(root.clone());
                    }
                }
                if plan.holds(&folder) && !plan.is_root(&folder) {
                    want(&mut whole, folder);
                }
            }
        }
        if !whole.is_empty() && !desk.closed() {
            read_whole(plan, desk, whole);
        }
    }
}

/// Folders still to be read, and how many threads are reading one that may add more.
type Queue = Mutex<(Vec<Wide>, usize)>;

fn read_whole(plan: &Plan, desk: &Desk, mut folders: Vec<Wide>) {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    // The first time somebody may be waiting. Later nothing else should notice. More threads than
    // this only wait for each other, because every folder passes the virus scanner.
    let (threads, priority) = if desk.is_fresh() {
        ((cores / 2).clamp(1, 4), THREAD_PRIORITY_BELOW_NORMAL)
    } else {
        ((cores / 4).clamp(1, 2), THREAD_MODE_BACKGROUND_BEGIN)
    };
    desk.deliver(Delivery::Begin(
        folders.iter().map(|path| path_buf(path)).collect(),
    ));
    // They are taken from the end, and the roots people work in are named first.
    folders.reverse();
    let queue: Queue = Mutex::new((folders, 0));
    let more = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let thread = std::thread::Builder::new().stack_size(1 << 18);
            let _ = thread.spawn_scoped(scope, || {
                set_priority(priority);
                read_queue(plan, desk, &queue, &more);
            });
        }
    });
    let unread = queue.into_inner().unwrap_or_else(PoisonError::into_inner).0;
    // Without the end nothing is taken for missing.
    if unread.is_empty() && !desk.closed() {
        desk.deliver(Delivery::End);
    }
}

fn read_queue(plan: &Plan, desk: &Desk, queue: &Queue, more: &Condvar) {
    let mut buffer = Buffer::new();
    loop {
        let folder = {
            let mut waiting = queue.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if desk.closed() {
                    more.notify_all();
                    return;
                }
                if let Some(folder) = waiting.0.pop() {
                    waiting.1 += 1;
                    break folder;
                }
                if waiting.1 == 0 {
                    more.notify_all();
                    return;
                }
                waiting = more.wait(waiting).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let (delivery, mut next) = read_one(plan, &folder, &mut buffer)
            .unwrap_or_else(|_| (Delivery::Unreadable(path_buf(&folder)), Vec::new()));
        desk.deliver(delivery);
        let mut waiting = queue.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.1 -= 1;
        waiting.0.append(&mut next);
        more.notify_all();
    }
}

/// Reads one folder and names those below it.
fn read_one(
    plan: &Plan,
    folder: &[u16],
    buffer: &mut Buffer,
) -> windows::core::Result<(Delivery, Vec<Wide>)> {
    let path = path_buf(folder);
    let elsewhere = |name: &[u16]| plan.is_root(&join(folder, name));
    Ok(match disk::list(folder, &plan.rules, elsewhere, buffer)? {
        Contents::Kept(listing, below) => (
            Delivery::Folder(path, listing),
            below.iter().map(|name| join(folder, name)).collect(),
        ),
        // Somebody chose this folder, whatever a mark in it says.
        Contents::Shut if plan.is_root(folder) => (Delivery::Unreadable(path), Vec::new()),
        Contents::Shut => (Delivery::Shut(path), Vec::new()),
    })
}
