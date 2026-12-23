//! WIC's filename decoder controls its own sharing mode. A read-only IStream
//! lets us opt into delete sharing and stop a large decode between reads.
use crate::gate::Lease;
use std::{
    ffi::c_void,
    fs::File,
    os::windows::fs::{FileExt, OpenOptionsExt},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{Foundation::*, Storage::FileSystem::*, System::Com::*},
    core::{HRESULT, Ref, Result, implement},
};

pub(crate) fn file(path: &Path, flags: u32) -> std::io::Result<File> {
    File::options()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_OPEN_NO_RECALL.0 | flags)
        .open(path)
}

#[implement(IStream)]
struct Stream {
    file: Arc<File>,
    len: u64,
    offset: Mutex<u64>,
    cancelled: Arc<AtomicBool>,
}

pub(crate) fn open(path: &Path, lease: &Lease) -> Option<IStream> {
    let file = Arc::new(file(path, 0).ok()?);
    let len = file.metadata().ok()?.len();
    Some(
        Stream {
            file,
            len,
            offset: Mutex::default(),
            cancelled: lease.flag(),
        }
        .into(),
    )
}

impl ISequentialStream_Impl for Stream_Impl {
    fn Read(&self, pv: *mut c_void, cb: u32, n: *mut u32) -> HRESULT {
        if !n.is_null() {
            unsafe {
                n.write(0);
            }
        }
        if cb == 0 {
            return S_OK;
        }
        if pv.is_null() {
            return E_POINTER;
        }
        if self.cancelled.load(Ordering::Acquire) {
            return E_ABORT;
        }
        let Ok(mut pos) = self.offset.lock() else {
            return STG_E_READFAULT;
        };
        let count = self.len.saturating_sub(*pos).min(cb as u64) as usize;
        if count == 0 {
            return S_FALSE;
        }
        // The COM caller owns cb writable bytes. Initialize the requested
        // range before making a Rust slice from potentially uninitialized memory.
        let bytes = unsafe {
            let ptr = pv.cast::<u8>();
            ptr.write_bytes(0, count);
            std::slice::from_raw_parts_mut(ptr, count)
        };
        let Ok(done) = self.file.seek_read(bytes, *pos) else {
            return STG_E_READFAULT;
        };
        *pos += done as u64;
        if !n.is_null() {
            unsafe {
                n.write(done as u32);
            }
        }
        if done == cb as usize { S_OK } else { S_FALSE }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}
impl IStream_Impl for Stream_Impl {
    fn Seek(&self, delta: i64, origin: STREAM_SEEK, out: *mut u64) -> Result<()> {
        let mut pos = self.offset.lock().map_err(|_| STG_E_SEEKERROR)?;
        let base = match origin {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => *pos,
            STREAM_SEEK_END => self.len,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        *pos = base.checked_add_signed(delta).ok_or(STG_E_SEEKERROR)?;
        if !out.is_null() {
            unsafe {
                out.write(*pos);
            }
        }
        Ok(())
    }
    fn Stat(&self, out: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            out.write(STATSTG {
                r#type: STGTY_STREAM.0 as u32,
                cbSize: self.len,
                ..Default::default()
            });
        }
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        let pos = *self.offset.lock().map_err(|_| STG_E_SEEKERROR)?;
        Ok(Stream {
            file: self.file.clone(),
            len: self.len,
            offset: Mutex::new(pos),
            cancelled: self.cancelled.clone(),
        }
        .into())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }
    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
