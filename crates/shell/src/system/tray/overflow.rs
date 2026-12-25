//! Place only the overflow opened by a click on our own bar. Explorer owns its size and lifetime.

use super::{bounds, trace};
use crate::monitors::monitor_of;
use crate::windows::{process_of, seen_frame};
use crate::{Rect, monitors, pixels};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub(super) struct Opening {
    process: u32,
    arrow: Rect,
    at_bottom: bool,
}

impl Opening {
    pub fn before_press(taskbar: HWND, arrow: Rect, at_bottom: bool) -> Option<Self> {
        let process = process_of(taskbar);
        let opening = Self {
            process,
            arrow,
            at_bottom,
        };
        // Pressing the arrow again closes the existing window.
        (process != 0 && opening.window().is_none()).then_some(opening)
    }

    pub fn window(&self) -> Option<HWND> {
        Self::find(self.process, true)
    }

    /// Even when folded, Explorer can keep the buttons in the XAML island.
    pub fn find(process: u32, visible: bool) -> Option<HWND> {
        for class in [
            w!("TopLevelWindowForOverflowXamlIsland"),
            w!("NotifyIconOverflowWindow"),
        ] {
            let mut last = None;
            while let Ok(window) = unsafe { FindWindowExW(None, last, class, None) } {
                if window.is_invalid() {
                    break;
                }
                if process_of(window) == process
                    && (!visible || unsafe { IsWindowVisible(window) }.as_bool())
                {
                    return Some(window);
                }
                last = Some(window);
            }
        }
        None
    }

    pub fn place(self, window: HWND) {
        let _pixels = crate::monitors::TruePixels::new();
        let Some(area) = bounds(window.0 as isize) else {
            return;
        };
        let center = Rect::new(
            self.arrow.left + self.arrow.width() / 2,
            self.arrow.top + self.arrow.height() / 2,
            1,
            1,
        );
        let screens = monitors();
        let Some(target) = screens.iter().find(|m| m.area.contains(&center)) else {
            return;
        };
        let from = monitor_of(window);
        let Some(source) = screens.iter().find(|m| m.handle == from) else {
            return;
        };
        let frame = seen_frame(window)
            .filter(|f| !f.is_empty() && area.contains(f))
            .unwrap_or(area);
        let Some((x, y)) = position(
            self.arrow,
            self.at_bottom,
            target.work,
            target.dpi,
            area,
            frame,
            source.dpi,
        ) else {
            return;
        };
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
        if process_of(window) == self.process && unsafe { IsWindowVisible(window) }.as_bool() {
            let moved = unsafe { SetWindowPos(window, None, x, y, 0, 0, flags) };
            trace(format_args!(
                "overflow position {x},{y} result={:?}",
                moved.map_err(|e| e.code())
            ));
        }
    }
}

/// All coordinates are physical pixels. Explorer rescales the window when it enters the other monitor.
fn position(
    arrow: Rect,
    bottom: bool,
    work: Rect,
    dpi: u32,
    area: Rect,
    frame: Rect,
    from: u32,
) -> Option<(i32, i32)> {
    if from == 0 || dpi == 0 || area.is_empty() {
        return None;
    }
    let resized = |length| {
        ((i64::from(length) * i64::from(dpi) + i64::from(from) / 2) / i64::from(from)) as i32
    };
    let (width, height) = (resized(frame.width()), resized(frame.height()));
    let mut free = work;
    if bottom {
        free.bottom = free.bottom.min(arrow.top);
    } else {
        free.top = free.top.max(arrow.bottom);
    }
    if width > free.width() || height > free.height() {
        return None;
    }
    let gap = pixels(6, dpi).min(free.height() - height);
    let x = (arrow.left + (arrow.width() - width) / 2).clamp(free.left, free.right - width);
    let y = if bottom {
        free.bottom - gap - height
    } else {
        free.top + gap
    };
    // SetWindowPos takes the outer corner including any invisible resize border.
    Some((
        x - resized(frame.left - area.left),
        y - resized(frame.top - area.top),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overflow_follows_the_arrow_in_physical_pixels() {
        let area = Rect::new(1640, 980, 154, 74);
        let work = Rect::new(0, 40, 1920, 1040);
        assert_eq!(
            position(Rect::new(1679, 0, 26, 40), false, work, 96, area, area, 96),
            Some((1615, 46))
        );
        assert_eq!(
            position(
                Rect::new(1679, 0, 26, 40),
                false,
                work,
                96,
                area,
                area.inset(8),
                96
            ),
            Some((1615, 38))
        );
        let other = Rect::new(-2560, -200, 2560, 1440);
        // At 150% its new size is 231 by 111. Keep the right edge inside the second monitor.
        assert_eq!(
            position(
                Rect::new(-60, 1180, 39, 60),
                true,
                other,
                144,
                area,
                area,
                96
            ),
            Some((-231, 1060))
        );
        assert_eq!(
            position(
                Rect::new(-2560, -200, 39, 60),
                false,
                other,
                144,
                area,
                area,
                96
            ),
            Some((-2560, -131))
        );
        assert_eq!(position(area, false, work, 96, area, area, 0), None);
        assert_eq!(position(area, false, work, 96, area, area, 96), None);
    }
}
