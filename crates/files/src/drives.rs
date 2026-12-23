use crate::{
    Sink,
    api::*,
    scan::{terminated, wide},
    worker,
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, mpsc},
};
use trellis_words::words;
use windows::{
    Win32::{NetworkManagement::WNet::WNetGetConnectionW, Storage::FileSystem::*},
    core::{PCWSTR, PWSTR},
};

fn initial(letter: char, system: char) -> Drive {
    let kind = if letter == system {
        DriveKind::System
    } else {
        DriveKind::Fixed
    };
    Drive {
        letter,
        root: PathBuf::from(format!(r"{letter}:\")),
        label: label(kind).to_owned(),
        kind,
        ready: false,
        capacity: 0,
        free: 0,
        target: None,
    }
}
fn label(kind: DriveKind) -> &'static str {
    match kind {
        DriveKind::System | DriveKind::Fixed => words().local_disk,
        DriveKind::Removable => words().removable,
        DriveKind::Network => words().network,
        DriveKind::Optical => words().optical,
        DriveKind::Cloud => words().cloud,
        DriveKind::Linked => words().linked,
    }
}
fn inspect(mut d: Drive) -> Drive {
    let letter = wide(format!("{}:", d.letter).as_ref());
    let root = wide(d.root.as_os_str());
    let mut buf = vec![0; 32768];
    let mut name = [0; 261];
    let mut fs = [0; 261];
    let r = PCWSTR(root.as_ptr());
    let l = PCWSTR(letter.as_ptr());
    unsafe {
        QueryDosDeviceW(l, Some(&mut buf));
        let device = terminated(&buf);
        if let Some(target) = device.strip_prefix(&[92, 63, 63, 92]) {
            d.kind = DriveKind::Linked;
            d.target = Some(PathBuf::from(OsString::from_wide(target)));
        } else {
            d.kind = match GetDriveTypeW(r) {
                2 => DriveKind::Removable,
                4 => DriveKind::Network,
                5 => DriveKind::Optical,
                _ => d.kind,
            };
        }
        let volume =
            GetVolumeInformationW(r, Some(&mut name), None, None, None, Some(&mut fs)).is_ok();
        let space = GetDiskFreeSpaceExW(r, Some(&mut d.free), Some(&mut d.capacity), None).is_ok();
        d.ready = volume || space;
        let name = String::from_utf16_lossy(terminated(&name));
        let cloud = [
            name.as_str(),
            &String::from_utf16_lossy(device),
            &String::from_utf16_lossy(terminated(&fs)),
        ]
        .iter()
        .any(|v| {
            let s = v.to_ascii_lowercase();
            s.contains("google drive")
                || s.contains("googledrive")
                || s.contains("drivefs")
                || s.contains("google 드라이브")
        });
        if cloud && d.kind != DriveKind::Linked {
            d.kind = DriveKind::Cloud;
        }
        d.label = if name.is_empty() || d.kind == DriveKind::Linked {
            label(d.kind).to_owned()
        } else {
            name
        };
        if d.kind == DriveKind::Network {
            let mut len = buf.len() as u32;
            if WNetGetConnectionW(l, Some(PWSTR(buf.as_mut_ptr())), &mut len).is_ok() {
                d.target = Some(PathBuf::from(OsString::from_wide(terminated(&buf))));
            }
        }
    }
    d
}

// Serialize mask changes and publication, but never wait here for a drive.
// Every inspection has a unique ticket, including after a letter is reused.
enum Request {
    All,
    One(char),
    Inspected(u64, Drive),
    Stop,
}
pub(crate) struct Controller(mpsc::Sender<Request>);
impl Drop for Controller {
    fn drop(&mut self) {
        let _ = self.0.send(Request::Stop);
    }
}
impl Controller {
    pub fn all(&self) {
        let _ = self.0.send(Request::All);
    }
    pub fn one(&self, letter: char) {
        let _ = self.0.send(Request::One(letter.to_ascii_uppercase()));
    }

    pub fn start(sink: Sink) -> Self {
        Self::with_probes(
            sink,
            || unsafe { GetLogicalDrives() },
            |ticket, drive, tx| {
                worker("volume", move || {
                    let _ = tx.send(Request::Inspected(ticket, inspect(drive)));
                });
            },
        )
    }

    fn with_probes(
        sink: Sink,
        mask: impl Fn() -> u32 + Send + 'static,
        launch: impl Fn(u64, Drive, mpsc::Sender<Request>) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let replies = tx.clone();
        worker("drives", move || {
            let system = std::env::var("SystemDrive")
                .ok()
                .and_then(|s| s.chars().next())
                .unwrap_or('C')
                .to_ascii_uppercase();
            let mut table = Table::new(system);
            let publish = |table: &Table| {
                let all = table.snapshot();
                let _ = catch_unwind(AssertUnwindSafe(|| sink(FilesEvent::Drives(all))));
            };
            let schedule = |table: &mut Table, letter| {
                if let Some((ticket, drive)) = table.begin(letter) {
                    launch(ticket, drive, replies.clone());
                }
            };
            for request in rx {
                match request {
                    Request::All => {
                        if table.update_mask(mask()) {
                            publish(&table);
                        }
                        for letter in 'A'..='Z' {
                            schedule(&mut table, letter);
                        }
                    }
                    Request::One(letter) => schedule(&mut table, letter),
                    Request::Inspected(ticket, drive) => {
                        if table.finish(ticket, drive) {
                            publish(&table);
                        }
                    }
                    Request::Stop => break,
                }
            }
        });
        Self(tx)
    }
}

struct EntryState {
    drive: Drive,
    ticket: u64,
}
struct Table {
    system: char,
    mask: Option<u32>,
    next: u64,
    entries: BTreeMap<char, EntryState>,
}
impl Table {
    fn new(system: char) -> Self {
        Self {
            system,
            mask: None,
            next: 0,
            entries: BTreeMap::new(),
        }
    }
    fn update_mask(&mut self, mask: u32) -> bool {
        let mask = mask & ((1 << 26) - 1);
        if self.mask == Some(mask) {
            return false;
        }
        self.mask = Some(mask);
        for (index, letter) in ('A'..='Z').enumerate() {
            if mask & (1 << index) == 0 {
                self.entries.remove(&letter);
            } else {
                self.entries.entry(letter).or_insert_with(|| EntryState {
                    drive: initial(letter, self.system),
                    ticket: 0,
                });
            }
        }
        true
    }
    fn snapshot(&self) -> Arc<[Drive]> {
        self.entries.values().map(|v| v.drive.clone()).collect()
    }
    fn begin(&mut self, letter: char) -> Option<(u64, Drive)> {
        let current = self.entries.get_mut(&letter)?;
        self.next += 1;
        current.ticket = self.next;
        // Probe from defaults. A disconnected volume must not inherit stale
        // capacity, label or target from the cached presentation.
        Some((current.ticket, initial(letter, self.system)))
    }
    fn finish(&mut self, ticket: u64, drive: Drive) -> bool {
        let Some(current) = self.entries.get_mut(&drive.letter) else {
            return false;
        };
        if current.ticket != ticket || current.drive == drive {
            return false;
        }
        current.drive = drive;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Files;
    use std::time::Duration;
    const C: u32 = 1 << 2;
    const D: u32 = 1 << 3;
    const Z: u32 = 1 << 25;

    type Probe = (u64, Drive, mpsc::Sender<Request>);
    struct Rig {
        files: Files,
        masks: mpsc::Sender<u32>,
        jobs: mpsc::Receiver<Probe>,
        events: mpsc::Receiver<Arc<[Drive]>>,
    }
    impl Rig {
        fn new() -> Self {
            let (masks, mask) = mpsc::channel();
            let (start, jobs) = mpsc::channel();
            let (notify, events) = mpsc::channel();
            let files = Files {
                state: Arc::default(),
                sink: Arc::new(move |e| {
                    if let FilesEvent::Drives(all) = e {
                        let _ = notify.send(all);
                    }
                }),
            };
            let actor = Controller::with_probes(
                files.sink.clone(),
                move || mask.recv().unwrap(),
                move |ticket, drive, reply| {
                    start.send((ticket, drive, reply)).unwrap();
                },
            );
            assert!(files.state.drives.set(actor).is_ok());
            Self {
                files,
                masks,
                jobs,
                events,
            }
        }
        fn all(&self, mask: u32) {
            self.masks.send(mask).unwrap();
            self.files.refresh_drives();
        }
        fn job(&self, letter: char) -> Probe {
            let job = self.jobs.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(job.1.letter, letter);
            job
        }
        fn event(&self) -> Arc<[Drive]> {
            self.events.recv_timeout(Duration::from_secs(3)).unwrap()
        }
    }

    fn answer((ticket, mut drive, reply): Probe, free: u64) {
        if free != 0 {
            drive.free = free;
            drive.capacity = 1_000;
            drive.ready = true;
            drive.label = format!("Volume {}", drive.letter);
            if drive.letter == 'Z' {
                drive.kind = DriveKind::Linked;
                drive.target = Some(PathBuf::from(r"C:\Desktop"));
            }
        }
        reply.send(Request::Inspected(ticket, drive)).unwrap();
    }

    #[test]
    fn refresh_retains_inspected_letters_forgets_removed_and_replaces_failures() {
        let rig = Rig::new();
        rig.all(C | Z);
        assert!(rig.event().iter().all(|v| !v.ready));
        answer(rig.job('C'), 100);
        let c = rig.event()[0].clone();
        answer(rig.job('Z'), 200);
        let known = rig.event();

        rig.all(C | Z);
        answer(rig.job('C'), 100);
        let old_z = rig.job('Z');
        rig.all(C | D | Z);
        // No intermediate event for the identical mask or unchanged inspection.
        let added = rig.event();
        assert_eq!(added.len(), 3);
        assert_eq!(added[0], c);
        assert_eq!(added[1].letter, 'D');
        assert!(!added[1].ready);
        assert_eq!(added[2], known[1]);
        let _ = rig.job('C');
        let _ = rig.job('D');
        answer(rig.job('Z'), 0);
        let offline = rig.event();
        assert!(!offline[2].ready);
        assert_eq!(
            (
                offline[2].capacity,
                offline[2].free,
                offline[2].target.clone()
            ),
            (0, 0, None)
        );

        rig.all(C);
        assert_eq!(&*rig.event(), std::slice::from_ref(&c));
        let _ = rig.job('C');
        rig.all(C | Z);
        let new = rig.event();
        assert!(!new[1].ready);
        let _ = rig.job('C');
        let new_z = rig.job('Z');
        answer(old_z, 411);
        answer(new_z, 412);
        assert_eq!(rig.event()[1].free, 412);
    }

    #[test]
    fn single_drive_refresh_is_isolated_and_only_latest_ticket_wins() {
        let rig = Rig::new();
        rig.all(C | D);
        let initial = rig.event();
        let old_c = rig.job('C');
        let d = rig.job('D');
        rig.files.refresh_drive('X');
        rig.files.refresh_drive('c');
        let c = rig.job('C');
        answer(c, 10);
        let updated = rig.event();
        assert_eq!(updated[0].free, 10);
        assert_eq!(updated[1], initial[1]);
        answer(old_c, 11);
        answer(d, 20);
        let latest = rig.event();
        assert_eq!((latest[0].free, latest[1].free), (10, 20));

        rig.files.refresh_drive('C');
        answer(rig.job('C'), 10);
        rig.files.refresh_drive('D');
        let old_d = rig.job('D');
        rig.all(C | D);
        let new_c = rig.job('C');
        let new_d = rig.job('D');
        answer(new_d, 30);
        answer(old_d, 40);
        answer(new_c, 50);
        let latest = rig.event();
        assert_eq!((latest[0].free, latest[1].free), (10, 30));
        let latest = rig.event();
        assert_eq!((latest[0].free, latest[1].free), (50, 30));
    }
}
