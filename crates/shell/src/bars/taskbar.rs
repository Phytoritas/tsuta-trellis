//! Hides the taskbar of Windows while ours takes its place, and brings it back whatever happens. Explorer
//! keeps running all the time.

use super::Mode;
use crate::store;
use crate::windows::Process;
use serde::{Deserialize, Serialize};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE,
    SetProcessWorkingSetSize, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindowAsync,
};
use windows::core::{PCWSTR, w};

const WATCH: &str = "--watch-taskbar";

/// What has to be undone, and for which process. It lies on the disk while the taskbar is hidden.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    process: u32,
    started: u64,
    /// The taskbar already hid itself before.
    was_hiding: bool,
}

fn note_file(home: &Path) -> PathBuf {
    home.join("taskbar.json")
}

pub(super) fn windows_of_taskbar() -> Vec<HWND> {
    let mut found: Vec<HWND> = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }
        .into_iter()
        .collect();
    let mut last = None;
    let class: PCWSTR = w!("Shell_SecondaryTrayWnd");
    while let Ok(next) = unsafe { FindWindowExW(None, last, class, None) } {
        if next.is_invalid() {
            break;
        }
        found.push(next);
        last = Some(next);
    }
    found
}

pub(super) fn show(windows: &[HWND], on: bool) {
    for window in windows
        .iter()
        .filter(|window| unsafe { IsWindowVisible(**window) }.as_bool() != on)
    {
        let _ = unsafe { ShowWindowAsync(*window, if on { SW_SHOWNA } else { SW_HIDE }) };
    }
}

fn state() -> u32 {
    let mut about = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut about) as u32 }
}

/// A taskbar that hides itself gives its part of the desktop free.
fn set_state(state: u32) {
    let mut about = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default(),
        lParam: LPARAM(state as isize),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut about) };
}

/// Writes the note, starts the watcher and only then hides the taskbar.
pub(super) fn hide(home: &Path) -> io::Result<()> {
    let own = std::process::id();
    let started = Process::open(own)
        .and_then(|process| process.started())
        .unwrap_or_default();
    // A note of a process that died tells how it was before.
    let earlier = store::load::<Note>(&note_file(home));
    let was_hiding = earlier.map_or_else(|| state() & ABS_AUTOHIDE != 0, |note| note.was_hiding);
    store::save(
        &note_file(home),
        &Note {
            process: own,
            started,
            was_hiding,
        },
    )?;
    let mut watcher = std::process::Command::new(std::env::current_exe()?);
    watcher
        .args([WATCH, &own.to_string(), &started.to_string()])
        .arg(home);
    watcher.creation_flags(CREATE_NO_WINDOW.0).spawn()?;
    bring_back_after_panic(home);
    replace(Mode::Instead);
    Ok(())
}

/// A new Explorer has its own work area. Keep the original recovery note and watcher.
pub(super) fn replace(mode: Mode) {
    prepare(mode, set_state, || show(&windows_of_taskbar(), false));
}

fn prepare(mode: Mode, apply: impl FnOnce(u32), hide: impl FnOnce()) {
    if mode == Mode::Instead {
        apply(ABS_AUTOHIDE | ABS_ALWAYSONTOP);
        hide();
    }
}

/// Shows the taskbar again if it was hidden by us. Harmless when there is nothing to do.
pub(crate) fn restore(home: &Path) {
    let file = note_file(home);
    let Some(note) = store::load::<Note>(&file) else {
        return;
    };
    show(&windows_of_taskbar(), true);
    set_state(if note.was_hiding {
        ABS_AUTOHIDE | ABS_ALWAYSONTOP
    } else {
        ABS_ALWAYSONTOP
    });
    let _ = std::fs::remove_file(file);
}

/// Brings the taskbar back when an earlier run could not do it, and its watcher neither.
pub(crate) fn recover(home: &Path) {
    let Some(note) = store::load::<Note>(&note_file(home)) else {
        return;
    };
    let started = Process::open(note.process).and_then(|process| process.started());
    if started != Some(note.started) {
        restore(home);
    }
}

fn bring_back_after_panic(home: &Path) {
    static HOOKED: Once = Once::new();
    let home = home.to_owned();
    HOOKED.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |about| {
            restore(&home);
            before(about);
        }));
    });
}

/// The program calls this first. When it was started as the watcher of the taskbar, this waits for the end of
/// the other process, brings the taskbar back and returns true. Then the program should end.
pub fn watch_taskbar_if_asked() -> bool {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let Some((process, started, home)) = asked(&arguments) else {
        return false;
    };
    unsafe {
        // Another process with the same number would have started at another time.
        let is_alive = Process::open(process).and_then(|known| known.started()) == Some(started);
        if is_alive && let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            WaitForSingleObject(handle, INFINITE);
            let _ = CloseHandle(handle);
        }
    }
    let ours = store::load::<Note>(&note_file(&home))
        .is_some_and(|note| (note.process, note.started) == (process, started));
    if ours {
        // Explorer may be starting again at the same moment.
        for _ in 0..60 {
            if !windows_of_taskbar().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        restore(&home);
    }
    true
}

fn asked(arguments: &[std::ffi::OsString]) -> Option<(u32, u64, PathBuf)> {
    let [mode, process, started, home] = arguments else {
        return None;
    };
    let number = |text: &std::ffi::OsString| text.to_str()?.parse::<u64>().ok();
    let process = u32::try_from(number(process)?).ok()?;
    (mode == WATCH).then_some((process, number(started)?, home.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestFolder;
    use crate::windows::tests::TestWindow;

    #[test]
    fn a_fresh_explorer_releases_the_work_area_before_hiding() {
        use std::cell::Cell;
        let state = Cell::new(ABS_ALWAYSONTOP);
        let hidden = Cell::new(false);
        let apply = |mode| {
            prepare(
                mode,
                |flags| state.set(flags),
                || {
                    assert_ne!(state.get() & ABS_AUTOHIDE, 0);
                    hidden.set(true);
                },
            )
        };
        apply(Mode::Beside);
        assert_eq!(state.get(), ABS_ALWAYSONTOP);
        assert!(!hidden.get());
        apply(Mode::Instead);
        assert!(hidden.get());
    }

    #[test]
    fn the_watcher_understands_its_task() {
        let given = |text: &[&str]| asked(&text.iter().map(Into::into).collect::<Vec<_>>());
        assert_eq!(
            given(&[WATCH, "12", "99", r"C:\a b"]),
            Some((12, 99, r"C:\a b".into()))
        );
        assert_eq!(given(&[WATCH, "x", "99", "C:"]), None);
        assert_eq!(given(&["--tray"]), None);
    }

    #[test]
    fn without_a_note_nothing_is_touched() {
        let folder = TestFolder::new("taskbar");
        restore(&folder.0);
        recover(&folder.0);
        assert!(!note_file(&folder.0).exists());
    }

    #[test]
    fn a_note_of_a_living_process_stays() {
        let folder = TestFolder::new("taskbar-alive");
        let process = std::process::id();
        let started = Process::open(process).unwrap().started().unwrap();
        store::save(
            &note_file(&folder.0),
            &Note {
                process,
                started,
                was_hiding: false,
            },
        )
        .unwrap();
        recover(&folder.0);
        assert!(note_file(&folder.0).exists());
    }

    #[test]
    fn a_window_is_hidden_and_shown_without_waiting() {
        let window = TestWindow::new("Tsuta taskbar stand-in");
        let handle = window.id.handle();
        let visible = || {
            std::thread::sleep(Duration::from_millis(80));
            unsafe { IsWindowVisible(handle) }.as_bool()
        };
        show(&[handle], false);
        assert!(!visible());
        show(&[handle], true);
        assert!(visible());
    }

    #[test]
    #[ignore = "hides the Windows taskbar for two seconds and changes whether it hides itself"]
    fn the_taskbar_goes_and_comes_back() {
        let folder = TestFolder::new("taskbar-real");
        let before = state();
        let own = std::process::id();
        store::save(
            &note_file(&folder.0),
            &Note {
                process: own,
                started: 0,
                was_hiding: before & ABS_AUTOHIDE != 0,
            },
        )
        .unwrap();
        set_state(ABS_AUTOHIDE | ABS_ALWAYSONTOP);
        show(&windows_of_taskbar(), false);
        std::thread::sleep(Duration::from_secs(2));
        restore(&folder.0);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(state() & ABS_AUTOHIDE, before & ABS_AUTOHIDE);
        assert!(
            windows_of_taskbar()
                .iter()
                .all(|window| unsafe { IsWindowVisible(*window) }.as_bool())
        );
    }
}
