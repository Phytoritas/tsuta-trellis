//! Names and icons of programs, asked from the Explorer library. This can touch the disk, so it runs on a worker.

use super::Program;
use crate::Picture;
use crate::text::{taken, wide};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub name: String,
    pub icon: Option<Picture>,
}

pub(super) fn look(program: &Program, window: Option<HWND>, side: u32) -> Look {
    let app = program
        .app_id
        .as_ref()
        .and_then(|id| item(format!("shell:AppsFolder\\{id}")).ok());
    let file = program.path.as_ref().and_then(|path| item(path).ok());
    let shown = |item: &IShellItem2| {
        unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }
            .ok()
            .and_then(taken)
    };
    let name = app
        .as_ref()
        .and_then(shown)
        .or_else(|| file.as_ref().and_then(description));
    let name = name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    let icon = [&app, &file]
        .into_iter()
        .flatten()
        // Now and then the library refuses while the PC is very busy, and answers right afterwards.
        .find_map(|item| icon(item, side).or_else(|_| icon(item, side)).ok());
    Look {
        name: name.unwrap_or_else(|| program.short_name()),
        icon: icon.or_else(|| window.and_then(window_icon)),
    }
}

fn item(name: impl AsRef<std::ffi::OsStr>) -> Result<IShellItem2> {
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide(name).as_ptr()), None) }
}

fn description(item: &IShellItem2) -> Option<String> {
    unsafe { item.GetString(&PKEY_FileDescription) }
        .ok()
        .and_then(taken)
}

/// What a program calls itself. Call it on a worker with COM.
pub(crate) fn described(path: &std::path::Path) -> Option<String> {
    let name = description(&item(path).ok()?)?.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

fn icon(item: &IShellItem2, side: u32) -> Result<Picture> {
    Picture::icon_of(&item.cast()?, side)
}

/// The icon of a file, a program or anything else Explorer has a name for. Call it on a worker with COM.
pub fn icon_of(name: impl AsRef<std::ffi::OsStr>, side: u32) -> Result<Picture> {
    icon(&item(name)?, side)
}

/// The program gets a tenth of a second to answer. The icon stays its own, so it is not destroyed here.
fn window_icon(window: HWND) -> Option<Picture> {
    let mut answer = 0usize;
    let how = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT;
    let icon = unsafe {
        let which = WPARAM(ICON_BIG as usize);
        SendMessageTimeoutW(
            window,
            WM_GETICON,
            which,
            LPARAM(0),
            how,
            100,
            Some(&mut answer),
        );
        if answer == 0 {
            GetClassLongPtrW(window, GCLP_HICON)
        } else {
            answer
        }
    };
    (icon != 0)
        .then(|| Picture::from_icon(HICON(icon as *mut _)).ok())
        .flatten()
}
