//! Which windows count as programs. The taskbar of Windows follows the same rules.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_CLOAKED_SHELL, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Why a window that calls itself visible may still not be on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cloak {
    #[default]
    None,
    /// By the program itself, or a Store program that sleeps.
    Asleep,
    /// By Windows, because it stands on another virtual desktop.
    Elsewhere,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    pub visible: bool,
    pub owned: bool,
    /// The program asked for a place in the taskbar.
    pub wants_place: bool,
    pub tool: bool,
    pub never_active: bool,
    /// The program took its button away.
    pub withdrawn: bool,
    pub cloak: Cloak,
}

impl Facts {
    pub fn counts(&self) -> bool {
        self.visible
            && !self.withdrawn
            && self.cloak != Cloak::Asleep
            && (self.wants_place || !(self.owned || self.tool || self.never_active))
    }

    /// Asks only Windows itself, never the program. The last function tells whether the window stands on
    /// the current desktop.
    pub fn read(window: HWND, is_here: impl FnOnce(HWND) -> bool) -> Facts {
        unsafe {
            let extended = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
            let facts = Facts {
                visible: IsWindowVisible(window).as_bool(),
                owned: GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()),
                wants_place: extended.contains(WS_EX_APPWINDOW),
                tool: extended.contains(WS_EX_TOOLWINDOW),
                never_active: extended.contains(WS_EX_NOACTIVATE),
                withdrawn: !GetPropW(window, w!("ITaskList_Deleted")).is_invalid(),
                cloak: Cloak::None,
            };
            if !facts.counts() {
                return facts;
            }
            let cloak = match cloaked(window) {
                0 => Cloak::None,
                by if by & DWM_CLOAKED_SHELL != 0 && !is_here(window) => Cloak::Elsewhere,
                _ => Cloak::Asleep,
            };
            Facts { cloak, ..facts }
        }
    }
}

fn cloaked(window: HWND) -> u32 {
    let mut by = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut by).cast(), 4) };
    by
}

/// Where the window can be seen, without the invisible edges for the mouse.
pub(crate) fn seen_frame(window: HWND) -> Option<crate::Rect> {
    let mut frame = windows::Win32::Foundation::RECT::default();
    let size = size_of_val(&frame) as u32;
    let place = (&raw mut frame).cast();
    unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, place, size) }.ok()?;
    Some(frame.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_are_those_of_the_taskbar() {
        let plain = Facts {
            visible: true,
            ..Default::default()
        };
        assert!(plain.counts());
        assert!(!Facts::default().counts());
        assert!(
            !Facts {
                owned: true,
                ..plain
            }
            .counts()
        );
        assert!(
            !Facts {
                tool: true,
                ..plain
            }
            .counts()
        );
        assert!(
            !Facts {
                never_active: true,
                ..plain
            }
            .counts()
        );
        assert!(
            Facts {
                owned: true,
                wants_place: true,
                ..plain
            }
            .counts()
        );
        assert!(
            Facts {
                tool: true,
                wants_place: true,
                ..plain
            }
            .counts()
        );
        assert!(
            !Facts {
                withdrawn: true,
                wants_place: true,
                ..plain
            }
            .counts()
        );
        assert!(
            !Facts {
                cloak: Cloak::Asleep,
                ..plain
            }
            .counts()
        );
        assert!(
            Facts {
                cloak: Cloak::Elsewhere,
                ..plain
            }
            .counts()
        );
    }
}
