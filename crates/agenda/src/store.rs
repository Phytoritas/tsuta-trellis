//! One per-user file. The temporary copy contains only ciphertext.
use crate::clock::{Span, Window};
use crate::{Answer, Calendar, Event, EventId, Keys, Service, Trouble};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW};
use windows::core::{HSTRING, PCWSTR};

const FILE: &str = "agenda.dat";
const MAXIMUM: u64 = 64 * 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
pub struct Saved {
    pub keys: Option<Keys>,
    pub login: Option<Login>,
}

#[derive(Serialize, Deserialize)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    pub until: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Login {
    pub tokens: Tokens,
    pub account: String,
    pub books: Vec<Book>,
    pub heard: Option<i64>,
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    pub calendar: Calendar,
    pub events: BTreeMap<String, Item>,
    pub cursors: Vec<(Window, String)>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub title: Option<String>,
    pub memo: String,
    pub span: Span,
    pub editable: bool,
    pub repeats: bool,
    pub etag: Option<String>,
}

impl Login {
    pub fn events(&self, service: Service) -> Vec<Event> {
        let mut events = Vec::new();
        for book in self.books.iter().filter(|b| b.calendar.shown) {
            for (id, item) in &book.events {
                let Ok(time) = item.span.time() else { continue };
                events.push(Event {
                    id: EventId { service, calendar: book.calendar.id.clone(), id: id.clone() },
                    title: item.title.clone(),
                    memo: item.memo.clone(),
                    time,
                    editable: item.editable && book.calendar.writable,
                    repeats: item.repeats,
                });
            }
        }
        events.sort_by_key(|event| match event.time {
            crate::Time::Days { first, .. } => (first, 0),
            crate::Time::Hours { date, begin, .. } => (date, begin + 1),
        });
        events
    }
}

pub fn read(folder: &Path) -> Answer<[Saved; 2]> {
    let path = folder.join(FILE);
    match fs::metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Ok(file) if file.len() <= MAXIMUM => {}
        _ => return Err(Trouble::Other),
    }
    let encrypted = fs::read(path).map_err(|_| Trouble::Other)?;
    let plain = protect(&encrypted, false)?;
    serde_json::from_slice(&plain).map_err(|_| Trouble::Other)
}

pub fn write(folder: &Path, saved: &[Saved; 2]) -> Answer<()> {
    fs::create_dir_all(folder).map_err(|_| Trouble::Other)?;
    let target = folder.join(FILE);
    if saved.iter().all(|s| s.keys.is_none()) {
        return match fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(Trouble::Other),
        };
    }
    let plain = serde_json::to_vec(saved).map_err(|_| Trouble::Other)?;
    let encrypted = protect(&plain, true)?;
    if encrypted.len() as u64 > MAXIMUM {
        return Err(Trouble::Other);
    }
    let temp = folder.join("agenda.dat.new");
    let replace = || -> Answer<()> {
        let mut file = File::create(&temp).map_err(|_| Trouble::Other)?;
        file.write_all(&encrypted).and_then(|()| file.sync_all()).map_err(|_| Trouble::Other)?;
        drop(file);
        let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
        unsafe { MoveFileExW(&HSTRING::from(temp.as_path()), &HSTRING::from(target.as_path()), flags) }
            .map_err(|_| Trouble::Other)
    };
    let result = replace();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn protect(bytes: &[u8], encrypt: bool) -> Answer<Vec<u8>> {
    if bytes.is_empty() || bytes.len() as u64 > MAXIMUM {
        return Err(Trouble::Other);
    }
    let from = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB::default();
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // DPAPI allocates the result with LocalAlloc. Omitting LOCAL_MACHINE binds it to the current user.
    unsafe {
        if encrypt {
            CryptProtectData(&from, PCWSTR::null(), None, None, None, flags, &mut to)
        } else {
            CryptUnprotectData(&from, None, None, None, None, flags, &mut to)
        }
        .map_err(|_| Trouble::Other)?;
        if to.pbData.is_null() {
            return Err(Trouble::Other);
        }
        let value = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData.cast())));
        Ok(value)
    }
}
