//! The programs the user pinned to the taskbar of Windows. They are only read, for the first start.

use super::{Pin, Target};
use crate::text::{taken, wide};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::core::{PCWSTR, w};

const TRELLIS: &str = "tsuta-trellis.exe";

/// In the order they have there. Trellis comes first when it is installed and not among them.
pub(super) fn pins_of_taskbar() -> Vec<Pin> {
    let list = value(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband"),
        w!("Favorites"),
        RRF_RT_REG_BINARY,
    );
    let mut pins: Vec<Pin> = entries(&list).filter_map(pin).collect();
    let is_trellis = |pin: &Pin| pin.target.key().ends_with(TRELLIS);
    if !pins.iter().any(is_trellis)
        && let Some(path) = installed(TRELLIS)
    {
        let trellis = Pin {
            name: "Trellis".to_owned(),
            target: Target::File(path),
            window_id: None,
            arguments: String::new(),
            folder: None,
        };
        pins.insert(0, trellis);
    }
    pins
}

/// Empty when it is missing.
fn value(key: PCWSTR, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Vec<u8> {
    let mut size = 0;
    let mut bytes = Vec::new();
    unsafe {
        let root = HKEY_CURRENT_USER;
        if RegGetValueW(root, key, name, kind, None, None, Some(&mut size)).is_ok() {
            bytes.resize(size as usize, 0);
            let place = Some(bytes.as_mut_ptr().cast());
            if RegGetValueW(root, key, name, kind, None, place, Some(&mut size)).is_err() {
                size = 0;
            }
        }
    }
    bytes.truncate(size as usize);
    bytes
}

/// Installed or beside Tsuta Win. Call on a worker.
pub fn trellis_path() -> Option<PathBuf> {
    let sibling = || {
        Some(std::env::current_exe().ok()?.with_file_name(TRELLIS)).filter(|path| path.is_file())
    };
    installed(TRELLIS).or_else(sibling)
}

/// Where a program is that told Windows its name.
fn installed(program: &str) -> Option<PathBuf> {
    let key = wide(format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{program}"
    ));
    let bytes = value(PCWSTR(key.as_ptr()), PCWSTR::null(), RRF_RT_REG_SZ);
    let pairs = bytes.as_chunks::<2>().0;
    let letters: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    let path = PathBuf::from(crate::text::until_end(&letters).trim_matches('"'));
    path.is_file().then_some(path)
}

/// Every pin is a zero, the length and a place in the shell. The last byte is 255.
fn entries(mut list: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let (0, rest) = list.split_first()? else {
            return None;
        };
        let (length, rest) = rest.split_first_chunk::<4>()?;
        let (place, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        list = rest;
        Some(place)
    })
    .filter(|place| is_place(place))
}

/// Whether the parts of a place, each with its length in front, lead exactly to the zero at its end.
fn is_place(mut place: &[u8]) -> bool {
    while let Some(length) = place.first_chunk::<2>() {
        match u16::from_le_bytes(*length) {
            0 => return true,
            length if length > 2 && usize::from(length) <= place.len() => {
                place = &place[usize::from(length)..];
            }
            _ => return false,
        }
    }
    false
}

fn pin(place: &[u8]) -> Option<Pin> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromIDList(place.as_ptr().cast::<ITEMIDLIST>()).ok()?;
        let text = |key: &PROPERTYKEY| {
            let text = item.GetString(key).ok().and_then(taken);
            text.filter(|text| !text.is_empty())
        };
        let id = text(&PKEY_AppUserModel_ID);
        let file = text(&PKEY_Link_TargetParsingPath).map(PathBuf::from);
        let file = file.filter(|path| path.is_absolute() && path.is_file());
        let packaged = id.clone().filter(|id| id.contains('!')).map(Target::App);
        let target = packaged
            .or(file.map(Target::File))
            .or_else(|| id.clone().map(Target::App))?;
        let name = taken(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?;
        let is_file = matches!(target, Target::File(_));
        let arguments = text(&PKEY_Link_Arguments).filter(|_| is_file);
        Some(Pin {
            name: without_ending(&name),
            target,
            window_id: id.filter(|_| is_file),
            arguments: arguments.unwrap_or_default(),
            folder: None,
        })
    }
}

/// Explorer can be told to show the endings of links.
fn without_ending(name: &str) -> String {
    let is_link = Path::new(name)
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("lnk"));
    name[..name.len() - if is_link { 4 } else { 0 }].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_the_taskbar_is_cut_into_places() {
        let place = [4, 0, 1, 2, 3, 0, 9, 0, 0];
        let broken = [9, 0, 1, 0, 0];
        let mut list = Vec::new();
        for entry in [&place[..], &broken[..], &place[..]] {
            list.push(0);
            list.extend((entry.len() as u32).to_le_bytes());
            list.extend(entry);
        }
        list.push(255);
        assert_eq!(entries(&list).collect::<Vec<_>>(), [&place[..], &place[..]]);
        assert_eq!(entries(&list[..12]).count(), 0);
        assert_eq!(entries(&[]).count(), 0);
    }

    #[test]
    fn links_lose_their_ending() {
        assert_eq!(without_ending("Editor.lnk"), "Editor");
        assert_eq!(without_ending("파일 탐색기"), "파일 탐색기");
    }

    #[test]
    fn the_pins_of_this_user_can_be_started() {
        let _com = crate::pump::Apartment::single();
        assert!(
            pins_of_taskbar()
                .iter()
                .all(|pin| !pin.name.is_empty() && !pin.target.key().is_empty())
        );
    }
}
