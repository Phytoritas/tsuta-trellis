//! Places on the screen in whole pixels, and the names of windows.

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HWND, RECT};

/// A window as a plain number, so that it can travel between threads. The window may be gone meanwhile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub isize);

impl WindowId {
    pub fn handle(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

impl From<HWND> for WindowId {
    fn from(window: HWND) -> WindowId {
        WindowId(window.0 as isize)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, width: i32, height: i32) -> Rect {
        Rect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub const fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    pub fn shared(&self, other: &Rect) -> Rect {
        Rect {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    pub fn contains(&self, other: &Rect) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    pub fn moved(&self, x: i32, y: i32) -> Rect {
        Rect::new(self.left + x, self.top + y, self.width(), self.height())
    }

    /// Smaller by the same margin on every side.
    pub fn inset(&self, by: i32) -> Rect {
        Rect {
            left: self.left + by,
            top: self.top + by,
            right: self.right - by,
            bottom: self.bottom - by,
        }
    }

    /// Moved as little as possible so that it lies in the area, from the left upper corner when it is too large.
    pub fn kept_in(&self, area: &Rect) -> Rect {
        let left = self.left.min(area.right - self.width()).max(area.left);
        let top = self.top.min(area.bottom - self.height()).max(area.top);
        Rect::new(left, top, self.width(), self.height())
    }

    /// The same share of another area, for a monitor that is no longer there.
    pub fn carried(&self, from: &Rect, to: &Rect) -> Rect {
        if from.is_empty() {
            return self.kept_in(to);
        }
        let along = |value: i32, start: i32, size: i32, target: i32, room: i32| {
            target + ((i64::from(value - start) * i64::from(room)) / i64::from(size)) as i32
        };
        let across = |x| along(x, from.left, from.width(), to.left, to.width());
        let down = |y| along(y, from.top, from.height(), to.top, to.height());
        Rect {
            left: across(self.left),
            top: down(self.top),
            right: across(self.right),
            bottom: down(self.bottom),
        }
        .kept_in(to)
    }
}

impl From<RECT> for Rect {
    fn from(area: RECT) -> Rect {
        Rect {
            left: area.left,
            top: area.top,
            right: area.right,
            bottom: area.bottom,
        }
    }
}

impl From<Rect> for RECT {
    fn from(area: Rect) -> RECT {
        RECT {
            left: area.left,
            top: area.top,
            right: area.right,
            bottom: area.bottom,
        }
    }
}

/// Turns a length of the design into pixels of a monitor.
pub fn pixels(length: i32, dpi: u32) -> i32 {
    ((i64::from(length) * i64::from(dpi) + 48) / 96) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_follow_the_monitor() {
        assert_eq!(pixels(46, 96), 46);
        assert_eq!(pixels(46, 144), 69);
        assert_eq!(pixels(7, 120), 9);
    }

    #[test]
    fn a_window_comes_back_into_the_area() {
        let area = Rect::new(0, 40, 1000, 600);
        assert_eq!(
            Rect::new(900, 0, 300, 200).kept_in(&area),
            Rect::new(700, 40, 300, 200)
        );
        assert_eq!(Rect::new(-50, 100, 2000, 100).kept_in(&area).left, 0);
    }

    #[test]
    fn a_window_keeps_its_share_on_another_monitor() {
        let (from, to) = (Rect::new(2560, 0, 2000, 1000), Rect::new(0, 0, 1000, 500));
        let carried = Rect::new(3560, 500, 1000, 500).carried(&from, &to);
        assert_eq!(carried, Rect::new(500, 250, 500, 250));
    }
}
