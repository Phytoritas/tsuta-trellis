//! Compute subfolder totals with bounded concurrency. Events carry only the
//! changed rows so a single slow branch cannot force copies of all its siblings.
use crate::{
    Sink,
    api::*,
    gate::Gate,
    scan,
    tree::{self, Ticket},
};
use std::{
    collections::{HashMap, VecDeque},
    ffi::OsString,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc::*},
    time::{Duration, Instant},
};

pub fn run(folder: PathBuf, ticket: Ticket, sink: Sink, gate: Arc<Gate>) {
    let mut roots = VecDeque::new();
    let mut own = FolderTotals {
        complete: true,
        ..Default::default()
    };
    if let Ok(lease) = gate.enter(&folder, None)
        && scan::attributes(&folder).is_some_and(|attr| !scan::offline(attr))
    {
        let _ = scan::visit(&folder, |entry, _| {
            if !ticket.current() || lease.cancelled() {
                return false;
            }
            if entry.folder {
                own.folders += 1;
            } else {
                own.files += 1;
                own.bytes = own.bytes.saturating_add(entry.size);
            }
            if entry.folder && !entry.link && !entry.online_only {
                roots.push_back(entry.name)
            }
            true
        });
    }
    let n = roots.len().min(4);
    let roots = Arc::new(Mutex::new(roots));
    let (ticket, folder) = (Arc::new(ticket), Arc::new(folder));
    let (tx, rx) = channel();
    for _ in 0..n {
        let (tx, roots, gate, ticket, base) = (
            tx.clone(),
            roots.clone(),
            gate.clone(),
            ticket.clone(),
            folder.clone(),
        );
        crate::worker("weigh", move || {
            while ticket.current() {
                let Some(name) = roots.lock().unwrap().pop_front() else {
                    break;
                };
                tree::totals(base.join(&name), &ticket, &gate, |p| {
                    if let PreviewBody::Folder(value) = p
                        && (value.complete || value.files != 0 || value.folders != 0)
                    {
                        let _ = tx.send((name.clone(), value));
                    }
                });
            }
        });
    }
    drop(tx);
    let mut changed = HashMap::from([(OsString::new(), own)]);
    let mut last = Instant::now();
    while ticket.current() {
        let mut done = false;
        let timeout = Duration::from_millis(110).saturating_sub(last.elapsed());
        match rx.recv_timeout(timeout) {
            Ok((name, counts)) => {
                changed.insert(name, counts);
            }
            Err(RecvTimeoutError::Disconnected) => done = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if done || last.elapsed() >= Duration::from_millis(110) {
            if (done || !changed.is_empty()) && ticket.current() {
                sink(FilesEvent::Weights {
                    id: WeighId(ticket.id),
                    folder: (*folder).clone(),
                    weights: changed.drain().collect(),
                    complete: done,
                });
            }
            if done {
                break;
            }
            last = Instant::now();
        }
    }
}
