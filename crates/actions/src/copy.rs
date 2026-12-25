//! CopyFileEx performs the copy (including alternate streams). The callback
//! borrows the job only for the duration of this synchronous Win32 call.
use crate::{
    engine::Job,
    journal::{self, Journal},
    native::*,
};
use std::{
    ffi::c_void,
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};
use std::{
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    sync::Arc,
};
use trellis_words::words;
use windows::{
    Win32::{Foundation::HANDLE, Storage::FileSystem::*, System::Com::CoCreateGuid},
    core::PCWSTR,
};

struct Progress<'a> {
    job: &'a mut Job,
    base: u64,
    size: u64,
}
unsafe extern "system" fn report(
    _: i64,
    done: i64,
    _: i64,
    _: i64,
    _: u32,
    _: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _: HANDLE,
    _: HANDLE,
    data: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    let progress = unsafe { &mut *data.cast_mut().cast::<Progress<'_>>() };
    let result = catch_unwind(AssertUnwindSafe(|| {
        progress.job.status.bytes_done = progress.base + progress.size.min(done.max(0) as u64);
        progress.job.checkpoint()
    }));
    if matches!(result, Ok(Ok(()))) {
        PROGRESS_CONTINUE
    } else {
        PROGRESS_CANCEL
    }
}

pub(crate) struct Stage {
    pub path: PathBuf,
    owned: bool,
    flushed: Option<Stamp>,
    creation: i64,
    journal: Option<Arc<Journal>>,
}

// Stop when the path is absent, inaccessible for a non-transient reason,
// or no longer points to the same file. Keep unresolved entries for restart.
fn cleanup(path: &Path, expected: &mut Option<Stamp>, journal: &Option<Arc<Journal>>) -> bool {
    let result = (|| {
        let stamp = Stamp::of(path)?;
        if *expected.get_or_insert(stamp) != stamp {
            return Ok(());
        }
        remove_verified(path, &stamp)
    })();
    if journal::gone(path) {
        if let Some(log) = journal {
            log.forget(path)
        }
        return true;
    }
    matches!(result,Err(ref e) if !matches!(e.code,5|32|33))
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.owned {
            return;
        }
        let mut stamp = self.flushed;
        if cleanup(&self.path, &mut stamp, &self.journal) {
            return;
        }
        let path = self.path.clone();
        let journal = self.journal.clone();
        let _ = std::thread::Builder::new()
            .name("trellis-cleanup".into())
            .spawn(move || {
                for delay in [25, 75, 200, 500, 1000, 2000, 4000] {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                    if cleanup(&path, &mut stamp, &journal) {
                        break;
                    }
                }
            });
    }
}
impl Stage {
    /// An empty staged file beside `to` for contents that are made here. Close it before the stage.
    pub fn create(
        to: &Path,
        large: bool,
        journal: Option<Arc<Journal>>,
    ) -> Result<(Self, fs::File)> {
        let guid = unsafe { CoCreateGuid() }.map_err(|e| win_error(to, e))?;
        let path = to.with_file_name(format!(".trellis-{guid:?}.tmp"));
        let journal = journal.filter(|_| large);
        if let Some(log) = &journal {
            log.record(&path);
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| {
                if let Some(log) = &journal {
                    log.forget(&path);
                }
                io_error(&path, e)
            })?;
        let stage = Self {
            creation: Stamp::read(&path, &file)?.created(),
            path,
            owned: true,
            flushed: None,
            journal,
        };
        Ok((stage, file))
    }
    // A delayed write error must surface before retiring a source or
    // a previous destination. Flush every stream, including named streams.
    pub fn flush(&mut self, meta: &fs::Metadata) -> Result<()> {
        let path = &self.path;
        let current = required(path)?;
        if !current.is_file() || reparse(&current) {
            return Err(fail(path, crate::api::Reason::InUse, 1006));
        }
        let readonly = current.permissions().readonly();
        if readonly {
            let raw = extended(path)?;
            unsafe { SetFileAttributesW(PCWSTR(raw.as_ptr()), FILE_ATTRIBUTE_NORMAL) }
                .map_err(|e| win_error(path, e))?;
        }
        let sync = |item: &Path| {
            retry_lock(|| {
                fs::OpenOptions::new()
                    .write(true)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                    .open(item)
                    .and_then(|file| file.sync_all())
                    .map_err(|e| io_error(path, e))
            })
        };
        sync(path)?;
        for (name, _) in streams(path)? {
            let mut stream = path.as_os_str().to_owned();
            stream.push(name);
            sync(Path::new(&stream))?;
        }
        if readonly {
            set_meta(path, meta)?
        }
        self.flushed = Some(Stamp::of(path)?);
        Ok(())
    }
    pub fn publish(mut self, to: &Path, replace: bool) -> Result<Stamp> {
        self.place(to, replace)?;
        self.settle(to)
    }
    /// Publishes under this name, or under a numbered one when it is taken.
    pub fn publish_free(mut self, wanted: &Path) -> Result<(PathBuf, Stamp)> {
        let mut path = wanted.to_owned();
        for number in 2.. {
            if entry(&path)?.is_none() {
                match self.place(&path, false) {
                    Ok(()) => break,
                    Err(e) if e.reason == crate::api::Reason::NameTaken => {}
                    Err(e) => return Err(e),
                }
            }
            path = numbered(wanted, false, number);
        }
        let stamp = self.settle(&path)?;
        Ok((path, stamp))
    }
    fn place(&mut self, to: &Path, replace: bool) -> Result<()> {
        if let Some(expected) = self.flushed {
            expected.check(&self.path, true)?;
        }
        publish_name(&self.path, to, replace, self.flushed.is_some())?;
        self.owned = false;
        Ok(())
    }
    fn settle(&self, to: &Path) -> Result<Stamp> {
        if let Some(log) = &self.journal {
            log.forget(&self.path)
        }
        retry_lock(|| Stamp::after_publication(to, self.flushed, self.creation)).map_err(|mut e| {
            e.message = (words().copy_unverified)(&e.message);
            e
        })
    }

    pub fn receive(
        src: &Path,
        dst: &Path,
        meta: &fs::Metadata,
        is_link: bool,
        job: Option<&mut Job>,
        journal: Option<Arc<Journal>>,
    ) -> Result<Self> {
        let guid = unsafe { CoCreateGuid() }.map_err(|e| win_error(dst, e))?;
        let mut stage = Stage {
            path: dst.with_file_name(format!(".trellis-{guid:?}.tmp")),
            owned: true,
            flushed: None,
            creation: meta.creation_time() as i64,
            journal: journal.filter(|_| !is_link && size(meta) >= journal::THRESHOLD),
        };
        let tmp = &stage.path;
        if let Some(log) = &stage.journal {
            stage.owned = false;
            if entry(tmp)?.is_some() {
                return Err(fail(tmp, crate::api::Reason::NameTaken, 183));
            }
            log.record(tmp);
            stage.owned = true;
        }
        let copied = if is_link {
            copy_link(src, tmp, meta)
        } else {
            let from = extended(src)?;
            let to = extended(tmp)?;
            let mut progress = job.map(|job| Progress {
                base: job.status.bytes_done,
                size: size(meta),
                job,
            });
            let ptr = progress
                .as_mut()
                .map(|p| std::ptr::from_mut(p).cast_const().cast());
            let callback = if ptr.is_some() {
                Some(report as _)
            } else {
                None
            };
            unsafe {
                CopyFileExW(
                    PCWSTR(from.as_ptr()),
                    PCWSTR(to.as_ptr()),
                    callback,
                    ptr,
                    None,
                    COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_COPY_SYMLINK,
                )
            }
            .map_err(|e| win_error(dst, e))
        };
        if let Err(e) = copied {
            if e.reason == crate::api::Reason::NameTaken {
                if let Some(log) = &stage.journal {
                    log.forget(tmp)
                }
                stage.owned = false
            }
            return Err(e);
        }
        if !is_link {
            let actual = required(tmp)?;
            if size(&actual) != size(meta) {
                return Err(fail(src, crate::api::Reason::InUse, 32));
            }
            set_meta(tmp, meta)?;
        }
        Ok(stage)
    }
}

#[test]
fn blocked_stream_flush_keeps_source_and_previous_destination() {
    let tmp = crate::tests::Temp::new();
    let source = tmp.0.join("source");
    let dest = tmp.0.join("destination");
    fs::write(&source, b"current").unwrap();
    fs::write(source.with_file_name("source:extra"), b"metadata").unwrap();
    fs::write(&dest, b"previous").unwrap();
    let meta = required(&source).unwrap();
    let mut stage = Stage::receive(&source, &dest, &meta, false, None, None).unwrap();
    let mut stream = stage.path.as_os_str().to_owned();
    stream.push(":extra");
    let deny_write = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(stream)
        .unwrap();
    let error = stage.flush(&meta).unwrap_err();
    assert_eq!(error.reason, crate::api::Reason::InUse);
    drop(deny_write);
    drop(stage);
    assert_eq!(fs::read(&source).unwrap(), b"current");
    assert_eq!(
        fs::read(source.with_file_name("source:extra")).unwrap(),
        b"metadata"
    );
    assert_eq!(fs::read(dest).unwrap(), b"previous");
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
}
