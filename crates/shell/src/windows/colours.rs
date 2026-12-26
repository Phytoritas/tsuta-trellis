//! Colours of the non-client area of ordinary windows. The records contain no titles or paths.

use super::{Process, process_of, top_windows};
use crate::monitors::TruePixels;
use crate::{Rect, WindowId, store, tidy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;

const FILE: &str = "window-frames.json";

/// The three colours are COLORREFs, red in the low byte.
#[derive(Clone, Copy)]
pub struct Frame {
    pub caption: u32,
    pub text: u32,
    pub border: u32,
}

#[derive(Clone, Copy)]
pub struct Scheme {
    pub dark: bool,
    pub front: Frame,
    pub back: Frame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Owner {
    process: u32,
    born: u64,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Before {
    owner: Owner,
    dark: bool,
    border_only: bool,
}

#[derive(Serialize, Deserialize)]
struct Record {
    dark: bool,
    windows: BTreeMap<isize, Before>,
}

trait Desktop {
    fn owner(&self, id: WindowId) -> Option<Owner>;
    fn before(&self, id: WindowId) -> Option<Before>;
    fn dark(&self, id: WindowId) -> Option<bool>;
    fn set(&mut self, id: WindowId, attribute: DWMWINDOWATTRIBUTE, value: u32) -> bool;
}

/// One journal per bar. A change of focus never writes to disk.
pub struct Frames {
    file: PathBuf,
    scheme: Scheme,
    record: Record,
    front: WindowId,
}

impl Frames {
    pub fn pending(home: &Path) -> bool {
        home.join(FILE).exists()
    }

    /// Take the previous colours back before a new scheme, including after a crash.
    pub fn restore(home: &Path) -> io::Result<()> {
        Self::give_back(&mut Windows, &home.join(FILE))
    }

    fn give_back(desk: &mut impl Desktop, file: &Path) -> io::Result<()> {
        if !file.try_exists()? {
            return Ok(());
        }
        let mut record: Record = serde_json::from_slice(&fs::read(file)?)?;
        record.windows.retain(|handle, before| {
            let id = WindowId(*handle);
            if desk.owner(id) != Some(before.owner) {
                return false;
            }
            let mut restored = desk.set(id, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
            if !before.border_only {
                // These three attributes have setters only. Their reset value restores Windows' choice.
                restored &= desk.set(id, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
                restored &= desk.set(id, DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT);
                if before.dark != record.dark && desk.dark(id) == Some(record.dark) {
                    restored &= desk.set(id, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(before.dark));
                }
            }
            !restored && desk.owner(id) == Some(before.owner)
        });
        if !record.windows.is_empty() {
            store::save(file, &record)?;
            return Err(io::Error::other("could not restore window colours"));
        }
        fs::remove_file(file)
    }

    pub fn apply(home: &Path, scheme: Scheme) -> io::Result<Self> {
        Self::restore(home)?;
        let _pixels = TruePixels::new();
        let front = WindowId::from(unsafe { GetForegroundWindow() });
        let mut frames = Self::new(home, scheme, front);
        let ids = top_windows().into_iter().map(WindowId::from);
        frames.update(&mut Windows, ids)?;
        Ok(frames)
    }

    fn new(home: &Path, scheme: Scheme, front: WindowId) -> Self {
        Self {
            file: home.join(FILE),
            scheme,
            record: Record {
                dark: scheme.dark,
                windows: BTreeMap::new(),
            },
            front,
        }
    }

    pub fn count(&self) -> usize {
        self.record.windows.len()
    }

    /// A shown dialog need not have an entry in the taskbar. Ask Windows which window really has focus.
    pub fn changed(&mut self, id: WindowId) -> io::Result<()> {
        let _pixels = TruePixels::new();
        let front = WindowId::from(unsafe { GetForegroundWindow() });
        let was = std::mem::replace(&mut self.front, front);
        let moved = (front != was)
            .then_some([was, front])
            .into_iter()
            .flatten()
            .filter(|known| *known != id);
        self.update(&mut Windows, std::iter::once(id).chain(moved))
    }

    fn update(
        &mut self,
        desk: &mut impl Desktop,
        ids: impl Iterator<Item = WindowId>,
    ) -> io::Result<()> {
        let mut paint = Vec::new();
        let mut new = Vec::new();
        for id in ids {
            let Some(before) = desk.before(id) else {
                continue;
            };
            let first = self
                .record
                .windows
                .get(&id.0)
                .is_none_or(|old| old.owner != before.owner);
            if first {
                new.push((id.0, before));
            }
            paint.push((id, before, first));
        }
        if !new.is_empty() {
            let mut windows = self.record.windows.clone();
            windows.retain(|id, old| desk.owner(WindowId(*id)) == Some(old.owner));
            windows.extend(new);
            let record = Record {
                dark: self.scheme.dark,
                windows,
            };
            store::save(&self.file, &record)?;
            self.record = record;
        }
        let mut refused = false;
        for (id, before, first) in paint {
            let Some(original) = self.record.windows.get(&id.0) else {
                continue;
            };
            if desk.owner(id) != Some(before.owner) {
                continue;
            }
            let frame = if self.front == id {
                self.scheme.front
            } else {
                self.scheme.back
            };
            // If even the border is refused, leave the rest to the program.
            if !desk.set(id, DWMWA_BORDER_COLOR, frame.border) {
                if first {
                    self.record.windows.remove(&id.0);
                    refused = true;
                }
                continue;
            }
            if !before.border_only && !original.border_only {
                if first && before.dark != self.scheme.dark {
                    desk.set(
                        id,
                        DWMWA_USE_IMMERSIVE_DARK_MODE,
                        u32::from(self.scheme.dark),
                    );
                }
                if desk.set(id, DWMWA_CAPTION_COLOR, frame.caption)
                    && !desk.set(id, DWMWA_TEXT_COLOR, frame.text)
                {
                    // Never keep a light caption with light text or the reverse.
                    desk.set(id, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
                }
            }
        }
        if refused {
            store::save(&self.file, &self.record)?;
        }
        Ok(())
    }
}

struct Windows;

fn get(window: HWND, attribute: DWMWINDOWATTRIBUTE) -> Option<u32> {
    let mut value = 0u32;
    unsafe { DwmGetWindowAttribute(window, attribute, (&raw mut value).cast(), 4) }.ok()?;
    Some(value)
}

impl Desktop for Windows {
    fn owner(&self, id: WindowId) -> Option<Owner> {
        let process = process_of(id.handle());
        if process == std::process::id() {
            return None;
        }
        let open = Process::open(process)?;
        let born = open.started()?;
        Some(Owner { process, born })
    }

    fn before(&self, id: WindowId) -> Option<Before> {
        let window = id.handle();
        if !ordinary(window) {
            return None;
        }
        let border_only = border_only(window)?;
        let owner = self.owner(id)?;
        let open = Process::open(owner.process)?;
        let (own, theirs) = unsafe {
            (
                tidy::strength(GetCurrentProcess()).ok()?,
                tidy::strength(open.0).ok()?,
            )
        };
        if theirs > own {
            return None;
        }
        let dark = self.dark(id)?;
        Some(Before {
            owner,
            dark,
            border_only,
        })
    }

    fn dark(&self, id: WindowId) -> Option<bool> {
        get(id.handle(), DWMWA_USE_IMMERSIVE_DARK_MODE).map(|value| value != 0)
    }

    fn set(&mut self, id: WindowId, attribute: DWMWINDOWATTRIBUTE, value: u32) -> bool {
        unsafe { DwmSetWindowAttribute(id.handle(), attribute, (&raw const value).cast(), 4) }
            .is_ok()
    }
}

fn ordinary(window: HWND) -> bool {
    unsafe {
        let style = WINDOW_STYLE(GetWindowLongPtrW(window, GWL_STYLE) as u32);
        let extended = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        style.contains(WS_CAPTION | WS_VISIBLE)
            && (style & (WS_CHILD | WS_MINIMIZE)).0 == 0
            && (extended
                & (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT))
                .0
                == 0
            && window != GetShellWindow()
            && GetAncestor(window, GA_ROOT) == window
            && process_of(window) != std::process::id()
            && get(window, DWMWA_CLOAKED) == Some(0)
            && get(window, DWMWA_NCRENDERING_ENABLED) == Some(1)
    }
}

/// A client that extends into the caption paints its own title bar. Leave the whole frame to it,
/// except for the system border of Explorer and the Windows app host.
fn border_only(window: HWND) -> Option<bool> {
    let mut name = [0u16; 128];
    let n = unsafe { GetClassNameW(window, &mut name) };
    let class = String::from_utf16_lossy(&name[..n as usize]);
    if class.starts_with("Tsuta")
        || matches!(
            class.as_str(),
            "" | "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
        )
    {
        return None;
    }
    let mut client = RECT::default();
    let mut top = POINT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let height = unsafe {
        GetClientRect(window, &mut client).ok()?;
        ClientToScreen(window, &mut top).ok().ok()?;
        GetMonitorInfoW(
            MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .ok()
        .ok()?;
        GetSystemMetricsForDpi(SM_CYCAPTION, GetDpiForWindow(window))
    };
    let client = Rect::from(client).moved(top.x, top.y);
    if client.contains(&monitor.rcMonitor.into()) || height <= 0 {
        return None;
    }
    if client.top - super::seen_frame(window)?.top >= height / 2 {
        return Some(false);
    }
    matches!(
        class.as_str(),
        "CabinetWClass"
            | "ExploreWClass"
            | "ApplicationFrameWindow"
            | "WinUIDesktopWin32WindowClass"
    )
    .then_some(true)
}

#[cfg(test)]
mod tests;
