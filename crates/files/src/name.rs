//! Directory reads dominate tree traversal. Keep a small number in flight,
//! and compare ASCII names in-place without allocating a normalized String.
use crate::{
    Sink,
    api::*,
    gate::Gate,
    scan,
    tree::{Ticket, fold},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::*},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Batch {
    // Where the children stand in the queue.
    level: usize,
    children: Vec<PathBuf>,
    hits: Vec<Found>,
    read: u64,
    finished: bool,
}

/// Folders that wait to be read. Whoever looks for a name mostly means one near the start, so those levels go
/// first. Further down the newest folder is next, which keeps the queue short in a very large tree.
#[derive(Default)]
struct Queue([VecDeque<PathBuf>; Queue::NEAR + 1]);

impl Queue {
    const NEAR: usize = 6;

    fn push(&mut self, level: usize, folders: Vec<PathBuf>) {
        self.0[level.min(Self::NEAR)].extend(folders);
    }

    /// Some folders of one level, and which level that is.
    fn take(&mut self) -> Option<(usize, Vec<PathBuf>)> {
        let level = self.0.iter().position(|folders| !folders.is_empty())?;
        let folders = &mut self.0[level];
        let count = folders.len().div_ceil(4).min(16);
        let taken = match level {
            Self::NEAR => folders.split_off(folders.len() - count),
            _ => folders.drain(..count).collect(),
        };
        Some((level, taken.into()))
    }
}

fn matches(entry: &Entry, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let name = entry.name.as_encoded_bytes();
    if name.is_ascii() {
        return words.iter().all(|word| {
            name.windows(word.len())
                .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
        });
    }
    let name = fold(&entry.name.to_string_lossy());
    words.iter().all(|w| name.contains(w))
}
struct Reader {
    ticket: Arc<Ticket>,
    gate: Arc<Gate>,
    hidden: bool,
    words: Arc<Vec<String>>,
    output: Sender<Batch>,
}
impl Reader {
    fn read(&self, dir: &Path, results: &mut Batch) {
        let Ok(lease) = self.gate.enter(dir, None) else {
            return;
        };
        let result = scan::visit(dir, |entry, _| {
            if !self.ticket.current() || lease.cancelled() {
                return false;
            }
            if !self.hidden && entry.hidden {
                return true;
            }
            if entry.folder && !entry.link && !entry.online_only {
                results.children.push(dir.join(&entry.name))
            }
            if matches(&entry, &self.words) {
                results.hits.push(Found {
                    folder: dir.to_owned(),
                    entry,
                    place: None,
                });
                if results.hits.len() >= 4096 {
                    let rest = Batch {
                        level: results.level,
                        ..Batch::default()
                    };
                    let _ = self.output.send(std::mem::replace(results, rest));
                }
            }
            true
        });
        if result.is_ok() && !lease.cancelled() {
            results.read += 1
        }
    }
}
pub fn run(root: PathBuf, text: String, hidden: bool, ticket: Ticket, sink: Sink, gate: Arc<Gate>) {
    let id = SearchId(ticket.id);
    let words: Arc<Vec<String>> = Arc::new(text.split_whitespace().map(fold).collect());
    let ticket = Arc::new(ticket);
    let (tx, rx) = channel::<Batch>();
    let (dispatch, work) = channel::<(usize, Vec<PathBuf>)>();
    let inbox = Arc::new(Mutex::new(work));
    for _ in 0..4 {
        let reader = Reader {
            ticket: ticket.clone(),
            gate: gate.clone(),
            hidden,
            words: words.clone(),
            output: tx.clone(),
        };
        let inbox = inbox.clone();
        crate::worker("name", move || {
            while reader.ticket.current() {
                let Ok((level, dirs)) = inbox.lock().unwrap().recv() else {
                    break;
                };
                let mut results = Batch {
                    level: level + 1,
                    ..Batch::default()
                };
                for dir in dirs {
                    if !reader.ticket.current() {
                        return;
                    }
                    reader.read(&dir, &mut results);
                }
                results.finished = true;
                if reader.output.send(results).is_err() {
                    return;
                }
            }
        });
    }
    drop(inbox);
    drop(tx);
    let mut pending = Queue::default();
    pending.push(0, vec![root]);
    let mut inflight = 0;
    let mut folders_read = 0;
    let mut found = Vec::new();
    let mut last = Instant::now();
    let mut sent = false;
    let interval = Duration::from_millis(105);
    while ticket.current() {
        while inflight < 12
            && let Some(next) = pending.take()
        {
            if dispatch.send(next).is_err() {
                return;
            }
            inflight += 1;
        }
        let complete = inflight == 0;
        if complete || last.elapsed() >= interval {
            if sent && complete {
                std::thread::sleep(interval.saturating_sub(last.elapsed()))
            }
            if !ticket.current() {
                return;
            }
            sink(FilesEvent::Search {
                id,
                found: std::mem::take(&mut found),
                folders_read,
                complete,
            });
            if complete {
                return;
            }
            sent = true;
            last = Instant::now();
        }
        match rx.recv_timeout(interval.saturating_sub(last.elapsed())) {
            Ok(mut batch) => {
                if batch.finished {
                    inflight -= 1
                }
                folders_read += batch.read;
                found.append(&mut batch.hits);
                pending.push(batch.level, batch.children);
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[test]
fn folders_near_the_start_are_read_first() {
    let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    let mut queue = Queue::default();
    queue.push(20, paths(&["deep 1", "deep 2"]));
    queue.push(1, paths(&["a", "b"]));
    queue.push(2, paths(&["a\\c"]));
    let order: Vec<_> = std::iter::from_fn(|| queue.take()).collect();
    let expected = [
        (1, "a"),
        (1, "b"),
        (2, "a\\c"),
        (Queue::NEAR, "deep 2"),
        (Queue::NEAR, "deep 1"),
    ];
    assert_eq!(order, expected.map(|(level, name)| (level, paths(&[name]))));
}
