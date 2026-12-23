//! Read the index and header records only. No member is unpacked to disk.
use crate::api::{Table, Trouble};
use std::{
    ffi::{c_int, c_void},
    io::Cursor,
};
use trellis_words::words;
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::*,
    },
    core::{PCSTR, w},
};

const CAP: usize = 50_000;
pub fn list(ext: &str, bytes: &[u8]) -> Result<Vec<Table>, Trouble> {
    let mut t = Table {
        name: words().archive.into(),
        rows: vec![vec![words().name.into(), words().size.into()]],
        heading: true,
        truncated: false,
    };
    if bytes.starts_with(b"PK") || matches!(ext, "zip" | "jar" | "jwpub" | "cbz" | "apk") {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Trouble::Broken)?;
        t.truncated = archive.len() > CAP;
        for n in 0..archive.len().min(CAP) {
            let file = archive.by_index_raw(n).map_err(|_| Trouble::Broken)?;
            let raw = file.name_raw();
            let name = if let Ok(s) = std::str::from_utf8(raw) {
                s.to_string()
            } else {
                let (decoded, _, bad) = encoding_rs::EUC_KR.decode(raw);
                if bad {
                    file.name()
                        .unwrap_or_else(|_| String::from_utf8_lossy(raw))
                        .into_owned()
                } else {
                    decoded.into_owned()
                }
            };
            t.rows.push(vec![
                name,
                if file.is_dir() {
                    String::new()
                } else {
                    size_text(file.size())
                },
            ]);
        }
    } else {
        system(bytes, &mut t)?
    }
    Ok(vec![t])
}

fn size_text(bytes: u64) -> String {
    let units = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.;
    let mut unit = 0;
    while value >= 1000. && unit + 1 < units.len() {
        value /= 1024.;
        unit += 1
    }
    if value < 10. {
        format!("{value:.1} {}", units[unit])
    } else {
        format!("{value:.0} {}", units[unit])
    }
}

type Ptr = *mut c_void;
type Configure = unsafe extern "C" fn(Ptr) -> c_int;
struct Archive(Ptr, Configure);
impl Drop for Archive {
    fn drop(&mut self) {
        unsafe {
            (self.1)(self.0);
        }
    }
}
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

fn system(data: &[u8], t: &mut Table) -> Result<(), Trouble> {
    // Windows 11 includes libarchive. Resolve the C ABI at runtime so that a
    // missing library or entry point cannot prevent startup on other versions.
    let library = Library(
        unsafe { LoadLibraryExW(w!("archiveint.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|_| Trouble::Unsupported)?,
    );
    unsafe {
        macro_rules! symbol {
            ($name:literal,$ty:ty) => {{
                let fun = GetProcAddress(library.0, PCSTR(concat!($name, "\0").as_ptr()))
                    .ok_or(Trouble::Unsupported)?;
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(fun)
            }};
        }
        let create = symbol!("archive_read_new", unsafe extern "C" fn() -> Ptr);
        let release = symbol!("archive_read_free", Configure);
        let formats = symbol!("archive_read_support_format_all", Configure);
        let filters = symbol!("archive_read_support_filter_all", Configure);
        let open = symbol!(
            "archive_read_open_memory",
            unsafe extern "C" fn(Ptr, *const u8, usize) -> c_int
        );
        let next = symbol!(
            "archive_read_next_header",
            unsafe extern "C" fn(Ptr, *mut Ptr) -> c_int
        );
        let path = symbol!(
            "archive_entry_pathname_w",
            unsafe extern "C" fn(Ptr) -> *const u16
        );
        let size = symbol!("archive_entry_size", unsafe extern "C" fn(Ptr) -> i64);
        let raw = create();
        if raw.is_null() {
            return Err(Trouble::Broken);
        }
        let _archive = Archive(raw, release);
        formats(raw);
        filters(raw);
        if open(raw, data.as_ptr(), data.len()) < 0 {
            return Err(Trouble::Broken);
        }
        loop {
            let mut entry = std::ptr::null_mut();
            let result = next(raw, &mut entry);
            if result == 1 {
                break;
            }
            if result < -20 || entry.is_null() {
                return Err(Trouble::Broken);
            }
            if t.rows.len() > CAP {
                t.truncated = true;
                break;
            }
            let p = path(entry);
            if p.is_null() {
                continue;
            }
            let mut len = 0;
            while len < 32768 && *p.add(len) != 0 {
                len += 1
            }
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let bytes = size(entry);
            let label = if bytes < 0 || name.ends_with('/') {
                String::new()
            } else {
                size_text(bytes as u64)
            };
            t.rows.push(vec![name, label]);
        }
    }
    Ok(())
}

#[test]
fn zip_index() {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("자료/첫째.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"abc").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert_eq!(
        list("zip", &bytes).unwrap()[0].rows[1],
        ["자료/첫째.txt", "3 B"]
    );
    assert!(list("zip", &bytes[..20]).is_err());
    assert_eq!(
        [1024, 6_081_740, 442_381_631_488].map(size_text),
        ["1.0 KB", "5.8 MB", "412 GB"]
    );
}
