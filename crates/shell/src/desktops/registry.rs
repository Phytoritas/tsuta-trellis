//! Read Explorer's order, including unnamed desktops. The Desktops subkeys alone can be stale.
use super::{Desktop, Desktops};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::core::{GUID, HSTRING, Owned, PCWSTR, Result, w};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

pub struct Watch(Arc<OwnedHandle>);

impl Watch {
    pub fn start(mut report: impl FnMut(Desktops) + Send + 'static) -> Option<Self> {
        let event = unsafe { CreateEventW(None, true, false, None) }.ok()?;
        let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(event.0) });
        let own = stop.clone();
        std::thread::Builder::new()
            .name("virtual desktops".into())
            .spawn(move || {
                let Ok(changes) = Changes::open() else { return };
                let mut last = Desktops::default();
                loop {
                    if let Ok(now) = changes.read()
                        && now != last
                        && now.current.is_some()
                    {
                        report(now.clone());
                        last = now;
                    }
                    if !changes.wait(HANDLE(own.as_raw_handle()), INFINITE) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self(stop))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(HANDLE(self.0.as_raw_handle())) };
    }
}

struct Key {
    key: Owned<HKEY>,
    event: Owned<HANDLE>,
}

impl Key {
    fn open(name: &str) -> Result<Self> {
        let mut key = Owned::default();
        let name = HSTRING::from(format!(r"{EXPLORER}\{name}"));
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &name, None, KEY_READ, &mut *key) }.ok()?;
        let event = unsafe { Owned::new(CreateEventW(None, false, false, None)?) };
        let key = Self { key, event };
        key.arm()?;
        Ok(key)
    }

    fn arm(&self) -> Result<()> {
        let filter = REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET;
        unsafe { RegNotifyChangeKeyValue(*self.key, true, filter, Some(*self.event), true) }.ok()
    }

    fn binary(&self, name: PCWSTR) -> Result<Vec<u8>> {
        let mut size = 0;
        unsafe {
            RegGetValueW(
                *self.key,
                None,
                name,
                RRF_RT_REG_BINARY,
                None,
                None,
                Some(&mut size),
            )
            .ok()?;
            if size == 0 || size > 64 * 1024 {
                return Err(E_FAIL.into());
            }
            let mut bytes = vec![0; size as usize];
            RegGetValueW(
                *self.key,
                None,
                name,
                RRF_RT_REG_BINARY,
                None,
                Some(bytes.as_mut_ptr().cast()),
                Some(&mut size),
            )
            .ok()?;
            bytes.truncate(size as usize);
            Ok(bytes)
        }
    }

    fn name(&self, id: GUID) -> String {
        let key = HSTRING::from(format!(r"Desktops\{{{id:?}}}"));
        let mut name = [0u16; 512];
        let mut size = size_of_val(&name) as u32;
        if unsafe {
            RegGetValueW(
                *self.key,
                &key,
                w!("Name"),
                RRF_RT_REG_SZ,
                None,
                Some(name.as_mut_ptr().cast()),
                Some(&mut size),
            )
        }
        .is_err()
        {
            return String::new();
        }
        crate::text::until_end(&name).trim().to_owned()
    }
}

pub(super) struct Changes {
    common: Key,
    session: Option<Key>,
}

impl Changes {
    pub fn open() -> Result<Self> {
        let common = Key::open("VirtualDesktops")?;
        // Older versions store the active desktop separately for each login.
        let mut id = 0;
        let session = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) }
            .ok()
            .and_then(|_| Key::open(&format!(r"SessionInfo\{id}\VirtualDesktops")).ok());
        Ok(Self { common, session })
    }

    pub fn read(&self) -> Result<Desktops> {
        let active = |key: &Key| key.binary(w!("CurrentVirtualDesktop")).ok();
        let ids = self.common.binary(w!("VirtualDesktopIDs"))?;
        let current = active(&self.common).or_else(|| self.session.as_ref().and_then(active));
        let desks = parse(&ids, current.as_deref(), |id| self.common.name(id));
        if desks.order.is_empty() {
            Err(E_FAIL.into())
        } else {
            Ok(desks)
        }
    }

    fn wait(&self, stop: HANDLE, ms: u32) -> bool {
        let mut events = Vec::with_capacity(3);
        if !stop.is_invalid() {
            events.push(stop);
        }
        let first = events.len();
        events.push(*self.common.event);
        if let Some(key) = &self.session {
            events.push(*key.event);
        }
        let at = unsafe { WaitForMultipleObjects(&events, false, ms) };
        match (at.0 as usize).checked_sub(first) {
            Some(0) => self.common.arm().is_ok(),
            Some(1) => self.session.as_ref().is_some_and(|key| key.arm().is_ok()),
            _ => false,
        }
    }

    pub fn until(&self, end: Instant, done: impl Fn(&Desktops) -> bool) -> Result<Desktops> {
        let end = end.min(Instant::now() + Duration::from_millis(1200));
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || !self.wait(HANDLE::default(), left.as_millis() as u32) {
                return Err(E_FAIL.into());
            }
            if let Ok(now) = self.read()
                && done(&now)
            {
                return Ok(now);
            }
        }
    }
}

fn parse(ids: &[u8], current: Option<&[u8]>, name: impl Fn(GUID) -> String) -> Desktops {
    let (chunks, rest) = ids.as_chunks::<16>();
    if !rest.is_empty() {
        return Desktops::default();
    }
    let active = chunks.iter().position(|id| Some(id.as_slice()) == current);
    let order = chunks
        .iter()
        .map(|bytes| {
            // The registry stores GUIDs in Windows' native little-endian layout.
            let id = unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<GUID>()) };
            Desktop { id, name: name(id) }
        })
        .collect();
    Desktops {
        order,
        current: active.or((chunks.len() == 1 && current.is_none()).then_some(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_guids_in_explorers_order() {
        let first = [3u8; 16];
        let mut second = [0; 16];
        second[..4].copy_from_slice(&[0x44, 0x33, 0x22, 0x11]);
        let ids = [first, second].concat();
        let desks = parse(&ids, Some(&second), |id| {
            if id.data1 == 0x11223344 {
                "서재".into()
            } else {
                String::new()
            }
        });
        assert_eq!(desks.current, Some(1));
        assert_eq!(desks.order[0].name, "");
        assert_eq!(desks.order[1].name, "서재");
        assert!(parse(&ids[..31], None, |_| String::new()).order.is_empty());
        assert!(
            parse(&ids, Some(&[5; 16]), |_| String::new())
                .current
                .is_none()
        );
        assert_eq!(parse(&first, None, |_| String::new()).current, Some(0));
    }
}
