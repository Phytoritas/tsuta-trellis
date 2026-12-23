use crate::{api::*, scan};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::Globalization::{NormalizationC, NormalizeString};

#[derive(Default)]
pub(crate) struct Slot(Arc<AtomicU64>);
#[derive(Clone)]
pub(crate) struct Ticket {
    slot: Arc<AtomicU64>,
    pub id: u64,
}
impl Slot {
    pub fn replace(&self) -> Ticket {
        Ticket {
            slot: self.0.clone(),
            id: self.0.fetch_add(1, Ordering::Relaxed) + 1,
        }
    }
    pub fn cancel(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Ticket {
    pub fn current(&self) -> bool {
        self.id == self.slot.load(Ordering::Relaxed)
    }
}

// Iterative traversal bounds handle use even when reading a very deep tree.
fn walk(
    root: PathBuf,
    hidden: bool,
    ticket: &Ticket,
    gate: &Arc<crate::gate::Gate>,
    mut visit: impl FnMut(&Path, Option<Entry>, bool),
) {
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        if !ticket.current() {
            return;
        }
        let Ok(lease) = gate.enter(&dir, None) else {
            continue;
        };
        let result = scan::visit(&dir, |e, _| {
            if !ticket.current() || lease.cancelled() {
                return false;
            }
            if hidden || !e.hidden {
                if e.folder && !e.link && !e.online_only {
                    stack.push(dir.join(&e.name));
                }
                visit(&dir, Some(e), false);
            }
            true
        });
        if result.is_ok() && !lease.cancelled() {
            visit(&dir, None, false);
        }
    }
    if ticket.current() {
        visit(Path::new(""), None, true);
    }
}

pub(super) fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let raw: Vec<_> = text.encode_utf16().collect();
    let mut buf = vec![0; raw.len() * 3 + 8];
    let n = unsafe { NormalizeString(NormalizationC, &raw, Some(&mut buf)) };
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize]).to_lowercase()
    } else {
        text.to_lowercase()
    }
}

pub(crate) fn totals(
    path: PathBuf,
    ticket: &Ticket,
    gate: &Arc<crate::gate::Gate>,
    mut emit: impl FnMut(PreviewBody),
) {
    let mut counts = FolderTotals::default();
    let mut last = Instant::now();
    emit(PreviewBody::Folder(counts));
    walk(path, true, ticket, gate, |_, entry, complete| {
        if let Some(entry) = entry {
            if entry.folder {
                counts.folders += 1;
            } else {
                counts.files += 1;
                counts.bytes = counts.bytes.saturating_add(entry.size);
            }
        }
        if complete || last.elapsed() >= Duration::from_millis(150) {
            counts.complete = complete;
            emit(PreviewBody::Folder(counts));
            last = Instant::now();
        }
    });
}
