//! Use the actual phone book for per-user and all-users profiles. Saved dial
//! parameters stay on this thread and go straight back to RAS.
use super::{Problem, VpnId, VpnState};
use crate::text::until_end;
use windows::Win32::NetworkManagement::Rras::*;
use windows::core::{BOOL, HSTRING, PCWSTR};

fn rows<T: Default + Clone>(mut read: impl FnMut(&mut [T], &mut u32, &mut u32) -> u32) -> Vec<T> {
    let mut rows = vec![T::default()];
    for _ in 0..3 {
        let mut bytes = size_of_val(rows.as_slice()) as u32;
        let mut count = 0;
        match read(&mut rows, &mut bytes, &mut count) {
            0 => {
                rows.truncate(count as usize);
                return rows;
            }
            ERROR_BUFFER_TOO_SMALL => rows.resize(
                (bytes as usize).div_ceil(size_of::<T>()).max(1),
                T::default(),
            ),
            _ => break,
        }
    }
    vec![]
}

pub(super) struct Entry {
    pub id: VpnId,
    pub live: Option<(HRASCONN, VpnState)>,
    needs_password: bool,
}

fn properties(id: &VpnId) -> Option<RASENTRYW> {
    let mut data = vec![RASENTRYW::default()];
    let (book, name) = (HSTRING::from(&id.book), HSTRING::from(&id.name));
    for _ in 0..2 {
        data[0].dwSize = size_of::<RASENTRYW>() as u32;
        let mut size = size_of_val(data.as_slice()) as u32;
        let code = unsafe {
            RasGetEntryPropertiesW(&book, &name, Some(data.as_mut_ptr()), &mut size, None, None)
        };
        match code {
            0 => return (data[0].dwType == RASET_Vpn).then_some(data[0]),
            ERROR_BUFFER_TOO_SMALL => data.resize(
                (size as usize).div_ceil(size_of::<RASENTRYW>()).max(1),
                RASENTRYW::default(),
            ),
            _ => break,
        }
    }
    None
}

fn state(handle: HRASCONN) -> Option<VpnState> {
    let mut status = RASCONNSTATUSW {
        dwSize: size_of::<RASCONNSTATUSW>() as u32,
        ..Default::default()
    };
    if unsafe { RasGetConnectStatusW(handle, &mut status) } != 0 {
        return None;
    }
    if status.rasconnstate == RASCS_Connected {
        Some(VpnState::Connected)
    } else if status.rasconnstate == RASCS_Disconnected {
        None
    } else {
        Some(VpnState::Changing)
    }
}

pub(super) fn entries() -> Vec<Entry> {
    let live = rows(|r: &mut [RASCONNW], size, count| {
        r[0].dwSize = size_of::<RASCONNW>() as u32;
        unsafe { RasEnumConnectionsW(Some(r.as_mut_ptr()), size, count) }
    });
    rows(|r: &mut [RASENTRYNAMEW], size, count| {
        r[0].dwSize = size_of::<RASENTRYNAMEW>() as u32;
        unsafe {
            RasEnumEntriesW(
                PCWSTR::null(),
                PCWSTR::null(),
                Some(r.as_mut_ptr()),
                size,
                count,
            )
        }
    })
    .into_iter()
    .filter_map(|row| {
        let id = VpnId {
            name: until_end(&row.szEntryName),
            book: until_end(&row.szPhonebookPath),
            all_users: row.dwFlags & REN_AllUsers != 0,
        };
        let p = properties(&id)?;
        let live = live
            .iter()
            .find(|c| {
                if c.guidEntry != Default::default() && p.guidId != Default::default() {
                    return c.guidEntry == p.guidId;
                }
                let book = until_end(&c.szPhonebook);
                until_end(&c.szEntryName).eq_ignore_ascii_case(&id.name)
                    && (book.is_empty() || book.eq_ignore_ascii_case(&id.book))
            })
            .and_then(|c| state(c.hrasconn).map(|s| (c.hrasconn, s)));
        let needs_password = p.dwfOptions & (RASEO_UseLogonCredentials | RASEO_RequireEAP) == 0
            && p.dwfOptions2 & RASEO2_RequireMachineCertificates == 0;
        Some(Entry {
            id,
            live,
            needs_password,
        })
    })
    .collect()
}

impl Entry {
    fn dial_params(&self) -> Result<RASDIALPARAMSW, Problem> {
        let mut params = RASDIALPARAMSW {
            dwSize: size_of::<RASDIALPARAMSW>() as u32,
            ..Default::default()
        };
        for (dst, src) in params
            .szEntryName
            .iter_mut()
            .zip(self.id.name.encode_utf16())
        {
            *dst = src;
        }
        let book = HSTRING::from(&self.id.book);
        let mut saved = BOOL::default();
        let code = unsafe { RasGetEntryDialParamsW(&book, &mut params, &mut saved) };
        if code != 0 || (self.needs_password && (!saved.as_bool() || params.szUserName[0] == 0)) {
            return Err(Problem::VpnSignIn);
        }
        Ok(params)
    }
    pub fn missing_password(&self) -> bool {
        self.needs_password && self.dial_params().is_err()
    }
    pub fn change(&self, on: bool) -> Result<(), Problem> {
        if !on {
            let (handle, _) = self.live.ok_or(Problem::Vpn)?;
            return (unsafe { RasHangUpW(handle) } == 0)
                .then_some(())
                .ok_or(Problem::Vpn);
        }
        let book = HSTRING::from(&self.id.book);
        let params = self.dial_params()?;
        let mut handle = HRASCONN::default();
        let code = unsafe { RasDialW(None, &book, &params, 0, None, &mut handle) };
        if code == 0 {
            return Ok(());
        }
        if !handle.0.is_null() {
            unsafe {
                RasHangUpW(handle);
            }
        }
        match code {
            ERROR_AUTHENTICATION_FAILURE | ERROR_PASSWD_EXPIRED => Err(Problem::VpnSignIn),
            _ => Err(Problem::Vpn),
        }
    }
}
