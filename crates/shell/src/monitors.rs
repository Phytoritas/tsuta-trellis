//! The monitors as they are now, in their own pixels.

use crate::Rect;
use crate::pump::lock;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::{
    EDD_GET_DEVICE_INTERFACE_NAME, MONITORINFOF_PRIMARY,
};
use windows::core::{BOOL, PCWSTR};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    /// The number Windows uses until the monitors change.
    #[serde(skip)]
    pub handle: isize,
    /// Stays the same for the same screen on the same plug, also after a restart.
    pub name: String,
    pub area: Rect,
    /// Without the taskbar and other reserved edges.
    pub work: Rect,
    pub dpi: u32,
    pub primary: bool,
}

/// Lets a thread see true pixels on every monitor while this lives.
pub(crate) struct TruePixels(DPI_AWARENESS_CONTEXT);

impl TruePixels {
    pub fn new() -> TruePixels {
        TruePixels(unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        })
    }
}

impl Drop for TruePixels {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// Strips at the upper or lower edge that a bar of our own takes without telling Windows.
static OWN_STRIPS: Mutex<Vec<Rect>> = Mutex::new(Vec::new());

/// From now on [monitors] leaves these strips out of the free area, so that no window is laid under a bar that Windows
/// reserves nothing for.
pub fn leave_out(strips: Vec<Rect>) {
    *lock(&OWN_STRIPS) = strips;
}

fn without(work: Rect, strips: &[Rect]) -> Rect {
    strips.iter().fold(work, |mut work, strip| {
        if work.contains(strip) && strip.top == work.top {
            work.top = strip.bottom;
        } else if work.contains(strip) && strip.bottom == work.bottom {
            work.bottom = strip.top;
        }
        work
    })
}

/// All monitors, the primary one first and the others from left to right.
pub fn monitors() -> Vec<Monitor> {
    let _pixels = TruePixels::new();
    let mut handles: Vec<HMONITOR> = Vec::new();
    unsafe {
        let place = LPARAM(&raw mut handles as isize);
        let _ = EnumDisplayMonitors(None, None, Some(collect), place);
    }
    let mut found: Vec<Monitor> = handles.into_iter().filter_map(read).collect();
    let strips = lock(&OWN_STRIPS).clone();
    for monitor in &mut found {
        monitor.work = without(monitor.work, &strips);
    }
    found.sort_by_key(|monitor| (!monitor.primary, monitor.area.left, monitor.area.top));
    found
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, place: LPARAM) -> BOOL {
    unsafe { (*(place.0 as *mut Vec<HMONITOR>)).push(monitor) };
    true.into()
}

fn read(handle: HMONITOR) -> Option<Monitor> {
    let mut about = MONITORINFOEXW::default();
    about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let (mut across, mut down) = (96, 96);
    unsafe {
        GetMonitorInfoW(handle, (&raw mut about).cast()).ok().ok()?;
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut across, &mut down);
    }
    Some(Monitor {
        handle: handle.0 as isize,
        name: lasting_name(&about.szDevice),
        area: about.monitorInfo.rcMonitor.into(),
        work: about.monitorInfo.rcWork.into(),
        dpi: across,
        primary: about.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

/// DISPLAY1 may be another screen tomorrow, the path of the device is not.
fn lasting_name(device: &[u16; 32]) -> String {
    let mut about = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    let name = PCWSTR(device.as_ptr());
    let known = unsafe { EnumDisplayDevicesW(name, 0, &mut about, EDD_GET_DEVICE_INTERFACE_NAME) };
    let path = crate::text::until_end(&about.DeviceID);
    match known.as_bool() && !path.is_empty() {
        true => path,
        false => crate::text::until_end(device),
    }
}

/// The number of the monitor that holds the largest part of the window.
pub(crate) fn monitor_of(window: HWND) -> isize {
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }.0 as isize
}

/// The monitor with this name, or else the one a saved place comes closest to.
pub fn same_monitor<'a>(all: &'a [Monitor], saved: &Monitor) -> Option<&'a Monitor> {
    all.iter()
        .find(|monitor| monitor.name == saved.name)
        .or_else(|| all.iter().find(|monitor| monitor.area == saved.area))
        .or_else(|| all.iter().find(|monitor| monitor.primary))
        .or_else(|| all.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, left: i32, primary: bool) -> Monitor {
        let area = Rect::new(left, 0, 1920, 1080);
        Monitor {
            handle: 0,
            name: name.into(),
            area,
            work: area,
            dpi: 96,
            primary,
        }
    }

    #[test]
    fn a_missing_monitor_is_replaced_by_the_nearest_answer() {
        let all = [monitor("a", 0, true), monitor("b", 1920, false)];
        assert_eq!(
            same_monitor(&all, &monitor("b", 0, true)).unwrap().name,
            "b"
        );
        assert_eq!(
            same_monitor(&all, &monitor("c", 1920, false)).unwrap().name,
            "b"
        );
        assert_eq!(
            same_monitor(&all, &monitor("c", 9000, false)).unwrap().name,
            "a"
        );
    }

    #[test]
    fn a_strip_of_our_own_is_not_free() {
        let work = Rect::new(1920, 0, 1920, 1040);
        let (above, below) = (
            Rect::new(1920, 0, 1920, 40),
            Rect::new(1920, 1000, 1920, 40),
        );
        assert_eq!(without(work, &[above]), Rect::new(1920, 40, 1920, 1000));
        assert_eq!(without(work, &[below]), Rect::new(1920, 0, 1920, 1000));
        assert_eq!(without(work, &[Rect::new(0, 0, 1920, 40)]), work);
    }

    #[test]
    fn windows_tells_at_least_one_monitor() {
        let all = monitors();
        assert!(all[0].primary);
        assert!(
            all.iter()
                .all(|monitor| monitor.area.contains(&monitor.work) && monitor.dpi >= 96)
        );
    }
}
