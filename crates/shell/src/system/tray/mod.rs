//! The icons that programs without a window keep beside the clock of Windows. They are read from the taskbar through
//! UI Automation, their pictures are cut out of what it draws, and a press goes the same way back. Nothing of the
//! taskbar is changed for that.
//!
//! Adding an icon or the arrow for hidden icons changes the size of the notification area.
//! Check its window before asking Explorer for the buttons. Their names and pictures can
//! change many times per second, so refresh those on attention and program changes.

mod pictures;
mod trace;

use trace::trace;

use crate::counts::{Woke, woke};
use crate::pump::{Ear, Listener, Pump, lock};
use crate::{Event, Picture, Rect, Sink, Trouble};
use pictures::{Print, cut_out};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, Result, w};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayState {
    /// The icons that are shown beside the clock, from the left.
    pub icons: Vec<TrayIcon>,
    /// Windows hides others behind an arrow.
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayIcon {
    /// Stays the same as long as the icon is there.
    pub id: String,
    /// What the program says about itself.
    pub name: String,
    /// None when the taskbar draws nothing that could be cut out.
    pub picture: Option<Picture>,
    /// It is a sign in one grey tone, made for the ground of the taskbar. On another one it needs another colour.
    pub plain: bool,
}

/// What the user wants from them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayWish {
    /// What a click on the icon with this id does.
    Press(String),
    /// Its menu.
    Menu(String),
    /// The panel with the icons Windows hides.
    Hidden,
    /// Reads them again, because somebody looks or a program came or went.
    Look,
    /// Read again if the notification area changed, or if Explorer was unavailable.
    Check,
}

/// The cheap check runs at the caller's usual interval. There is no posted job
/// and no UI Automation call when the tray stays as it was.
#[derive(Default)]
enum Next {
    #[default]
    Waiting,
    Retry(Instant),
    Moved(isize, Rect),
}

fn bounds(window: isize) -> Option<Rect> {
    // The tray pump and the caller can have different DPI awareness.
    let _pixels = crate::monitors::TruePixels::new();
    let mut area = RECT::default();
    unsafe { GetWindowRect(HWND(window as *mut _), &mut area) }.ok()?;
    let area = Rect::from(area);
    (!area.is_empty()).then_some(area)
}

impl Next {
    fn changed(&mut self, now: Instant, area: impl FnOnce(isize) -> Option<Rect>) -> bool {
        let changed = match *self {
            Next::Waiting => false,
            Next::Retry(due) => now >= due,
            Next::Moved(window, before) => area(window) != Some(before),
        };
        if changed {
            *self = Next::Waiting;
        }
        changed
    }
}

type Check = Arc<Mutex<Next>>;

pub struct Tray(Pump<Keeper>, Check);

impl Tray {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<Tray> {
        let check = Check::default();
        let shared = check.clone();
        let make = move |window| {
            trace(format_args!("starting"));
            Keeper::new(window, sink, shared)
                .inspect_err(|e| trace(format_args!("start failed {:?}", e.code())))
        };
        Pump::start("tray", Ear::Broadcasts, make, trouble).map(|pump| Tray(pump, check))
    }

    pub fn wish(&self, wish: TrayWish) {
        if wish == TrayWish::Check && !lock(&self.1).changed(Instant::now(), bounds) {
            return;
        }
        self.0.run(move |keeper| keeper.carry_out(&wish));
    }
}

/// Icons of programs, and those of Windows itself with the arrow among them.
const ICON: &str = "NotifyItemIcon";
const OWN: &str = "SystemTrayIcon";
const CHEVRON: &str = "SystemTray.ChevronIconView";
const NOTIFY: &str = "SystemTray.NotifyIconView";
const VIEW: &str = "SystemTray.IconView";

/// A program needs a moment to answer a press with another picture.
const ANSWER: Duration = Duration::from_millis(400);
/// The time between two checks grows while no picture changes.
const BETWEEN: (Duration, Duration) = (Duration::from_secs(55), Duration::from_secs(235));
/// Somebody looks at them, so they are read again when that is so long ago.
const OLD: Duration = Duration::from_secs(1);

struct Keeper {
    window: HWND,
    sink: Sink,
    explorer_started: u32,
    automation: IUIAutomation,
    request: IUIAutomationCacheRequest,
    either: IUIAutomationCondition,
    taskbar: HWND,
    check: Check,
    /// The part of the taskbar with the icons. Searching all of it takes eight times as long.
    home: Option<IUIAutomationElement>,
    known: Vec<Known>,
    arrow: Option<IUIAutomationElement>,
    told: Option<TrayState>,
    read_at: Option<Instant>,
    between: Duration,
    retries: u8,
    pressed: bool,
}

struct Known {
    icon: TrayIcon,
    /// Of the pixels the picture was cut out of.
    print: Option<u64>,
    button: IUIAutomationElement,
}

impl Keeper {
    fn new(window: HWND, sink: Sink, check: Check) -> Result<Keeper> {
        let (automation, request, either) = unsafe {
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let request = automation.CreateCacheRequest()?;
            request.SetTreeFilter(&automation.RawViewCondition()?)?;
            for property in [
                UIA_NamePropertyId,
                UIA_ClassNamePropertyId,
                UIA_AutomationIdPropertyId,
                UIA_BoundingRectanglePropertyId,
            ] {
                request.AddProperty(property)?;
            }
            let id = |id: &str| {
                automation.CreatePropertyCondition(UIA_AutomationIdPropertyId, &id.into())
            };
            let class = |name: &str| {
                automation.CreatePropertyCondition(UIA_ClassNamePropertyId, &name.into())
            };
            let either = automation.CreateOrConditionFromNativeArray(&[
                Some(id(ICON)?),
                Some(id(OWN)?),
                Some(class(CHEVRON)?),
                Some(class(NOTIFY)?),
                Some(class(VIEW)?),
            ])?;
            (automation, request, either)
        };
        let mut keeper = Keeper {
            window,
            sink,
            explorer_started: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            automation,
            request,
            either,
            taskbar: HWND::default(),
            check,
            home: None,
            known: Vec::new(),
            arrow: None,
            told: None,
            read_at: None,
            between: BETWEEN.0,
            retries: 0,
            pressed: false,
        };
        keeper.begin();
        Ok(keeper)
    }

    fn begin(&mut self) {
        self.taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default();
        self.home = None;
        self.retries = 3;
        self.read_after(ANSWER);
    }

    fn read_after(&self, time: Duration) {
        unsafe { SetTimer(Some(self.window), 1, time.as_millis() as u32, None) };
    }

    fn read(&mut self) {
        woke(Woke::Tray);
        // Sample before the read so a concurrent change is noticed next time.
        let frame = unsafe { FindWindowExW(Some(self.taskbar), None, w!("TrayNotifyWnd"), None) }
            .ok()
            .and_then(|window| {
                let handle = window.0 as isize;
                bounds(handle).map(|area| Next::Moved(handle, area))
            });
        self.read_at = Some(Instant::now());
        let old: Vec<_> = self.known.iter().map(|known| known.print).collect();
        // While the Explorer starts there is nothing to read. It tells when it is done.
        let found = self
            .find()
            .inspect_err(|e| trace(format_args!("find failed {:?}", e.code())))
            .is_ok();
        if !found {
            (self.known, self.arrow) = (Vec::new(), None);
            self.home = None;
        }
        let same = self.known.iter().map(|known| known.print).eq(old);
        self.between = if same {
            (self.between * 2).min(BETWEEN.1)
        } else {
            BETWEEN.0
        };
        *lock(&self.check) = frame
            .filter(|_| found && self.home.is_some())
            .unwrap_or_else(|| Next::Retry(Instant::now() + self.between));
        let state = TrayState {
            icons: self.known.iter().map(|known| known.icon.clone()).collect(),
            hidden: self.arrow.is_some(),
        };
        trace(format_args!(
            "visible={} icons={} pictures={} arrow={} retries={}",
            unsafe { IsWindowVisible(self.taskbar) }.as_bool(),
            state.icons.len(),
            state.icons.iter().filter(|i| i.picture.is_some()).count(),
            state.hidden,
            self.retries
        ));
        if self.pressed || matches!(self.retries, 1 | 3) {
            self.pressed = false;
            trace::inventory(&self.automation, self.taskbar);
        }
        // TaskbarCreated can precede the XAML island and the return of tray clients.
        if state.icons.is_empty() && !state.hidden && self.retries != 0 {
            self.retries -= 1;
            self.home = None;
            self.taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default();
            self.read_after(Duration::from_millis(1200));
        } else {
            self.retries = 0;
        }
        if self.told.as_ref() != Some(&state) {
            self.told = Some(state.clone());
            (self.sink)(Event::Tray(state));
        }
    }

    fn search(&mut self) -> Result<IUIAutomationElementArray> {
        let below = |part: &IUIAutomationElement| unsafe {
            part.FindAllBuildCache(TreeScope_Descendants, &self.either, &self.request)
        };
        if let Some(home) = &self.home
            && let Ok(found) = below(home)
            && unsafe { found.Length() }? > 0
        {
            return Ok(found);
        }
        // A hidden native parent may omit its XAML children from the UIA tree.
        // Ask their own providers directly before concluding that the tray is empty.
        let mut result = Err(windows::core::Error::from(E_FAIL));
        for root in std::iter::once(self.taskbar).chain(islands(self.taskbar)) {
            let part = unsafe { self.automation.ElementFromHandle(root) };
            result = part.as_ref().map_err(Clone::clone).and_then(below);
            let count = result
                .as_ref()
                .map(|found| unsafe { found.Length() }.unwrap_or_default());
            trace(format_args!(
                "parent={} buttons={:?}",
                root == self.taskbar,
                count.map_err(|e| e.code())
            ));
            if count.unwrap_or_default() > 0 {
                // Keep the whole island. The arrow and promoted icons can have different parents.
                self.home = part.ok();
                break;
            }
        }
        result
    }

    fn find(&mut self) -> Result<()> {
        let mut icons: Vec<(IUIAutomationElement, Rect)> = Vec::new();
        let mut own = Vec::new();
        let found = self.search()?;
        let mut arrow = None;
        let mut empty = 0;
        unsafe {
            for index in 0..found.Length()? {
                let Ok(button) = found.GetElement(index) else {
                    continue;
                };
                let area = Rect::from(button.CachedBoundingRectangle().unwrap_or_default());
                empty += usize::from(area.is_empty());
                let id = String::from_utf16_lossy(&button.CachedAutomationId().unwrap_or_default());
                let class = String::from_utf16_lossy(&button.CachedClassName().unwrap_or_default());
                let name = String::from_utf16_lossy(&button.CachedName().unwrap_or_default());
                match role(&id, &class, &name) {
                    Role::Icon => icons.push((button, area)),
                    Role::Arrow => arrow = Some(button),
                    Role::System if !area.is_empty() => own.push((button, area)),
                    Role::System => {}
                }
            }
        }
        trace(format_args!("empty rectangles={empty}"));
        // Hidden buttons can still be invoked. With no coordinates keep provider order
        // and use a generic icon (or the last picture) until Explorer draws them.
        if icons.iter().all(|(_, area)| !area.is_empty()) {
            icons.sort_by_key(|(_, area)| area.left);
        }
        self.arrow = arrow.or_else(|| {
            let first = icons
                .iter()
                .filter(|(_, area)| !area.is_empty())
                .map(|(_, area)| area.left)
                .min()?;
            own.into_iter()
                .min_by_key(|(_, area)| area.left)
                .filter(|(_, area)| area.left < first)
                .map(|(button, _)| button)
        });
        let print = self.print(&icons);
        let old = std::mem::take(&mut self.known);
        for (index, (button, area)) in icons.iter().enumerate() {
            let id = unsafe { id_of(button) }.unwrap_or_default();
            let name =
                String::from_utf16_lossy(&unsafe { button.CachedName() }.unwrap_or_default());
            // The buttons overlap a little.
            let next = icons
                .get(index + 1)
                .map_or(area.right, |(_, next)| next.left);
            let area = Rect {
                right: area.right.min(next),
                ..*area
            };
            let before = old.iter().find(|known| known.icon.id == id);
            let now = print.as_ref().map(|print| print.mark(area));
            let kept = |known: &Known| (known.icon.picture.clone(), known.icon.plain);
            let (mark, (picture, plain)) = match (now, before) {
                (Some(now), Some(before)) if before.print == Some(now) => (Some(now), kept(before)),
                (Some(now), _) => {
                    let cut = print.as_ref().and_then(|print| cut_out(print, area));
                    (
                        Some(now),
                        cut.map_or((None, false), |(picture, plain)| (Some(picture), plain)),
                    )
                }
                (None, Some(before)) => (before.print, kept(before)),
                (None, None) => (None, (None, false)),
            };
            self.known.push(Known {
                icon: TrayIcon {
                    id,
                    name,
                    picture,
                    plain,
                },
                print: mark,
                button: button.clone(),
            });
        }
        Ok(())
    }

    /// What the taskbar draws around the icons. None while the pointer is over them, because then one of them has a
    /// light behind it.
    fn print(&self, icons: &[(IUIAutomationElement, Rect)]) -> Option<Print> {
        if icons.iter().any(|(_, area)| area.is_empty()) {
            return None;
        }
        let (first, last) = (icons.first()?.1, icons.last()?.1);
        let whole = Rect {
            right: last.right,
            ..first
        };
        let mut pointer = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pointer) };
        if whole
            .inset(-8)
            .contains(&Rect::new(pointer.x, pointer.y, 1, 1))
        {
            return None;
        }
        let dpi = unsafe { GetDpiForWindow(self.taskbar) };
        Print::of(self.taskbar, whole, crate::pixels(16, dpi)).ok()
    }

    fn carry_out(&mut self, wish: &TrayWish) {
        let button = |keeper: &Keeper, id: &str| {
            let known = keeper.known.iter().find(|known| known.icon.id == id);
            known.map(|known| known.button.clone())
        };
        let press = |button: &IUIAutomationElement| unsafe {
            if let Ok(pattern) = button.GetCurrentPattern(UIA_InvokePatternId)
                && let Ok(invoke) = pattern.cast::<IUIAutomationInvokePattern>()
            {
                return invoke.Invoke();
            }
            if let Ok(pattern) = button.GetCurrentPattern(UIA_ExpandCollapsePatternId)
                && let Ok(expand) = pattern.cast::<IUIAutomationExpandCollapsePattern>()
            {
                return if expand.CurrentExpandCollapseState()? == ExpandCollapseState_Expanded {
                    expand.Collapse()
                } else {
                    expand.Expand()
                };
            }
            button
                .GetCurrentPattern(UIA_LegacyIAccessiblePatternId)?
                .cast::<IUIAutomationLegacyIAccessiblePattern>()?
                .DoDefaultAction()
        };
        match wish {
            TrayWish::Check => {
                // The overflow arrow can appear alongside the previous group
                // of icons. Search the taskbar again after a layout change.
                self.home = None;
                self.read();
                return;
            }
            TrayWish::Look => {
                if self.read_at.is_none_or(|before| before.elapsed() > OLD) {
                    self.read();
                }
                return;
            }
            _ => {}
        }
        // Only a press gives another program the right to come to the front.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let done = match wish {
            TrayWish::Press(id) => button(self, id).as_ref().map(press),
            TrayWish::Menu(id) => button(self, id)
                .map(|button| unsafe { button.cast::<IUIAutomationElement3>()?.ShowContextMenu() }),
            TrayWish::Hidden => self.arrow.as_ref().map(press),
            TrayWish::Look | TrayWish::Check => unreachable!(),
        };
        trace(format_args!(
            "arrow press={} result={:?}",
            *wish == TrayWish::Hidden,
            done.as_ref().map(|r| r.as_ref().err().map(|e| e.code()))
        ));
        self.pressed = true;
        match done {
            Some(Ok(())) => self.read_after(ANSWER),
            // It is gone, or the taskbar was built anew.
            _ => self.begin(),
        }
    }
}

impl Listener for Keeper {
    fn message(&mut self, window: HWND, message: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match message {
            WM_TIMER => {
                let _ = unsafe { KillTimer(Some(window), 1) };
                self.read();
            }
            _ if message == self.explorer_started => self.begin(),
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

fn class_of(window: HWND) -> String {
    let mut letters = [0; 256];
    let len = unsafe { GetClassNameW(window, &mut letters) };
    String::from_utf16_lossy(&letters[..len as usize])
}

fn children(taskbar: HWND) -> Vec<HWND> {
    unsafe extern "system" fn collect(child: HWND, out: LPARAM) -> BOOL {
        unsafe { &mut *(out.0 as *mut Vec<HWND>) }.push(child);
        BOOL(1)
    }
    let mut roots = Vec::new();
    if !taskbar.is_invalid() {
        let _ = unsafe {
            EnumChildWindows(
                Some(taskbar),
                Some(collect),
                LPARAM((&raw mut roots) as isize),
            )
        };
    }
    roots
}

fn islands(taskbar: HWND) -> impl Iterator<Item = HWND> {
    children(taskbar).into_iter().filter(|child| {
        matches!(
            class_of(*child).as_str(),
            "TrayNotifyWnd"
                | "Windows.UI.Composition.DesktopWindowContentBridge"
                | "Windows.UI.Input.InputSite.WindowClass"
                | "Windows.UI.Core.CoreWindow"
        )
    })
}

#[derive(Debug, PartialEq)]
enum Role {
    Icon,
    Arrow,
    System,
}

fn role(id: &str, class: &str, name: &str) -> Role {
    if class == CHEVRON {
        Role::Arrow
    } else if id == ICON || class == NOTIFY {
        Role::Icon
    } else if name.contains("숨겨진")
        || name.to_lowercase().contains("hidden icons")
        || name.to_lowercase().contains("overflow")
    {
        Role::Arrow
    } else if class == VIEW && id.is_empty() && !name.is_empty() {
        Role::Icon
    } else {
        Role::System
    }
}

unsafe fn id_of(button: &IUIAutomationElement) -> Result<String> {
    unsafe {
        let list: *mut SAFEARRAY = button.GetRuntimeId()?;
        let mut numbers = std::ptr::null_mut();
        let read = SafeArrayAccessData(list, &mut numbers).and_then(|()| {
            let count = SafeArrayGetUBound(list, 1)? + 1;
            let numbers = std::slice::from_raw_parts(numbers.cast::<i32>(), count.max(0) as usize);
            let words: Vec<String> = numbers.iter().map(i32::to_string).collect();
            SafeArrayUnaccessData(list)?;
            Ok(words.join("."))
        });
        let _ = SafeArrayDestroy(list);
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promoted_icons_and_the_arrow_are_known_without_screen_coordinates() {
        assert_eq!(role(ICON, VIEW, "hidden icons"), Role::Icon);
        assert_eq!(role("", NOTIFY, "Probe"), Role::Icon);
        assert_eq!(role("", VIEW, "Probe"), Role::Icon);
        assert_eq!(role("", CHEVRON, ""), Role::Arrow);
        assert_eq!(role(OWN, VIEW, "Show hidden icons"), Role::Arrow);
        assert_eq!(role(OWN, VIEW, "숨겨진 아이콘 표시"), Role::Arrow);
        assert_eq!(role(OWN, VIEW, "Network"), Role::System);
    }

    #[test]
    fn check_only_on_a_changed_tray_or_a_failed_read() {
        let now = Instant::now();
        let icons = Rect::new(500, 0, 100, 32);
        let with_arrow = Rect::new(468, 0, 132, 32);
        let mut check = Next::Moved(1, icons);
        assert!(!check.changed(now + BETWEEN.1, |_| Some(icons)));
        assert!(check.changed(now, |_| Some(with_arrow)));
        assert!(!check.changed(now, |_| Some(with_arrow)));
        check = Next::Moved(1, with_arrow);
        assert!(check.changed(now, |_| None));
        check = Next::Retry(now + BETWEEN.0);
        assert!(!check.changed(now, |_| None));
        assert!(check.changed(now + BETWEEN.0, |_| None));
        assert!(!check.changed(now + BETWEEN.1, |_| None));
    }
}
