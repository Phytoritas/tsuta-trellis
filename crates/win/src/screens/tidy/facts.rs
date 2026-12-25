//! What Windows knows about the screen and the windows on it. Everything here is asked on a worker.

use crate::assets;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;
use trellis_files::api::Picture;
use tsuta_shell::{Monitor, Rect as Pixels, WindowId, monitors};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Com::*;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Known {
    pub window: WindowId,
    /// Its visible frame in pixels of the screen.
    pub place: Pixels,
    /// Its size cannot be changed.
    pub fixed: bool,
}

/// The wallpaper in the size of the small pictures, and what it was made from.
#[derive(Clone)]
pub struct Wall {
    pub picture: Arc<Picture>,
    pub made_from: (PathBuf, Option<SystemTime>, (u32, u32)),
}

#[derive(Default)]
pub struct Facts {
    pub monitors: Vec<Monitor>,
    pub windows: Vec<Known>,
    /// None when it is still the known one, or when there is only a colour.
    pub wall: Option<Wall>,
}

/// The wallpaper is that of the monitor with this handle, and read only when it is another one than the known.
pub fn read(windows: &[WindowId], monitor: isize, size: (u32, u32), known: Option<&Wall>) -> Facts {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let monitors = monitors();
    let name = monitors.iter().find(|one| one.handle == monitor).map(|one| one.name.clone());
    Facts {
        windows: windows.iter().filter_map(|window| about(*window)).collect(),
        wall: name.and_then(|name| wall(&name, size, known)),
        monitors,
    }
}

fn about(window: WindowId) -> Option<Known> {
    let handle = window.handle();
    let mut seen = RECT::default();
    unsafe {
        let size = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(handle, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size).ok()?;
        let style = GetWindowLongPtrW(handle, GWL_STYLE) as u32;
        Some(Known { window, place: seen.into(), fixed: style & WS_THICKFRAME.0 == 0 })
    }
}

fn wall(monitor: &str, size: (u32, u32), known: Option<&Wall>) -> Option<Wall> {
    let path = wallpaper_of(monitor).ok()?;
    let changed = std::fs::metadata(&path).and_then(|about| about.modified()).ok();
    let made_from = (path, changed, size);
    if known.is_some_and(|known| known.made_from == made_from) {
        return None;
    }
    let bytes = std::fs::read(&made_from.0).ok()?;
    let picture = assets::decoded(&bytes, Some(size)).ok()?;
    Some(Wall { picture, made_from })
}

fn wallpaper_of(monitor: &str) -> Result<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let path = desktop.GetWallpaper(&HSTRING::from(monitor))?;
        let words = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(words?))
    }
}
