//! Notices when a file has arrived completely in the folder for downloads.

use crate::pump::wait_for;
use crate::text::{taken, until_end, wide};
use crate::workspace::link::{Owned, event};
use crate::{Event, Sink, Trouble};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{PCWSTR, Result};

/// Endings browsers use until a file is complete.
const PARTIAL: [&str; 7] = [
    "crdownload",
    "part",
    "partial",
    "download",
    "opdownload",
    "tmp",
    "aria2",
];
const FIRST_LOOK: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    pub path: PathBuf,
    pub bytes: u64,
    /// The address it came from, when the browser noted it. None for files that were copied here.
    pub from: Option<String>,
}

pub struct Downloads {
    leave: Arc<Owned>,
    thread: Option<JoinHandle<()>>,
}

/// The folder the user chose for downloads.
pub fn usual_folder() -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }
        .ok()
        .and_then(taken)
        .map(Into::into)
}

impl Downloads {
    pub(crate) fn start(folder: PathBuf, sink: Sink, trouble: Trouble) -> Result<Downloads> {
        let leave = Arc::new(event()?);
        let own = leave.clone();
        let run = move || {
            if let Err(error) = watch(&folder, &own, &sink) {
                trouble(error);
            }
        };
        let builder = std::thread::Builder::new()
            .name("downloads".into())
            .stack_size(256 * 1024);
        let thread = builder.spawn(run).map_err(windows::core::Error::from)?;
        Ok(Downloads {
            leave,
            thread: Some(thread),
        })
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.leave.0) };
        if let Some(thread) = self.thread.take() {
            wait_for(thread);
        }
    }
}

/// Files that may be complete, with the time of the next look at each.
#[derive(Default)]
struct Expected {
    files: HashMap<String, (Instant, Duration)>,
    /// The old name of a file that gets a new one.
    renamed: Option<String>,
}

impl Expected {
    fn note(&mut self, action: FILE_ACTION, name: &str, now: Instant) {
        let mut expect = |name: &str| {
            if !is_partial(name) {
                self.files
                    .insert(name.to_owned(), (now + FIRST_LOOK, FIRST_LOOK));
            }
        };
        match action {
            FILE_ACTION_ADDED => expect(name),
            FILE_ACTION_REMOVED => {
                self.files.remove(name);
            }
            FILE_ACTION_RENAMED_OLD_NAME => {
                let was_expected = self.files.remove(name).is_some();
                self.renamed = (was_expected || is_partial(name)).then(|| name.to_owned());
            }
            // A name the user gives to an old file is no news.
            FILE_ACTION_RENAMED_NEW_NAME if self.renamed.take().is_some() => {
                expect(name);
            }
            _ => {}
        }
    }

    fn next(&self) -> Option<Instant> {
        self.files.values().map(|(next, _)| *next).min()
    }

    /// Looks at the files whose time has come. One that is still being written is looked at later, with
    /// longer and longer pauses.
    fn look<T>(&mut self, now: Instant, look: impl Fn(&str) -> Look<T>) -> Vec<T> {
        let mut complete = Vec::new();
        self.files.retain(|name, (next, pause)| {
            if *next > now {
                return true;
            }
            match look(name) {
                Look::Complete(file) => {
                    complete.push(file);
                    false
                }
                Look::Gone => false,
                Look::Later => {
                    *pause = (*pause * 2).min(LONGEST_PAUSE);
                    *next = now + *pause;
                    true
                }
            }
        });
        complete
    }
}

enum Look<T> {
    Complete(T),
    Later,
    Gone,
}

fn is_partial(name: &str) -> bool {
    let ending = Path::new(name)
        .extension()
        .map(|ending| ending.to_string_lossy().to_lowercase());
    ending.is_some_and(|ending| PARTIAL.contains(&ending.as_str()))
        || name.starts_with('~')
        || name.starts_with('.')
}

fn watch(folder: &Path, leave: &Owned, sink: &Sink) -> Result<()> {
    let path = wide(folder);
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let how = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
    let path = PCWSTR(path.as_ptr());
    let access = FILE_LIST_DIRECTORY.0;
    let directory =
        Owned(unsafe { CreateFileW(path, access, share, None, OPEN_EXISTING, how, None) }?);
    let changed = event()?;
    let mut expected = Expected::default();
    // Whole numbers of four bytes, as Windows asks for.
    let mut room = vec![0u32; 4 << 10];
    loop {
        let mut overlapped = OVERLAPPED {
            hEvent: changed.0,
            ..Default::default()
        };
        let (place, size) = (
            room.as_mut_ptr().cast::<c_void>(),
            size_of_val(&room[..]) as u32,
        );
        let names = FILE_NOTIFY_CHANGE_FILE_NAME;
        unsafe {
            ReadDirectoryChangesW(
                directory.0,
                place,
                size,
                false,
                names,
                None,
                Some(&mut overlapped),
                None,
            )
        }?;
        let mut count = 0;
        loop {
            let pause = expected
                .next()
                .map(|next| next.saturating_duration_since(Instant::now()).as_millis() as u32);
            let woken = unsafe {
                WaitForMultipleObjects(&[leave.0, changed.0], false, pause.unwrap_or(INFINITE))
            };
            if woken == WAIT_TIMEOUT {
                for file in expected.look(Instant::now(), |name| look_at(&folder.join(name))) {
                    sink(Event::Received(file));
                }
                continue;
            }
            unsafe {
                if woken != WAIT_OBJECT_0 && woken.0 == WAIT_OBJECT_0.0 + 1 {
                    GetOverlappedResult(directory.0, &overlapped, &mut count, false)?;
                    break;
                }
                let _ = CancelIoEx(directory.0, Some(&overlapped));
                let _ = GetOverlappedResult(directory.0, &overlapped, &mut count, true);
            }
            return Ok(());
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<u8>(), count as usize) };
        let now = Instant::now();
        for (action, name) in changes(bytes) {
            expected.note(action, &name, now);
        }
    }
}

/// The list of changes as Windows writes it, one entry behind the other.
fn changes(bytes: &[u8]) -> Vec<(FILE_ACTION, String)> {
    let mut found = Vec::new();
    let mut at = 0;
    let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    while let (Some(next), Some(action), Some(length)) =
        (number(at), number(at + 4), number(at + 8))
    {
        let Some(name) = bytes.get(at + 12..at + 12 + length as usize) else {
            break;
        };
        let letters: Vec<u16> = name
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| u16::from_le_bytes([two[0], two[1]]))
            .collect();
        found.push((FILE_ACTION(action), String::from_utf16_lossy(&letters)));
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    found
}

/// A file is complete when nobody writes to it any more. An empty one is usually only a promise.
fn look_at(path: &Path) -> Look<Received> {
    let Ok(about) = std::fs::metadata(path) else {
        return Look::Gone;
    };
    if about.is_dir() {
        return Look::Gone;
    }
    let is_free = {
        let path = wide(path);
        let (path, access) = (PCWSTR(path.as_ptr()), FILE_READ_DATA.0);
        let how = FILE_FLAG_OPEN_NO_RECALL;
        let opened = unsafe {
            CreateFileW(
                path,
                access,
                FILE_SHARE_READ,
                None,
                OPEN_EXISTING,
                how,
                None,
            )
        };
        opened.map(Owned).is_ok()
    };
    if about.len() == 0 || !is_free {
        return Look::Later;
    }
    Look::Complete(Received {
        path: path.to_owned(),
        bytes: about.len(),
        from: origin(path),
    })
}

/// Browsers note the address beside the file.
fn origin(path: &Path) -> Option<String> {
    let mut note = path.as_os_str().to_owned();
    note.push(":Zone.Identifier");
    let bytes = std::fs::read(note).ok()?;
    let text = match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(rest) => until_end(
            &rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|two| u16::from_le_bytes([two[0], two[1]]))
                .collect::<Vec<_>>(),
        ),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    };
    let line = |name: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(name).map(str::to_owned))
    };
    line("HostUrl=").or_else(|| line("ReferrerUrl="))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestFolder;
    use std::fs;
    use std::sync::mpsc::channel;

    #[test]
    fn only_new_and_complete_names_are_expected() {
        let now = Instant::now();
        let mut expected = Expected::default();
        expected.note(FILE_ACTION_ADDED, "a.pdf.crdownload", now);
        assert!(expected.next().is_none());
        expected.note(FILE_ACTION_RENAMED_OLD_NAME, "a.pdf.crdownload", now);
        expected.note(FILE_ACTION_RENAMED_NEW_NAME, "a.pdf", now);
        assert!(expected.files.contains_key("a.pdf"));
        expected.note(FILE_ACTION_RENAMED_OLD_NAME, "old.pdf", now);
        expected.note(FILE_ACTION_RENAMED_NEW_NAME, "new.pdf", now);
        assert!(!expected.files.contains_key("new.pdf"));
        expected.note(FILE_ACTION_REMOVED, "a.pdf", now);
        assert!(expected.files.is_empty());
    }

    #[test]
    fn a_growing_file_is_looked_at_less_and_less() {
        let start = Instant::now();
        let mut expected = Expected::default();
        expected.note(FILE_ACTION_ADDED, "a", start);
        assert!(expected.look(start, |_| Look::Complete(1)).is_empty());
        let mut now = start;
        for _ in 0..12 {
            now = expected.next().unwrap();
            assert!(expected.look(now, |_| Look::<u8>::Later).is_empty());
        }
        assert_eq!(expected.next().unwrap() - now, LONGEST_PAUSE);
        assert_eq!(
            expected.look(expected.next().unwrap(), |_| Look::Complete(1)),
            [1]
        );
        assert!(expected.next().is_none());
    }

    #[test]
    fn a_download_is_told_once_it_is_complete() {
        let folder = TestFolder::new("downloads");
        let (tell, told) = channel();
        let sink: Sink = Arc::new(move |event| {
            if let Event::Received(file) = event {
                let _ = tell.send(file);
            }
        });
        let _downloads =
            Downloads::start(folder.0.clone(), sink, Box::new(|error| panic!("{error}"))).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let (partial, whole) = (
            folder.0.join("열매.jpg.crdownload"),
            folder.0.join("열매.jpg"),
        );
        fs::write(&partial, "seed").unwrap();
        fs::write(folder.0.join("empty.txt"), "").unwrap();
        fs::rename(&partial, &whole).unwrap();
        fs::write(
            folder.0.join("열매.jpg:Zone.Identifier"),
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a\r\n",
        )
        .unwrap();
        let file = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            file,
            Received {
                path: whole,
                bytes: 4,
                from: Some("https://example.com/a".into())
            }
        );
        assert!(told.recv_timeout(Duration::from_millis(900)).is_err());
    }
}
