//! Finds out what every open window shows, as far as Windows and the programs tell it.

use super::model::*;
use crate::monitors::{monitor_of, monitors};
use crate::text::taken;
use crate::tidy::whole_window;
use crate::windows::{
    Cloak, Facts, Program, process_of, recent_of, seen_frame, title, top_windows,
};
use crate::workspace::link::TrellisWindow;
use crate::{Rect, WindowId};
use std::collections::HashMap;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, Interface, Result};

/// The windows of the current desktop from front to back, without those of this program.
pub(super) fn windows_now(trellis: &[TrellisWindow]) -> Vec<DeskWindow> {
    let folders = open_folders().unwrap_or_default();
    let documents = open_documents().unwrap_or_default();
    let mut recent: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut found = Vec::new();
    for window in open_windows() {
        let program = Program::of(window);
        let title = title(window);
        let Some(place) = place_of(window) else {
            continue;
        };
        let known = trellis
            .iter()
            .find(|known| known.window as isize == window.0 as isize);
        let folder = folders.iter().find(|(id, _)| *id == WindowId::from(window));
        let (what, certainty) = if let Some(known) = known {
            (What::Trellis(known.clone()), Certainty::Exact)
        } else if let Some((_, folder)) = folder {
            (What::Folder(folder.clone()), Certainty::Exact)
        } else if let Some(file) = document_of(&title, documents.iter()) {
            (What::Document(file.clone()), Certainty::Exact)
        } else {
            let files = recent.entry(program.key.clone()).or_insert_with(|| {
                recent_of(&program)
                    .into_iter()
                    .map(|recent| recent.path)
                    .filter(|path| path.is_file())
                    .collect()
            });
            match document_of(&title, files.iter()) {
                Some(file) => (What::Document(file.clone()), Certainty::Likely),
                None => (What::Program, Certainty::ProgramOnly),
            }
        };
        found.push(DeskWindow {
            what,
            certainty,
            title,
            path: program.path,
            app_id: program.app_id,
            place,
        });
    }
    found
}

pub(super) fn open_windows() -> Vec<HWND> {
    let own = std::process::id();
    let is_here = |window: &HWND| {
        let facts = Facts::read(*window, |_| false);
        facts.counts() && facts.cloak == Cloak::None && process_of(*window) != own
    };
    top_windows().into_iter().filter(is_here).collect()
}

fn place_of(window: HWND) -> Option<Place> {
    let handle = monitor_of(window);
    let monitor = monitors()
        .into_iter()
        .find(|monitor| monitor.handle == handle)?;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(window, &mut placement) }.ok()?;
    let stand = match unsafe { (IsIconic(window).as_bool(), IsZoomed(window).as_bool()) } {
        (true, _) => Stand::Minimized,
        (_, true) => Stand::Maximized,
        _ => Stand::Usual,
    };
    let frame = match stand {
        Stand::Usual => seen_frame(window).or_else(|| whole_window(window))?,
        // Windows counts these from the corner of the free area.
        _ => Rect::from(placement.rcNormalPosition).moved(
            monitor.work.left - monitor.area.left,
            monitor.work.top - monitor.area.top,
        ),
    };
    Some(Place {
        frame,
        stand,
        monitor,
    })
}

/// The folders that Explorer shows, by the number of the window. A window with several tabs is there once for
/// every tab, and its title tells which one is in front.
pub(super) fn open_folders() -> Result<Vec<(WindowId, PathBuf)>> {
    let mut found: Vec<(WindowId, PathBuf)> = Vec::new();
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        for index in 0..windows.Count()? {
            let folder = || -> Result<(WindowId, PathBuf, bool)> {
                let browser: IWebBrowser2 = windows.Item(&VARIANT::from(index))?.cast()?;
                let window = WindowId(browser.HWND()?.0 as isize);
                let address = String::from_utf16_lossy(&browser.LocationURL()?);
                let path = path_of(&address).ok_or_else(Error::empty)?;
                let name = String::from_utf16_lossy(&browser.LocationName()?);
                Ok((window, path, title(window.handle()).starts_with(&name)))
            };
            let Ok((window, path, in_front)) = folder() else {
                continue;
            };
            match found.iter_mut().find(|(known, _)| *known == window) {
                Some(known) if in_front => known.1 = path,
                Some(_) => {}
                None => found.push((window, path)),
            }
        }
    }
    Ok(found)
}

/// The path behind the address of a folder. PathCreateFromUrlW reads every escaped byte as a letter of its own,
/// which breaks Korean names, so the bytes are put together here.
pub(crate) fn path_of(address: &str) -> Option<PathBuf> {
    let rest = address.strip_prefix("file://")?;
    let (start, rest) = rest
        .strip_prefix('/')
        .map_or(("//", rest), |rest| ("", rest));
    let mut bytes = start.as_bytes().to_vec();
    let mut left = rest.as_bytes();
    while let [first, after @ ..] = left {
        let escaped = after
            .get(..2)
            .filter(|_| *first == b'%')
            .and_then(|digits| str::from_utf8(digits).ok());
        if let Some(byte) = escaped.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            bytes.push(byte);
            left = &after[2..];
        } else {
            bytes.push(*first);
            left = after;
        }
    }
    Some(String::from_utf8(bytes).ok()?.replace('/', r"\").into())
}

/// Files that programs have announced as open. Office does this for every document.
fn open_documents() -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    unsafe {
        let context = CreateBindCtx(0)?;
        let all = GetRunningObjectTable(0)?.EnumRunning()?;
        let mut next = [None];
        while all.Next(&mut next, None).is_ok() {
            let Some(object) = next[0].take() else { break };
            let name = object
                .GetDisplayName(&context, None)
                .ok()
                .and_then(taken)
                .map(PathBuf::from);
            found.extend(
                name.filter(|path| {
                    path.is_absolute() && path.extension().is_some() && path.is_file()
                }),
            );
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitors::TruePixels;
    use crate::pump::Apartment;
    use crate::windows::tests::TestWindow;

    #[test]
    fn the_lists_of_open_things_can_be_read() {
        let _com = Apartment::single();
        assert!(
            open_folders()
                .unwrap()
                .iter()
                .all(|(window, _)| window.0 != 0)
        );
        assert!(
            open_documents()
                .unwrap()
                .iter()
                .all(|file| file.is_absolute())
        );
    }

    #[test]
    fn addresses_of_folders_become_paths() {
        let path = |address| path_of(address).unwrap().display().to_string();
        assert_eq!(path("file:///C:/a%20b/%EC%82%AC%EC%A7%84"), r"C:\a b\사진");
        assert_eq!(path("file:///C:/사진/100%25"), r"C:\사진\100%");
        assert_eq!(path("file://server/share/a"), r"\\server\share\a");
        assert!(path_of("https://example.com").is_none());
        assert!(path_of("").is_none());
    }

    #[test]
    fn a_place_is_the_visible_frame() {
        let _pixels = TruePixels::new();
        let window = TestWindow::new("Tsuta place");
        let place = place_of(window.id.handle()).unwrap();
        assert_eq!(place.stand, Stand::Usual);
        assert_eq!(Some(place.frame), seen_frame(window.id.handle()));
        assert!(!open_windows().contains(&window.id.handle()));
    }
}
