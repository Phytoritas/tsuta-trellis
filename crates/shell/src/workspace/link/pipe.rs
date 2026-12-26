//! A pipe that never leaves this machine. One thread reads and writes, and it can always be called back.

use super::guard::{Identity, Rules};
use super::protocol::{Unpacker, packed};
use crate::pump::lock;
use crate::text::wide;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
};
use windows::core::{PCWSTR, Result};

const ROOM: u32 = 64 << 10;
/// Who does not read for so long is gone.
const PATIENCE: u32 = 2_000;

/// A handle that is closed at the end.
pub(crate) struct Owned(pub HANDLE);

unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn event() -> Result<Owned> {
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map(Owned)
}

/// Messages that wait to be sent, and the wish to leave.
pub(super) struct Outbox {
    waiting: Mutex<Vec<Vec<u8>>>,
    bell: Owned,
    leave: Owned,
}

impl Outbox {
    pub fn new() -> Result<Arc<Outbox>> {
        Ok(Arc::new(Outbox {
            waiting: Mutex::default(),
            bell: event()?,
            leave: event()?,
        }))
    }

    pub fn put(&self, message: &impl Serialize) {
        if let Some(bytes) = packed(message) {
            lock(&self.waiting).push(bytes);
            let _ = unsafe { SetEvent(self.bell.0) };
        }
    }

    pub fn clear(&self) {
        lock(&self.waiting).clear();
    }

    pub fn leave(&self) {
        let _ = unsafe { SetEvent(self.leave.0) };
    }

    pub fn is_leaving(&self) -> bool {
        unsafe { WaitForMultipleObjects(&[self.leave.0], false, 0) == WAIT_OBJECT_0 }
    }

    fn take(&self) -> Vec<Vec<u8>> {
        let _ = unsafe { ResetEvent(self.bell.0) };
        std::mem::take(&mut *lock(&self.waiting))
    }
}

pub(super) struct Pipe {
    handle: Owned,
    done: Owned,
}

/// Why a wait ended.
enum Woken {
    Done(u32),
    Bell,
    /// The other side is gone, or we want to leave.
    Over,
}

impl Pipe {
    /// Opens the pipe for one partner. Fails when another program already uses the name.
    pub fn open(name: &str, own: &Identity) -> Result<Pipe> {
        let rules = Rules::only(&own.user)?;
        let open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let (path, attributes) = (path(name), rules.attributes());
        let path = PCWSTR(path.as_ptr());
        let handle =
            unsafe { CreateNamedPipeW(path, open, kind, 1, ROOM, ROOM, 0, Some(&attributes)) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(windows::core::Error::from_thread());
        }
        Ok(Pipe {
            handle: Owned(handle),
            done: event()?,
        })
    }

    /// Waits for a partner. False when we want to leave.
    pub fn wait_for_partner(&self, outbox: &Outbox) -> Result<bool> {
        let mut overlapped = self.overlapped();
        let started = unsafe { ConnectNamedPipe(self.handle.0, Some(&mut overlapped)) };
        match started.map_err(|error| error.code()) {
            Err(code) if code == ERROR_PIPE_CONNECTED.to_hresult() => return Ok(true),
            Err(code) if code != ERROR_IO_PENDING.to_hresult() => return Err(code.into()),
            _ => {}
        }
        Ok(matches!(
            self.wait(&mut overlapped, &[outbox.leave.0], INFINITE),
            Woken::Done(_)
        ))
    }

    pub fn partner(&self) -> Option<(u32, Identity)> {
        let mut process = 0;
        unsafe { GetNamedPipeClientProcessId(self.handle.0, &mut process) }.ok()?;
        Some((process, Identity::of_process(process)?))
    }

    pub fn hang_up(&self) {
        let _ = unsafe { DisconnectNamedPipe(self.handle.0) };
    }

    /// Calls Tsuta Win. Its program has to be one of ours too, because anyone could have taken the name first.
    pub fn call(name: &str) -> Result<Pipe> {
        let path = path(name);
        let how = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let access = GENERIC_READ.0 | GENERIC_WRITE.0;
        let path = PCWSTR(path.as_ptr());
        let handle = unsafe {
            CreateFileW(
                path,
                access,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                how,
                None,
            )
        }?;
        let pipe = Pipe {
            handle: Owned(handle),
            done: event()?,
        };
        let mut process = 0;
        unsafe { GetNamedPipeServerProcessId(pipe.handle.0, &mut process) }?;
        let own = Identity::own()?;
        match Identity::of_process(process).is_some_and(|other| other.is_welcome(&own)) {
            true => Ok(pipe),
            false => Err(E_ACCESSDENIED.into()),
        }
    }

    /// Talks until one side leaves.
    pub fn talk<T: DeserializeOwned>(&self, outbox: &Outbox, mut heard: impl FnMut(T)) {
        let mut unpacker = Unpacker::default();
        let mut room = vec![0u8; ROOM as usize / 4];
        loop {
            let mut overlapped = self.overlapped();
            let read =
                unsafe { ReadFile(self.handle.0, Some(&mut room), None, Some(&mut overlapped)) };
            if read.is_err_and(|error| error.code() != ERROR_IO_PENDING.to_hresult()) {
                return;
            }
            let count = loop {
                match self.wait(&mut overlapped, &[outbox.leave.0, outbox.bell.0], INFINITE) {
                    Woken::Done(count) => break count,
                    Woken::Over => return,
                    Woken::Bell => {
                        if !outbox
                            .take()
                            .iter()
                            .all(|message| self.write(message, outbox))
                        {
                            self.cancel(&mut overlapped);
                            return;
                        }
                    }
                }
            };
            if count == 0 {
                return;
            }
            unpacker.add(&room[..count as usize]);
            loop {
                match unpacker.next() {
                    Ok(Some(message)) => heard(message),
                    Ok(None) => break,
                    Err(_) => return,
                }
            }
        }
    }

    fn write(&self, bytes: &[u8], outbox: &Outbox) -> bool {
        let Ok(done) = event() else { return false };
        let mut left = bytes;
        while !left.is_empty() {
            let mut overlapped = OVERLAPPED {
                hEvent: done.0,
                ..Default::default()
            };
            let written =
                unsafe { WriteFile(self.handle.0, Some(left), None, Some(&mut overlapped)) };
            if written.is_err_and(|error| error.code() != ERROR_IO_PENDING.to_hresult()) {
                return false;
            }
            match self.wait(&mut overlapped, &[outbox.leave.0], PATIENCE) {
                Woken::Done(count) if count > 0 => left = &left[count as usize..],
                _ => return false,
            }
        }
        true
    }

    fn overlapped(&self) -> OVERLAPPED {
        let _ = unsafe { ResetEvent(self.done.0) };
        OVERLAPPED {
            hEvent: self.done.0,
            ..Default::default()
        }
    }

    /// The first of the other events means leaving, the second one the bell. Windows never writes into the
    /// memory of a call that is over, because everything but the bell ends the call first.
    fn wait(&self, overlapped: &mut OVERLAPPED, others: &[HANDLE], patience: u32) -> Woken {
        let mut events = vec![overlapped.hEvent];
        events.extend_from_slice(others);
        let woken = unsafe { WaitForMultipleObjects(&events, false, patience) };
        if woken == WAIT_OBJECT_0 {
            let mut count = 0;
            let result =
                unsafe { GetOverlappedResult(self.handle.0, overlapped, &mut count, false) };
            return if result.is_ok() {
                Woken::Done(count)
            } else {
                Woken::Over
            };
        }
        if woken.0 == WAIT_OBJECT_0.0 + 2 {
            return Woken::Bell;
        }
        self.cancel(overlapped);
        Woken::Over
    }

    fn cancel(&self, overlapped: &mut OVERLAPPED) {
        let mut count = 0;
        unsafe {
            let _ = CancelIoEx(self.handle.0, Some(overlapped));
            let _ = GetOverlappedResult(self.handle.0, overlapped, &mut count, true);
        }
    }
}

fn path(name: &str) -> Vec<u16> {
    wide(format!(r"\\.\pipe\{name}"))
}
