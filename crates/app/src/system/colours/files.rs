//! File and folder attributes belong to the previous icon as much as the ini keys.
use std::fs;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::Path;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, PCWSTR};

pub const READ: u32 = FILE_ATTRIBUTE_READONLY.0;
pub const HIDDEN: u32 = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;
const WRITABLE: u32 =
    READ | HIDDEN | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED.0 | FILE_ATTRIBUTE_ARCHIVE.0 | FILE_ATTRIBUTE_TEMPORARY.0;

fn attributes(path: &Path, flags: u32) -> Result<()> {
    let bits = flags & WRITABLE;
    let flags = if bits == 0 { FILE_ATTRIBUTE_NORMAL } else { FILE_FLAGS_AND_ATTRIBUTES(bits) };
    unsafe { SetFileAttributesW(&HSTRING::from(path), flags).map_err(Error::other) }
}

/// The entry comes from FindFirstFile, before anything can open a placeholder.
pub fn read(path: &Path) -> Result<(Option<Vec<u8>>, u32)> {
    if let Some(entry) = trellis_files::named(path) {
        if entry.link || entry.folder || entry.online_only || entry.size > 1024 * 1024 {
            return Err(ErrorKind::InvalidData.into());
        }
        return Ok((Some(fs::read(path)?), entry.attributes));
    }
    if path.try_exists()? {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok((None, 0))
}

/// Write the whole file beside the destination. A failed write must never
/// truncate an existing desktop.ini or the only copy of the undo record.
pub fn save(path: &Path, data: &[u8], previous: Option<u32>, flags: u32) -> Result<()> {
    let temp = path.with_file_name(format!(".trellis-{:?}.tmp", windows::core::GUID::new().map_err(Error::other)?));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        if let Some(old) = previous {
            if old & READ != 0 {
                attributes(path, old & !READ)?;
            }
            let result = unsafe {
                ReplaceFileW(
                    &HSTRING::from(path),
                    &HSTRING::from(temp.as_path()),
                    PCWSTR::null(),
                    REPLACE_FILE_FLAGS(0),
                    None,
                    None,
                )
            };
            if let Err(error) = result {
                if old & READ != 0 {
                    let _ = attributes(path, old);
                }
                return Err(Error::other(error));
            }
        } else {
            unsafe { MoveFileExW(&HSTRING::from(temp.as_path()), &HSTRING::from(path), MOVEFILE_WRITE_THROUGH) }
                .map_err(Error::other)?;
        }
        attributes(path, flags)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn update(
    folder: &Path,
    current: &(Option<Vec<u8>>, u32),
    next: Option<&[u8]>,
    flags: u32,
    old: u32,
    target: u32,
) -> Result<()> {
    let path = folder.join("desktop.ini");
    if read(&path)? != *current {
        return Err(ErrorKind::InvalidData.into());
    }
    let previous = current.0.as_ref().map(|_| current.1);
    if target != old {
        attributes(folder, target)?;
    }
    let changed = (|| match next {
        Some(bytes) => save(&path, bytes, previous, flags),
        None => {
            if current.1 & READ != 0 {
                attributes(&path, current.1 & !READ)?;
            }
            fs::remove_file(&path)
        }
    })();
    if changed.is_err() {
        if target != old {
            let _ = attributes(folder, old);
        }
        if let Ok((bytes, now)) = read(&path) {
            // Replacement may have worked even though setting the final
            // attributes failed. Undo that replacement only if it is ours.
            if bytes.as_deref() == next && bytes != current.0 {
                if let Some(before) = &current.0 {
                    let _ = save(&path, before, Some(now), current.1);
                } else {
                    let _ = attributes(&path, now & !READ);
                    let _ = fs::remove_file(&path);
                }
            } else if bytes == current.0 && previous.is_some() {
                let _ = attributes(&path, current.1);
            }
        }
    }
    changed?;
    let name = HSTRING::from(folder);
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(name.as_ptr().cast()), None);
        if let Some(parent) = folder.parent() {
            let name = HSTRING::from(parent);
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(name.as_ptr().cast()), None);
        }
    }
    Ok(())
}
