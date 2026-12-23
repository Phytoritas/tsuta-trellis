//! Measures how long the file list of the Windows Explorer takes to fill, for a comparison with Tsuta Trellis.
//! It is the list Windows lends to every program (IExplorerBrowser). The rest of an Explorer window, which costs
//! time of its own, is not part of it. Usage
//!     explorer <file for the results> <empty folder> <folder>...

use std::io::Write;
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

/// Milliseconds after the folder was asked for.
struct Shown {
    first: f64,
    all: f64,
    count: i32,
    /// The longest time in which the window took no input.
    busy: f64,
}

fn main() -> Result<()> {
    let mut given = std::env::args().skip(1);
    let mut results = std::fs::File::create(given.next().expect("a file for the results")).unwrap();
    let empty = given.next().expect("an empty folder");
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        let instance = GetModuleHandleW(None)?.into();
        let class = w!("TrellisComparison");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let window = CreateWindowExW(Default::default(), class, None, style, 0, 0, 2480, 1520, None, None, Some(instance), None)?;
        let mut area = RECT::default();
        GetClientRect(window, &mut area)?;
        let browser: IExplorerBrowser = CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER)?;
        browser.SetOptions(EBO_NOPERSISTVIEWSTATE | EBO_NOTRAVELLOG)?;
        browser.Initialize(window, &area, Some(&FOLDERSETTINGS { ViewMode: FVM_DETAILS.0 as u32, fFlags: 0 }))?;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        for folder in given {
            show(&browser, &empty)?;
            let shown = show(&browser, &folder)?;
            writeln!(results, "{folder}\t{}\t{:.1}\t{:.1}\t{:.1}", shown.count, shown.first, shown.all, shown.busy).unwrap();
        }
        browser.Destroy()
    }
}

/// Goes to the folder and waits until the number of its entries stays the same for a while.
unsafe fn show(browser: &IExplorerBrowser, folder: &str) -> Result<Shown> {
    unsafe {
        let mut place = null_mut();
        SHParseDisplayName(&HSTRING::from(folder), None, &mut place, 0, None)?;
        let asked = Instant::now();
        browser.BrowseToIDList(place, SBSP_ABSOLUTE)?;
        let mut busy = asked.elapsed();
        CoTaskMemFree(Some(place.cast()));
        let (mut count, mut first, mut all) = (0, None, Duration::ZERO);
        while all.is_zero() && asked.elapsed() < Duration::from_secs(1) || asked.elapsed() < all + Duration::from_millis(1500) {
            MsgWaitForMultipleObjects(None, false, 1, QS_ALLINPUT);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let begin = Instant::now();
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
                busy = busy.max(begin.elapsed());
            }
            let now = browser.GetCurrentView::<IFolderView2>().and_then(|view| view.ItemCount(SVGIO_ALLVIEW)).unwrap_or(0);
            if now != count {
                count = now;
                all = asked.elapsed();
                first.get_or_insert(all);
            }
        }
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        Ok(Shown { first: ms(first.unwrap_or_default()), all: ms(all), count, busy: ms(busy) })
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
