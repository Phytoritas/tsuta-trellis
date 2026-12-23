//! Gather tagged items without walking their subtrees. Each volume owns an
//! ordered subsequence of the input and can publish independently.
use crate::{Sink, api::*, gate::Gate, scan, tree::Ticket, worker};
use std::{
    collections::HashMap,
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Component, Path, PathBuf, Prefix},
    sync::{Arc, mpsc},
};
use windows::Win32::UI::WindowsAndMessaging::CharUpperBuffW;

fn upper(mut units: Vec<u16>) -> Vec<u16> {
    if !units.is_empty() {
        unsafe {
            CharUpperBuffW(&mut units);
        }
    }
    units
}
pub(super) fn volume(path: &Path) -> Vec<u16> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Vec::new();
    };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            vec![letter.to_ascii_uppercase() as u16]
        }
        Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share) => upper(
            host.encode_wide()
                .chain([92])
                .chain(share.encode_wide())
                .collect(),
        ),
        _ => upper(prefix.as_os_str().encode_wide().collect()),
    }
}

#[derive(Default)]
struct Batch {
    found: Vec<Found>,
    folders: u64,
}

pub(crate) fn run(paths: Vec<PathBuf>, ticket: Ticket, gate: Arc<Gate>, sink: Sink) {
    let mut groups: HashMap<Vec<u16>, Vec<PathBuf>> = HashMap::new();
    for path in paths {
        if !ticket.current() {
            return;
        }
        if path
            .file_name()
            .is_none_or(|name| name.encode_wide().any(|c| matches!(c, 0 | 42 | 63)))
        {
            continue;
        }
        groups.entry(volume(&path)).or_default().push(path);
    }
    let count = groups.len();
    let ticket = Arc::new(ticket);
    let (tx, rx) = mpsc::channel();
    for paths in groups.into_values() {
        if !ticket.current() {
            return;
        }
        let (gate, ticket, tx) = (gate.clone(), ticket.clone(), tx.clone());
        worker("gather-volume", move || {
            let _ = tx.send(collect(paths, &ticket, &gate));
        });
    }
    drop(tx);
    publish(rx, count, &ticket, &sink);
}

fn publish(rx: mpsc::Receiver<Batch>, mut remaining: usize, ticket: &Ticket, sink: &Sink) {
    let id = SearchId(ticket.id);
    let mut folders_read = 0;
    for batch in rx {
        if !ticket.current() {
            return;
        }
        folders_read += batch.folders;
        remaining -= 1;
        if !batch.found.is_empty() || remaining == 0 {
            sink(FilesEvent::Search {
                id,
                found: batch.found,
                folders_read,
                complete: remaining == 0,
            });
        }
        if remaining == 0 {
            return;
        }
    }
    // Empty input, or a worker that could not deliver its result.
    if ticket.current() {
        sink(FilesEvent::Search {
            id,
            found: Vec::new(),
            folders_read,
            complete: true,
        });
    }
}

fn collect(paths: Vec<PathBuf>, ticket: &Ticket, gate: &Arc<Gate>) -> Batch {
    let mut folders: HashMap<&Path, Vec<usize>> = HashMap::new();
    for (i, path) in paths.iter().enumerate() {
        if !ticket.current() {
            return Batch::default();
        }
        if let Some(folder) = path.parent() {
            folders.entry(folder).or_default().push(i);
        }
    }
    let mut entries = vec![None; paths.len()];
    let mut read = 0;
    for (folder, indices) in folders {
        if !ticket.current() {
            return Batch::default();
        }
        let Ok(lease) = gate.enter(folder, None) else {
            continue;
        };
        let mut answered = false;
        // Avoid enumerating a huge directory for a few tags. For a dense set
        // pay for one sequential directory scan, including on remote shares.
        if indices.len() < 8 {
            for i in indices {
                if !ticket.current() || lease.cancelled() {
                    break;
                }
                entries[i] = scan::named(&paths[i]);
                answered |= entries[i].is_some();
            }
        } else {
            let mut wanted: HashMap<Vec<u16>, Vec<usize>> = HashMap::new();
            for i in indices {
                let name = paths[i].file_name().unwrap_or(OsStr::new(""));
                wanted
                    .entry(upper(name.encode_wide().collect()))
                    .or_default()
                    .push(i);
            }
            answered = scan::visit(folder, |entry, name| {
                if !ticket.current() || lease.cancelled() {
                    return false;
                }
                if let Some(matches) = wanted.get(&upper(name.to_vec())) {
                    for &i in matches {
                        // Preserve exact matches on case-sensitive directories.
                        if entries[i].is_none() || paths[i].file_name() == Some(&entry.name) {
                            entries[i] = Some(entry.clone());
                        }
                    }
                }
                true
            })
            .is_ok();
        }
        read += u64::from(answered && !lease.cancelled());
    }
    let found = paths
        .into_iter()
        .zip(entries)
        .filter_map(|(mut folder, entry)| {
            folder.pop();
            Some(Found {
                place: None,
                folder,
                entry: entry?,
            })
        })
        .collect();
    Batch {
        found,
        folders: read,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Slot;

    #[test]
    fn late_volume_after_cancel_or_replacement_cannot_publish() {
        for replace in [false, true] {
            let slot = Slot::default();
            let ticket = slot.replace();
            let (tx, rx) = mpsc::channel();
            let (notify, events) = mpsc::channel();
            let sink: Sink = Arc::new(move |e| {
                notify.send(e).unwrap();
            });
            let worker = std::thread::spawn(move || publish(rx, 2, &ticket, &sink));
            let hit = Found {
                place: None,
                folder: PathBuf::from(r"C:\"),
                entry: Entry {
                    name: "fast".into(),
                    folder: false,
                    size: 1,
                    modified: FileTime(0),
                    created: FileTime(0),
                    attributes: 0,
                    hidden: false,
                    link: false,
                    online_only: false,
                },
            };
            tx.send(Batch {
                found: vec![hit],
                folders: 1,
            })
            .unwrap();
            assert!(
                matches!(events.recv_timeout(std::time::Duration::from_secs(2)).unwrap(),FilesEvent::Search{complete:false,folders_read:1,found,..} if found.len()==1)
            );
            if replace {
                let _ = slot.replace();
            } else {
                slot.cancel();
            }
            tx.send(Batch::default()).unwrap();
            drop(tx);
            worker.join().unwrap();
            assert!(events.try_recv().is_err());
        }
    }
}
