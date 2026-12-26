//! Actions initiated by the user. Nothing here runs on the drawing thread.
use crate::WindowId;
use crate::windows::{Process, process_of};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Shutdown::*;
use windows::Win32::System::SystemServices::HIBERFILE_TYPE_FULL;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Owned, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Lock,
    Sleep,
    Hibernate,
    SignOut,
    Restart,
    ShutDown,
}

impl Power {
    pub fn asks(self) -> bool {
        matches!(self, Self::SignOut | Self::Restart | Self::ShutDown)
    }

    pub fn available(self) -> bool {
        unsafe {
            match self {
                Self::Hibernate => {
                    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
                    IsPwrHibernateAllowed() != 0
                        && GetPwrCapabilities(&mut caps) != 0
                        && caps.HiberFilePresent != 0
                        && u32::from(caps.HiberFileType) == HIBERFILE_TYPE_FULL
                }
                Self::Sleep => IsPwrSuspendAllowed() != 0,
                _ => true,
            }
        }
    }

    pub fn request(self) -> Result<()> {
        if !self.available() || std::env::var_os("TSUTA_HOME").is_some() {
            return Err(E_FAIL.into());
        }
        unsafe {
            match self {
                Self::Lock => LockWorkStation(),
                Self::SignOut => ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED),
                Self::Restart => {
                    with_shutdown_right(|| ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_FLAG_PLANNED))
                }
                Self::ShutDown => {
                    with_shutdown_right(|| ExitWindowsEx(EWX_POWEROFF, SHTDN_REASON_FLAG_PLANNED))
                }
                Self::Sleep | Self::Hibernate => with_shutdown_right(|| {
                    if SetSuspendState(u8::from(self == Self::Hibernate), 0, 0) != 0 {
                        Ok(())
                    } else {
                        Err(E_FAIL.into())
                    }
                }),
            }
        }
    }
}

/// Only enable the right Windows already gave the current user, and restore its previous state.
fn with_shutdown_right(action: impl FnOnce() -> Result<()>) -> Result<()> {
    unsafe {
        let mut token = Owned::<HANDLE>::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut *token,
        )?;
        let mut requested = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        let privilege = &mut requested.Privileges[0];
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut privilege.Luid)?;
        privilege.Attributes = SE_PRIVILEGE_ENABLED;
        let mut previous = TOKEN_PRIVILEGES::default();
        let mut size = size_of_val(&previous) as u32;
        AdjustTokenPrivileges(
            *token,
            false,
            Some(&requested),
            size,
            Some(&mut previous),
            Some(&mut size),
        )?;
        if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
            return Err(E_ACCESSDENIED.into());
        }
        let result = action();
        AdjustTokenPrivileges(*token, false, Some(&previous), 0, None, None)?;
        result
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bin {
    pub items: u64,
    pub bytes: u64,
}

impl Bin {
    pub fn read() -> Result<Self> {
        let mut info = SHQUERYRBINFO {
            cbSize: size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        unsafe { SHQueryRecycleBinW(None, &mut info) }?;
        Ok(Self {
            items: info.i64NumItems.max(0) as u64,
            bytes: info.i64Size.max(0) as u64,
        })
    }

    /// Don't empty a bin that visibly changed while the question was on screen.
    pub fn empty(self) -> Result<()> {
        if self.items == 0 || Self::read()? != self || std::env::var_os("TSUTA_HOME").is_some() {
            return Err(E_FAIL.into());
        }
        let flags = SHERB_NOCONFIRMATION | SHERB_NOSOUND | SHERB_NOPROGRESSUI;
        unsafe { SHEmptyRecycleBinW(None, None, flags) }
    }
}

/// The handle keeps the identity of the original process even after a window disappears.
#[derive(Debug)]
pub struct Closing {
    windows: Vec<WindowId>,
    pid: u32,
    process: OwnedHandle,
}

impl Closing {
    /// Post a normal close to the windows first. Keep a handle for a possible second request.
    pub fn ask(windows: &[(WindowId, u32)]) -> Result<Vec<Self>> {
        if std::env::var_os("TSUTA_HOME").is_some() {
            return Err(E_FAIL.into());
        }
        let mut asked = Vec::<Self>::new();
        for &(window, pid) in windows {
            if pid == 0 || pid == std::process::id() || process_of(window.handle()) != pid {
                continue;
            }
            let index = match asked.iter().position(|one| one.pid == pid) {
                Some(index) => index,
                None => {
                    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
                    let handle = unsafe { OpenProcess(access, false, pid)? };
                    let process = unsafe { OwnedHandle::from_raw_handle(handle.0) };
                    asked.push(Self {
                        windows: Vec::new(),
                        pid,
                        process,
                    });
                    asked.len() - 1
                }
            };
            if process_of(window.handle()) == pid {
                unsafe { PostMessageW(Some(window.handle()), WM_CLOSE, WPARAM(0), LPARAM(0)) }?;
                asked[index].windows.push(window);
            }
        }
        if asked.is_empty() {
            Err(E_FAIL.into())
        } else {
            Ok(asked)
        }
    }

    /// Only a surviving window of the process that got the first request may be force-closed.
    pub fn end(self) -> Result<()> {
        if std::env::var_os("TSUTA_HOME").is_some() {
            return Err(E_FAIL.into());
        }
        unsafe {
            let first = HANDLE(self.process.as_raw_handle());
            if WaitForSingleObject(first, 0) != WAIT_TIMEOUT
                || !self.windows.iter().any(|id| {
                    process_of(id.handle()) == self.pid && IsWindowVisible(id.handle()).as_bool()
                })
            {
                return Ok(());
            }
            let mut critical = BOOL::default();
            IsProcessCritical(first, &mut critical)?;
            if critical.as_bool() || process_of(GetShellWindow()) == self.pid {
                return Err(E_ACCESSDENIED.into());
            }
            // A shared host may have unrelated apps in the same process.
            let path = Process::open(self.pid)
                .and_then(|process| process.path())
                .ok_or(E_ACCESSDENIED)?;
            let exe = path.file_name().ok_or(E_ACCESSDENIED)?;
            if ["ApplicationFrameHost.exe", "svchost.exe", "dllhost.exe"]
                .iter()
                .any(|name| exe.eq_ignore_ascii_case(std::ffi::OsStr::new(name)))
            {
                return Err(E_ACCESSDENIED.into());
            }
            let process = Owned::new(OpenProcess(PROCESS_TERMINATE, false, self.pid)?);
            if WaitForSingleObject(first, 0) == WAIT_TIMEOUT {
                TerminateProcess(*process, 1)?;
            }
            Ok(())
        }
    }
}
