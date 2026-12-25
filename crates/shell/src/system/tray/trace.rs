//! Optional diagnostics for the hosted desktop. No titles, names, paths or arbitrary AutomationIds.

use super::{ICON, OWN, children, class_of};
use crate::windows::{Process, process_of};
use std::fmt::Write;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::Threading::OpenProcessToken;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

pub(super) fn trace(message: std::fmt::Arguments<'_>) {
    use std::io::Write;
    if let Some(path) = std::env::var_os("TSUTA_TRAY_TRACE")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

fn elevated(process: u32) -> Option<bool> {
    let process = Process::open(process)?;
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0;
    unsafe {
        OpenProcessToken(process.0, TOKEN_QUERY, &mut token).ok()?;
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of_val(&elevation) as u32,
            &mut size,
        );
        let _ = CloseHandle(token);
        result.ok().map(|()| elevation.TokenIsElevated != 0)
    }
}

pub(super) fn inventory(automation: &IUIAutomation, taskbar: HWND) {
    if std::env::var_os("TSUTA_TRAY_TRACE").is_none() || taskbar.is_invalid() {
        return;
    }
    trace(format_args!(
        "elevated Win={:?} Explorer={:?}",
        elevated(std::process::id()),
        elevated(process_of(taskbar))
    ));
    let mut roots = vec![taskbar];
    for class in [
        w!("NotifyIconOverflowWindow"),
        w!("TopLevelWindowForOverflowXamlIsland"),
        w!("XamlExplorerHostIslandWindow"),
    ] {
        let mut last = None;
        while let Ok(window) = unsafe { FindWindowExW(None, last, class, None) } {
            if window.is_invalid() {
                break;
            }
            if process_of(window) == process_of(taskbar) {
                roots.push(window);
            }
            last = Some(window);
        }
    }
    for root in roots {
        let mut lines = String::new();
        for window in std::iter::once(root).chain(children(root)) {
            let _ = writeln!(
                lines,
                "native root={} class={:?} visible={}",
                window == root,
                class_of(window),
                unsafe { IsWindowVisible(window) }.as_bool()
            );
            if let Err(error) = elements(automation, window, &mut lines) {
                let _ = writeln!(lines, "  UIA error {:?}", error.code());
            }
        }
        trace(format_args!("{lines}"));
    }
}

fn elements(automation: &IUIAutomation, window: HWND, lines: &mut String) -> Result<()> {
    unsafe {
        let request = automation.CreateCacheRequest()?;
        let raw = automation.RawViewCondition()?;
        request.SetTreeFilter(&raw)?;
        for property in [
            UIA_ClassNamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_AutomationIdPropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
        ] {
            request.AddProperty(property)?;
        }
        request.AddPattern(UIA_InvokePatternId)?;
        let root = automation.ElementFromHandle(window)?;
        let all = root.FindAllBuildCache(TreeScope_Subtree, &raw, &request)?;
        for index in 0..all.Length()? {
            let Ok(item) = all.GetElement(index) else {
                continue;
            };
            let class = String::from_utf16_lossy(&item.CachedClassName().unwrap_or_default());
            let id = item.CachedAutomationId().unwrap_or_default();
            let kind = if id == ICON {
                ICON
            } else if id == OWN {
                OWN
            } else if id.is_empty() {
                "empty"
            } else {
                "other"
            };
            let area = item.CachedBoundingRectangle().unwrap_or_default();
            let _ = writeln!(
                lines,
                "  UIA class={class:?} type={} id={kind} enabled={} offscreen={} size={}x{} invoke={}",
                item.CachedControlType().unwrap_or_default().0,
                item.CachedIsEnabled().unwrap_or_default().as_bool(),
                item.CachedIsOffscreen().unwrap_or_default().as_bool(),
                area.right - area.left,
                area.bottom - area.top,
                item.GetCachedPattern(UIA_InvokePatternId).is_ok()
            );
        }
        Ok(())
    }
}
