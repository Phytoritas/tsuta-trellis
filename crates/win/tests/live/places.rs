use super::*;
use std::sync::{Arc, mpsc::channel};
use tsuta_shell::tidy::{Layout, Order, TidyChange};
use tsuta_shell::workspace::desks::{DeskChange, Outcome, Stand};
use tsuta_shell::{Event, Rect, Shell, WindowId};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::core::{HSTRING, w};

const NAMES: [&str; 5] = ["plain", "minimum", "refuser", "max", "min"];

unsafe extern "system" fn window(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let kind = GetWindowLongPtrW(h, GWLP_USERDATA);
        if kind == 2 && msg == WM_GETMINMAXINFO {
            let size = &mut *(lp.0 as *mut MINMAXINFO);
            size.ptMinTrackSize = POINT { x: 1200, y: 360 };
            return LRESULT(0);
        }
        if kind == 3 && msg == WM_WINDOWPOSCHANGING {
            let position = &mut *(lp.0 as *mut WINDOWPOS);
            position.flags |= SWP_NOMOVE | SWP_NOSIZE;
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcW(h, msg, wp, lp)
    }
}

#[test]
#[ignore = "launched only by places"]
fn samples() {
    let root = private();
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as _,
            lpfnWndProc: Some(window),
            hInstance: GetModuleHandleW(None).unwrap().into(),
            lpszClassName: w!("LiveSamples"),
            ..Default::default()
        };
        assert_ne!(RegisterClassExW(&wc), 0);
        let mut handles = vec![];
        for (index, title) in NAMES.iter().enumerate() {
            let h = CreateWindowExW(
                WS_EX_APPWINDOW,
                wc.lpszClassName,
                &HSTRING::from(*title),
                WS_OVERLAPPEDWINDOW,
                160 + index as i32 * 65,
                200 + index as i32 * 26,
                if index == 1 { 1370 } else { 960 },
                540,
                None,
                None,
                Some(wc.hInstance),
                None,
            )
            .unwrap();
            let _ = ShowWindow(
                h,
                match index {
                    3 => SW_SHOWMAXIMIZED,
                    4 => SW_SHOWMINNOACTIVE,
                    _ => SW_SHOWNOACTIVATE,
                },
            );
            SetWindowLongPtrW(h, GWLP_USERDATA, index as isize + 1);
            handles.push(h.0 as isize);
        }
        fs::write(root.join("windows.json"), serde_json::to_vec(&handles).unwrap()).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

fn frame(h: WindowId) -> Rect {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(h.handle(), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut rect).cast(), size_of::<RECT>() as _).unwrap()
    };
    rect.into()
}

#[test]
#[ignore = "private window fixture"]
fn places() {
    let root = private();
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut child =
        ChildApp(Process::new(env::current_exe().unwrap()).args(["--ignored", "--exact", "places::samples"]).spawn().unwrap());
    let file = root.join("windows.json");
    eventually("sample windows", || file.exists());
    sleep(Duration::from_millis(200));
    let windows: Vec<WindowId> =
        serde_json::from_slice::<Vec<isize>>(&fs::read(file).unwrap()).unwrap().into_iter().map(WindowId).collect();
    assert_eq!(windows.len(), NAMES.len());
    for id in &windows {
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(id.handle(), Some(&mut pid));
        }
        assert_eq!(pid, child.0.id());
    }
    let (tx, rx) = channel();
    let sink = Arc::new(move |e| tx.send(e).unwrap());
    let mut shell = Shell::new(&root.join("win"), Default::default(), sink);
    let event = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    shell.desks().put_away("Room".into(), String::new());
    let Event::Desk(DeskChange::Saved(desk)) = event() else { panic!("save failed") };
    println!("saved {} windows", desk.windows.len());
    assert_eq!(desk.windows.len(), windows.len());
    let ids: Vec<_> = desk
        .windows
        .iter()
        .map(|w| {
            assert_eq!(w.what, What::Program);
            let place = NAMES.iter().position(|n| *n == w.title).unwrap();
            assert_eq!(
                w.place.stand,
                match place {
                    3 => Stand::Maximized,
                    4 => Stand::Minimized,
                    _ => Stand::Usual,
                }
            );
            windows[place]
        })
        .collect();
    let fixed = windows[2];
    let before = frame(fixed);
    let group: Vec<_> = ids.iter().copied().filter(|id| *id != windows[4]).collect();
    let order = Order {
        layout: Layout::Columns,
        windows: group.clone(),
        monitor: desk.windows[0].place.monitor.handle,
        main_right: false,
        main_share: None,
    };
    let (send, recv) = channel();
    shell.tidy().preview(order.clone(), move |frames| send.send(frames).unwrap());
    let wanted = recv.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(wanted.len(), group.len());
    shell.tidy().arrange(order);
    let Event::Tidy(TidyChange::Arranged { refused, gone, .. }) = event() else { panic!("no result") };
    sleep(Duration::from_millis(500));
    let mut misplaced = vec![];
    for (id, target) in group.iter().zip(wanted) {
        let actual = frame(*id);
        let label = NAMES[windows.iter().position(|w| w == id).unwrap()];
        println!("{label} requested {target:?} observed {actual:?}");
        if *id != fixed && target != actual {
            misplaced.push(label);
        }
    }
    println!("refusal reported={}, gone={}", refused.contains(&fixed), gone.len());
    assert_eq!(before, frame(fixed));
    assert!(gone.is_empty());
    assert_eq!(refused, [fixed]);
    assert!(unsafe { IsIconic(windows[4].handle()).as_bool() });
    shell.tidy().undo();
    assert!(matches!(event(), Event::Tidy(TidyChange::Undone { left: 0 })));
    sleep(Duration::from_millis(400));
    let mut undo_bad = vec![];
    for (w, id) in desk.windows.iter().zip(&ids) {
        match w.place.stand {
            Stand::Usual if w.place.frame != frame(*id) => undo_bad.push(w.title.clone()),
            Stand::Maximized if !unsafe { IsZoomed(id.handle()).as_bool() } => undo_bad.push(w.title.clone()),
            Stand::Minimized if !unsafe { IsIconic(id.handle()).as_bool() } => undo_bad.push(w.title.clone()),
            _ => (),
        }
    }
    println!("undo mismatches {undo_bad:?}");
    // Preserve the saved z-order for five same-executable windows.
    for id in ids.iter().rev() {
        unsafe {
            SetWindowPos(id.handle(), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)
                .unwrap();
        }
    }
    sleep(Duration::from_millis(250));
    let mut changed = desk.clone();
    let i = ids.iter().position(|id| *id == fixed).unwrap();
    changed.windows[i].place.frame = before.moved(130, 80);
    let j = ids.iter().position(|id| *id == windows[0]).unwrap();
    changed.windows[j].place.frame = frame(windows[0]).moved(53, 37);
    shell.desks().lay_out(changed.clone(), (0..windows.len()).collect());
    let mut reported = false;
    let mut seen = vec![false; windows.len()];
    loop {
        match event() {
            Event::Desk(DeskChange::Window { index, outcome, .. }) => {
                println!("desk {} {outcome:?}", changed.windows[index].title);
                assert!(!seen[index]);
                seen[index] = true;
                if index == i {
                    reported = matches!(outcome, Outcome::Refused);
                } else {
                    assert!(matches!(outcome, Outcome::Placed));
                }
            }
            Event::Desk(DeskChange::LaidOut { .. }) => break,
            _ => panic!("unexpected response"),
        }
    }
    sleep(Duration::from_millis(350));
    assert!(seen.iter().all(|v| *v));
    let minimum = ids.iter().position(|id| *id == windows[1]).unwrap();
    let desk_ok = frame(windows[0]) == changed.windows[j].place.frame
        && frame(windows[1]) == changed.windows[minimum].place.frame
        && frame(fixed) == before
        && unsafe { IsIconic(windows[4].handle()).as_bool() && IsZoomed(windows[3].handle()).as_bool() };
    println!("desk positions and stands correct except refuser={desk_ok}, refusal reported={reported}");
    unsafe {
        PostMessageW(Some(windows[0].handle()), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
    }
    eventually("fixture exit", || child.0.try_wait().unwrap().is_some());
    assert!(child.0.wait().unwrap().success());
    assert!(misplaced.is_empty() && undo_bad.is_empty() && desk_ok);
    assert!(reported, "a request accepted by Windows is not necessarily obeyed");
}
