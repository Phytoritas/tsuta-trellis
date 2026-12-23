//! Process-exclusive record of large, unpublished copies. Only journal I/O
//! takes the entries lock. No removable drive is probed while holding it.
use crate::{
    engine::lock,
    native::{self, Stamp},
    shell::wide,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
    },
    path::{Component, Path, PathBuf, Prefix},
    sync::{Arc, Mutex, OnceLock},
    thread,
};
use windows::{
    Win32::{Storage::FileSystem::*, System::Com::CoCreateGuid},
    core::PCWSTR,
};

pub(crate) const THRESHOLD: u64 = 8 * 1024 * 1024;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

struct Store {
    // Lock a stable sibling. Atomic replacement changes the journal's file ID.
    _lease: File,
    path: PathBuf,
    entries: BTreeSet<PathBuf>,
    previous: Vec<PathBuf>,
}

pub(crate) struct Journal {
    path: PathBuf,
    store: OnceLock<Mutex<Option<Store>>>,
}

impl Journal {
    pub fn start(path: PathBuf) -> Arc<Self> {
        let journal = Arc::new(Self {
            path,
            store: OnceLock::new(),
        });
        let worker = journal.clone();
        let _ = thread::Builder::new()
            .name("trellis-recovery".into())
            .spawn(move || worker.recover());
        journal
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Option<Store>> {
        lock(
            self.store
                .get_or_init(|| Mutex::new(Store::open(&self.path).ok())),
        )
    }

    pub fn close(&self) {
        // Recovery and delayed clean-up can outlive the last Actions handle.
        lock(self.store.get_or_init(Mutex::default)).take();
    }

    fn recover(&self) {
        let paths = {
            let mut store = self.store();
            let Some(store) = store.as_mut() else { return };
            std::mem::take(&mut store.previous)
        };
        // A dead share must not prevent recovery on the system drive.
        let mut groups = BTreeMap::<_, Vec<PathBuf>>::new();
        for path in paths {
            let Some(prefix) = path.components().next() else {
                continue;
            };
            groups
                .entry(prefix.as_os_str().to_owned())
                .or_default()
                .push(path)
        }
        let workers = groups.len().min(4);
        let pending = Mutex::new(groups.into_values());
        thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let next = lock(&pending).next();
                        let Some(batch) = next else { break };
                        for path in batch {
                            if recover_one(&path) {
                                self.forget(&path)
                            }
                        }
                    }
                });
            }
        });
    }

    pub fn record(&self, path: &Path) {
        if valid(path)
            && let Some(store) = self.store().as_mut()
        {
            store.update(path, true)
        }
    }

    pub fn forget(&self, path: &Path) {
        if let Some(store) = self.store().as_mut() {
            store.update(path, false)
        }
    }
}

impl Store {
    fn open(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let mut name = path.as_os_str().to_owned();
        name.push(".lock");
        let lease = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(name)?;
        let mut contents = String::new();
        match OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(&path)
        {
            Ok(file) => {
                let meta = file.metadata()?;
                if !meta.is_file() || native::reparse(&meta) || meta.len() > MAX_BYTES {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                file.take(MAX_BYTES + 1).read_to_string(&mut contents)?;
                if contents.len() as u64 > MAX_BYTES {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let entries = contents
            .lines()
            .filter_map(decode)
            .filter(|p| valid(p) && *p != path)
            .collect::<BTreeSet<_>>();
        let previous = entries.iter().cloned().collect();
        Ok(Self {
            _lease: lease,
            path,
            entries,
            previous,
        })
    }

    fn update(&mut self, path: &Path, insert: bool) {
        let changed = if insert {
            self.entries.insert(path.to_owned())
        } else {
            self.entries.remove(path)
        };
        if changed {
            // On journal failure copies still work. Keep the intended set in
            // memory so that the next successful update repairs the snapshot.
            let _ = self.save(&self.entries);
        }
    }

    fn save(&self, entries: &BTreeSet<PathBuf>) -> io::Result<()> {
        let guid = unsafe { CoCreateGuid() }.map_err(io::Error::other)?;
        let tmp = self.path.with_file_name(format!("unfinished-{guid:?}.new"));
        let mut file = File::create_new(&tmp)?;
        let result = (|| {
            for path in entries {
                writeln!(file, "{}", encode(path))?;
            }
            file.sync_all()?;
            drop(file);
            let from = wide(&tmp);
            let to = wide(&self.path);
            native::retry_lock(|| {
                unsafe {
                    MoveFileExW(
                        PCWSTR(from.as_ptr()),
                        PCWSTR(to.as_ptr()),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                }
                .map_err(|e| native::win_error(&self.path, e))
            })
            .map_err(|e| io::Error::from_raw_os_error(e.code as i32))
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

// UTF-8 for normal paths, lossless code units for unpaired surrogates.
fn encode(path: &Path) -> String {
    use std::fmt::Write;
    if let Some(text) = path.to_str() {
        return text.to_owned();
    }
    let mut text = String::from("utf16:");
    for unit in path.as_os_str().encode_wide() {
        let _ = write!(text, "{unit:04X}");
    }
    text
}

fn decode(text: &str) -> Option<PathBuf> {
    if let Some(hex) = text.strip_prefix("utf16:") {
        if !hex.is_ascii() || !hex.len().is_multiple_of(4) || hex.len() > 32767 * 4 {
            return None;
        }
        let units = (0..hex.len())
            .step_by(4)
            .map(|i| u16::from_str_radix(&hex[i..i + 4], 16))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        Some(OsString::from_wide(&units).into())
    } else {
        (text.len() <= 32767 * 4).then(|| PathBuf::from(text))
    }
}

fn valid(path: &Path) -> bool {
    if !path.is_absolute() || native::safe_path(path).is_err() {
        return false;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    if !matches!(
        prefix.kind(),
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) | Prefix::UNC(..) | Prefix::VerbatimUNC(..)
    ) {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !path
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(name.as_bytes())
    {
        return false;
    }
    let Some(id) = name
        .strip_prefix(".trellis-")
        .and_then(|s| s.strip_suffix(".tmp"))
    else {
        return false;
    };
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

pub(crate) fn gone(path: &Path) -> bool {
    // ERROR_PATH_NOT_FOUND also covers disconnected drives.
    path.parent().is_some_and(Path::is_dir)
        && matches!(fs::symlink_metadata(path),Err(e) if e.kind()==io::ErrorKind::NotFound)
}

fn recover_one(path: &Path) -> bool {
    if !valid(path) {
        return false;
    }
    match fs::symlink_metadata(path) {
        Err(_) => gone(path),
        Ok(meta) if !meta.is_file() || native::reparse(&meta) => false,
        Ok(_) => {
            if let Ok(stamp) = Stamp::of(path) {
                let _ = native::remove_regular(path, &stamp);
            }
            gone(path)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{copy::Stage, tests::Temp};
    use std::time::{Duration, Instant};
    fn wait(condition: impl Fn() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "recovery did not finish"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
    fn staged(dir: &Path, n: u32) -> PathBuf {
        dir.join(format!(".trellis-{n:08X}-AB32-4509-A201-012345abcdef.tmp"))
    }
    #[test]
    fn untrusted_lines_cannot_remove_a_link_folder_or_wrong_name() {
        let tmp = Temp::new();
        let path = tmp.0.join("unfinished.txt");
        let regular = staged(&tmp.0, 1);
        let folder = staged(&tmp.0, 2);
        let link = staged(&tmp.0, 3);
        let hardlink = staged(&tmp.0, 4);
        let original = tmp.0.join("original");
        let gone = staged(&tmp.0, 5);
        let absent = staged(&tmp.0.join("disconnected"), 6);
        let misleading = tmp
            .0
            .join(".trellis-00000007-AB32-4509-A201-012345abcdef.tmp.txt");
        let malformed = tmp
            .0
            .join(".trellis-0000000X-AB32-4509-A201-012345abcdef.tmp");
        let untouched = staged(&tmp.0, 9);
        for p in [&regular, &original, &misleading, &malformed, &untouched] {
            fs::write(p, b"data").unwrap();
        }
        fs::create_dir(&folder).unwrap();
        std::os::windows::fs::symlink_file(&original, &link).unwrap();
        fs::hard_link(&original, &hardlink).unwrap();
        let mut lines = String::from("malformed input\n");
        for p in [
            &regular,
            &folder,
            &link,
            &hardlink,
            &original,
            &absent,
            &gone,
            &misleading,
            &malformed,
        ] {
            lines.push_str(&encode(p));
            lines.push('\n')
        }
        for tail in [" ", ".", r"\.", ":alt", r"\"] {
            let mut name = untouched.clone().into_os_string();
            name.push(tail);
            lines.push_str(&encode(Path::new(&name)));
            lines.push('\n');
        }
        fs::write(&path, lines).unwrap();
        let _journal = Journal::start(path.clone());
        wait(|| {
            fs::read_to_string(&path)
                .is_ok_and(|s| !s.contains(&encode(&gone)) && !s.contains(&encode(&regular)))
        });
        assert!(!regular.exists());
        assert!(folder.is_dir() && link.is_symlink());
        for p in [&hardlink, &original, &misleading, &malformed, &untouched] {
            assert_eq!(fs::read(p).unwrap(), b"data")
        }
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains(&encode(&absent))
        );
        wait(|| Arc::strong_count(&_journal) == 1);
        drop(_journal);
        fs::create_dir(absent.parent().unwrap()).unwrap();
        fs::write(&absent, b"detached copy").unwrap();
        let restart = Journal::start(path.clone());
        wait(|| Arc::strong_count(&restart) == 1);
        assert!(!absent.exists());
        assert!(!fs::read_to_string(path).unwrap().contains(&encode(&absent)));
    }
    #[test]
    fn threshold_concurrent_records_publication_and_delayed_cleanup() {
        let tmp = Temp::new();
        let log = tmp.0.join("prefs").join("unfinished.txt");
        let journal = Journal::start(log.clone());
        let source = tmp.0.join("source");
        let target = tmp.0.join("target");
        let receive = || {
            Stage::receive(
                &source,
                &target,
                &fs::metadata(&source).unwrap(),
                false,
                None,
                Some(journal.clone()),
            )
            .unwrap()
        };
        fs::File::create_new(&source)
            .unwrap()
            .set_len(THRESHOLD - 1)
            .unwrap();
        let small = receive();
        assert!(!log.exists());
        drop(small);
        fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .unwrap()
            .set_len(THRESHOLD)
            .unwrap();
        let a = receive();
        let b = receive();
        let both = fs::read_to_string(&log).unwrap();
        assert!(both.contains(&encode(&a.path)) && both.contains(&encode(&b.path)));
        a.publish(&target, false).unwrap();
        assert_eq!(
            fs::read_to_string(&log).unwrap(),
            format!("{}\n", encode(&b.path))
        );
        let path = b.path.clone();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        drop(b);
        assert!(path.exists() && fs::read_to_string(&log).unwrap().contains(&encode(&path)));
        drop(lock);
        wait(|| fs::read(&log).is_ok_and(|bytes| bytes.is_empty()));
        assert!(!path.exists());
        assert_eq!(fs::metadata(target).unwrap().len(), THRESHOLD);
    }
    #[test]
    fn unavailable_or_damaged_journal_does_not_block_copy() {
        let tmp = Temp::new();
        let source = tmp.0.join("source");
        fs::File::create_new(&source)
            .unwrap()
            .set_len(THRESHOLD)
            .unwrap();
        let damaged = tmp.0.join("damaged");
        fs::write(&damaged, [255, 254, 253]).unwrap();
        let bad_parent = tmp.0.join("file");
        fs::write(&bad_parent, b"not a directory").unwrap();
        for (i, setting) in [
            None,
            Some(damaged.clone()),
            Some(bad_parent.join("unfinished.txt")),
        ]
        .into_iter()
        .enumerate()
        {
            let journal = setting.map(Journal::start);
            let target = tmp.0.join(i.to_string());
            let stage = Stage::receive(
                &source,
                &target,
                &fs::metadata(&source).unwrap(),
                false,
                None,
                journal,
            )
            .unwrap();
            stage.publish(&target, false).unwrap();
            assert_eq!(fs::metadata(target).unwrap().len(), THRESHOLD);
        }
        assert_eq!(fs::read(damaged).unwrap(), [255, 254, 253]);
    }
    #[test]
    fn non_unicode_paths_round_trip_without_replacement_characters() {
        let tmp = Temp::new();
        let nested = tmp.0.join(OsString::from_wide(&[0xD901, 0xAC00]));
        fs::create_dir(&nested).unwrap();
        let old = staged(&nested, 1);
        fs::write(&old, b"orphan").unwrap();
        let path = tmp.0.join("unfinished.txt");
        fs::write(&path, format!("{}\n", encode(&old))).unwrap();
        let _journal = Journal::start(path.clone());
        wait(|| fs::read(&path).is_ok_and(|bytes| bytes.is_empty()));
        assert!(!old.exists());
    }
}
