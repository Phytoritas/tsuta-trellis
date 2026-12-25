//! Reads folders on a few threads of low priority.

use crate::{
    disk::{self, Buffer, Contents, join, path_buf},
    folders::Plan,
    index::{Wide, starts_with_path},
    journal::{self, Mark},
    source::{Delivery, Desk},
};
use std::sync::{
    Condvar, Mutex, PoisonError,
    atomic::{AtomicU64, Ordering},
};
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
    /// Roots already gone before a scan began.
    pub gone: Vec<Wide>,
    /// Journal positions taken before the first directory was read.
    pub first: Vec<Mark>,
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
        self.whole.is_empty() && self.since.is_empty() && self.gone.is_empty()
    }

    pub fn run(self, plan: &Plan, desk: &Desk) {
        set_priority(THREAD_PRIORITY_BELOW_NORMAL);
        let mut whole = self.whole;
        let mut touched = Vec::new();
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
            touched.extend(changes.touched);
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
                // A containing tree never includes a nested root. Neither can
                // replace the other when a folder arrived while we were away.
                if plan.holds(&folder) && !plan.is_root(&folder) {
                    let root = plan.root_of(&folder);
                    if !whole.iter().any(|known| {
                        plan.root_of(known) == root && starts_with_path(&folder, known)
                    }) {
                        whole.push(folder);
                    }
                }
            }
        }
        // A journal fallback can request even an unavailable root. It must
        // stay gone, rather than become a kept, unreadable directory.
        if !self.gone.is_empty() {
            let available = |path: &Wide| {
                plan.root_of(path)
                    .is_none_or(|root| !self.gone.contains(&plan.roots[root]))
            };
            touched.retain(available);
            whole.retain(available);
        }
        // A resumed pass must stay open through both journal replay and the remaining trees.
        let paths = whole
            .iter()
            .chain(&self.gone)
            .map(|path| path_buf(path))
            .collect();
        if desk.closed() || !desk.deliver(Delivery::Begin(paths)) {
            return;
        }
        let mut buffer = Buffer::new();
        for folder in touched.iter().filter(|folder| plan.holds(folder)) {
            if !desk.can_scan() {
                return;
            }
            if whole.iter().any(|known| {
                starts_with_path(folder, known) && plan.root_of(known) == plan.root_of(folder)
            }) {
                continue;
            }
            if let Ok((delivery, _)) = read_one(plan, folder, &mut buffer) {
                desk.deliver(match delivery {
                    Delivery::Folder(path, listing) => Delivery::Look(path, listing),
                    other => other,
                });
            }
        }
        if whole.is_empty() {
            desk.deliver(Delivery::End);
        } else {
            read_whole(plan, desk, whole, &self.first);
        }
    }
}

/// Folders still to be read, and how many threads are reading one that may add more.
type Queue = Mutex<(Vec<Wide>, usize)>;

fn read_whole(plan: &Plan, desk: &Desk, mut folders: Vec<Wide>, first: &[Mark]) {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    // The first time somebody may be waiting. Later nothing else should notice. More threads than
    // this only wait for each other, because every folder passes the virus scanner.
    let (threads, priority) = if desk.is_fresh() {
        ((cores / 2).clamp(1, 4), THREAD_PRIORITY_BELOW_NORMAL)
    } else {
        ((cores / 4).clamp(1, 2), THREAD_MODE_BACKGROUND_BEGIN)
    };
    let mut complete = 0u64;
    if !first.is_empty() && plan.roots.len() <= 64 {
        for (number, root) in plan.roots.iter().enumerate() {
            if folders.contains(root)
                && journal::is_direct(root)
                && journal::drive_of(root)
                    .is_some_and(|drive| journal::mark_for(first, &drive).is_some())
            {
                complete |= 1 << number;
            }
        }
    }
    let missed = AtomicU64::new(0);
    // They are taken from the end, and the roots people work in are named first.
    folders.reverse();
    let queue: Queue = Mutex::new((folders, 0));
    let more = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let thread = std::thread::Builder::new().stack_size(1 << 18);
            let _ = thread.spawn_scoped(scope, || {
                set_priority(priority);
                read_queue(plan, desk, &queue, &more, &missed);
            });
        }
    });
    let (unread, busy) = queue.into_inner().unwrap_or_else(PoisonError::into_inner);
    if busy != 0 {
        return;
    }
    if unread.is_empty() && !desk.closed() {
        desk.deliver(Delivery::End);
    } else if complete != 0 && desk.closed() {
        // Only complete roots may use the journal. A partly read tree starts again,
        // as do roots on redirected paths and drives without a usable journal.
        complete &= !missed.into_inner();
        for path in unread {
            let Some(number) = plan.root_of(&path) else {
                return;
            };
            complete &= !(1 << number);
        }
        if complete != 0 {
            let mut partial = journal::PARTIAL.to_vec();
            partial.extend(journal::write(plan.number(), !complete, first));
            desk.deliver(Delivery::Bookmark(partial));
        }
    }
}

fn read_queue(plan: &Plan, desk: &Desk, queue: &Queue, more: &Condvar, missed: &AtomicU64) {
    let mut buffer = Buffer::new();
    loop {
        if !desk.can_scan() {
            more.notify_all();
            return;
        }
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
        if matches!(delivery, Delivery::Unreadable(_)) {
            let bit = plan
                .root_of(&folder)
                .map_or(u64::MAX, |number| 1 << (number % 64));
            missed.fetch_or(bit, Ordering::Relaxed);
        }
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
