//! Icons of programs and kinds of files, asked from Windows on another thread.

use crate::state::State;
use std::collections::HashMap;
use std::ffi::OsString;
use std::mem::size_of;
use std::path::Path;
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_index::{Hit, Kind};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
use windows::core::{HSTRING, Result};

/// So many icons are kept while the screen is there.
const MOST: usize = 400;

/// Icons by what they belong to. Files share one for each ending.
#[derive(Default)]
pub struct Icons(HashMap<String, Option<Arc<Picture>>>);

/// Icons that were read, with None where Windows has none.
pub struct Read(Vec<(String, Option<Picture>)>);

impl Icons {
    /// Office shows the icon of its program for a document, and the bar may know that one already.
    pub fn of(&self, hit: &Hit, state: &State) -> Option<Arc<Picture>> {
        if let Some(Some(icon)) = self.0.get(&key(hit)) {
            return Some(icon.clone());
        }
        let programs: &[&str] = match hit.kind {
            Kind::Word => &["winword", "word"],
            Kind::Excel => &["excel"],
            Kind::Slides => &["powerpnt", "ppt"],
            Kind::Code => &["code"],
            _ => return None,
        };
        let is_it = |key: &str| Path::new(key).file_stem().is_some_and(|name| programs.iter().any(|known| name == *known));
        state.icons.iter().find(|(key, _)| is_it(key)).map(|(_, icon)| icon.clone())
    }

    /// Those that nobody asked for yet. They count as asked from now on.
    pub fn missing<'a>(&mut self, hits: impl Iterator<Item = &'a Hit>) -> Vec<(String, OsString)> {
        if self.0.len() > MOST {
            self.0.clear();
        }
        let mut missing = Vec::new();
        for hit in hits.filter(|hit| hit.kind != Kind::Folder) {
            let key = key(hit);
            if !self.0.contains_key(&key) {
                // Indexed apps already include shell:AppsFolder\ in their parsing name.
                let menu = Path::new("shell:AppsFolder");
                let place =
                    if hit.path.is_absolute() || hit.path.starts_with(menu) { hit.path.clone() } else { menu.join(&hit.path) };
                self.0.insert(key.clone(), None);
                missing.push((key, place.into_os_string()));
            }
        }
        missing
    }

    pub fn take(&mut self, read: Read) {
        self.0.extend(read.0.into_iter().map(|(key, icon)| (key, icon.map(Arc::new))));
    }
}

fn key(hit: &Hit) -> String {
    match hit.kind {
        // These have an icon of their own.
        Kind::App | Kind::Program | Kind::Shortcut => hit.path.to_string_lossy().into_owned(),
        _ => hit.path.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default(),
    }
}

/// Asks the Explorer library, which can take its time.
pub fn read(wanted: Vec<(String, OsString)>, side: u32) -> Read {
    let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let read = Read(wanted.into_iter().map(|(key, place)| (key, icon(&HSTRING::from(&*place), side).ok())).collect());
    if entered {
        unsafe { CoUninitialize() };
    }
    read
}

fn icon(place: &HSTRING, side: u32) -> Result<Picture> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(place, None)?;
        let bitmap = item.GetImage(SIZE { cx: side as i32, cy: side as i32 }, SIIGBF_ICONONLY)?;
        let picture = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        picture.ok_or_else(windows::core::Error::from_thread)
    }
}

fn pixels(bitmap: HBITMAP) -> Option<Picture> {
    let mut about = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    if unsafe { GetObjectW(bitmap.into(), size, Some((&raw mut about).cast())) } == 0 {
        return None;
    }
    let (width, height) = (about.bmWidth.unsigned_abs(), about.bmHeight.unsigned_abs());
    let mut order = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // From the top.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    let lines = unsafe {
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, height, Some(pixels.as_mut_ptr().cast()), &mut order, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        lines
    };
    // Old icons say nothing about what is see-through.
    if pixels.iter().skip(3).step_by(4).all(|alpha| *alpha == 0) {
        pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
    }
    (lines as u32 == height && height > 0).then_some(Picture { width, height, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_icons_use_the_parsing_name_exactly_once() {
        let mut icons = Icons::default();
        let hit =
            |path: &str| Hit { name: "Notepad".into(), path: path.into(), kind: Kind::App, size: 0, modified: 0, points: 1 };
        let items = [
            hit(r"shell:AppsFolder\Microsoft.Windows.Notepad"),
            hit(r"shell:AppsFolder\Maker.App_1!App"),
            hit(r"C:\Menu\Notepad.lnk"),
            hit("Maker.App_2!App"),
        ];
        let wanted = icons.missing(items.iter());
        assert_eq!(wanted.len(), 4);
        for ((_, place), hit) in wanted.iter().zip(&items[..3]) {
            assert_eq!(place, hit.path.as_os_str());
        }
        assert_eq!(wanted[3].1, r"shell:AppsFolder\Maker.App_2!App");
    }

    #[test]
    fn a_program_shows_its_own_icon_with_free_corners() {
        let place = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        let read = read(vec![("explorer".to_owned(), place.into()), ("nothing".to_owned(), "C:/nothing/there.exe".into())], 64);
        let icon = read.0[0].1.as_ref().unwrap();
        assert_eq!((icon.width, icon.height, icon.pixels.len()), (64, 64, 64 * 64 * 4));
        assert_eq!(icon.pixels[3], 0);
        assert!(icon.pixels.iter().skip(3).step_by(4).any(|alpha| *alpha == 255));
        assert!(read.0[1].1.is_none());
    }
}
