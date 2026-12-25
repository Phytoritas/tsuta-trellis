use super::*;
use tsuta_ui::geometry::Rect;
use tsuta_win::demo::{self, Demo};
use tsuta_win::glass::{WM_NEWS, WM_PRESS};
use tsuta_win::host::{Host, Options, Stand};
use tsuta_win::panel::Room;
use tsuta_win::program::Site;
use tsuta_win::screens::Screen;
use tsuta_win::state::Part;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::w;

fn host(real: bool, keys: bool) -> Host {
    let root = private();
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let options = Options { stand: Stand::Trial { at_bottom: false }, keys, monitor: None };
    Host::start(options, |window| {
        if real {
            let (engines, state) = Engines::start(window, WM_NEWS, &root.join("win"), Default::default(), false)?;
            Ok((Box::new(engines), state))
        } else {
            let mut demo = Demo::new(None);
            let mut state = demo::state(false);
            demo.dress(&mut state);
            Ok((Box::new(demo), state))
        }
    })
    .expect("trial bar")
}

fn turn(host: &mut Host, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        assert!(host.turn(Some(end), None));
    }
}

fn open(host: &mut Host, screen: Screen, part: Part) -> HWND {
    if screen == Screen::Moments {
        host.program.borrow_mut().state.moments.queue.push_back(tsuta_win::moments::Moment::Reading("Trial".into()));
    }
    host.program.borrow_mut().command(Command::Open(screen, part));
    turn(host, 230);
    let program = host.program.borrow();
    let pane = program.screen(screen).expect("panel");
    assert!(pane.is_open() && !program.trouble);
    pane.frame.window
}

fn send(host: &mut Host, h: HWND, message: u32, wp: usize, lp: isize) {
    unsafe { PostMessageW(Some(h), message, WPARAM(wp), LPARAM(lp)).unwrap() };
    turn(host, 65);
}

fn field(host: &Host, screen: Screen) -> (String, bool, Rect) {
    let mut program = host.program.borrow_mut();
    let pane = program.panes.iter_mut().find(|p| p.shown.screen == Some(screen)).unwrap();
    let field = pane.shown.panel.field().expect("edit field");
    (field.text().into(), field.composing().is_some(), field.area)
}

fn compose(host: &mut Host, h: HWND, ime: HIMC, screen: Screen, letters: &str) {
    send(host, h, WM_IME_STARTCOMPOSITION, 0, 0);
    let text: Vec<u16> = letters.encode_utf16().collect();
    let bytes = (text.len() * 2) as u32;
    assert!(unsafe { ImmSetCompositionStringW(ime, SCS_SETSTR, Some(text.as_ptr().cast()), bytes, None, 0).as_bool() });
    send(host, h, WM_IME_COMPOSITION, 0, GCS_COMPSTR.0 as _);
    assert!(field(host, screen).1, "no composition from IMM");
}

#[test]
#[ignore = "private desktop, current input layout only"]
fn ime() {
    private();
    let _apartment = tsuta_shell::system::clipboard::drag::Apartment::enter().unwrap();
    for screen in [Screen::Find, Screen::Sheet] {
        let mut host = host(false, false);
        let h = open(&mut host, screen, if screen == Screen::Sheet { Part::Notes } else { Part::Usual });
        let ime = unsafe { ImmGetContext(h) };
        let mut candidate = CANDIDATEFORM::default();
        let has_candidate = unsafe { ImmGetCandidateWindow(ime, 0, &mut candidate).as_bool() };
        let (expected, scale) = {
            let mut p = host.program.borrow_mut();
            let pane = p.panes.iter_mut().find(|p| p.frame.window == h).unwrap();
            (pane.shown.caret().unwrap(), pane.shown.scale)
        };
        let caret = ((expected.x * scale).round() as i32, (expected.y * scale).round() as i32);
        let candidate_xy = (candidate.ptCurrentPos.x, candidate.ptCurrentPos.y);
        println!("{screen:?} caret {caret:?}, IMM candidate {:?}", has_candidate.then_some(candidate_xy));
        if has_candidate {
            assert_eq!(candidate_xy, caret);
            assert_eq!(candidate.dwStyle, CFS_EXCLUDE);
        } else {
            // Glass only submits coordinates in the foreground. This desktop never takes it.
            let helper = env::var_os("LIVE_IME").unwrap();
            let args = [expected.x, expected.y, expected.w, expected.h, scale].map(|v| v.to_string());
            assert!(Process::new(helper).args(args).status().unwrap().success());
        }
        compose(&mut host, h, ime, screen, "한");
        assert_eq!(field(&host, screen).0, "한");
        assert!(unsafe { ImmNotifyIME(ime, NI_COMPOSITIONSTR, CPS_COMPLETE, 0).as_bool() });
        turn(&mut host, 60);
        assert!(!field(&host, screen).1);
        send(&mut host, h, WM_IME_ENDCOMPOSITION, 0, 0);
        assert_eq!(field(&host, screen).0, "한");
        send(&mut host, h, WM_CHAR, '글' as usize, 0);
        assert_eq!(field(&host, screen).0, "한글");
        send(&mut host, h, WM_KEYDOWN, VK_BACK.0 as usize, 1);
        assert_eq!(field(&host, screen).0, "한");
        compose(&mut host, h, ime, screen, "가");
        assert_eq!(field(&host, screen).0, "한가");
        assert!(unsafe { ImmNotifyIME(ime, NI_COMPOSITIONSTR, CPS_CANCEL, 0).as_bool() });
        send(&mut host, h, WM_IME_COMPOSITION, 0, 0);
        assert_eq!(field(&host, screen).0, "한");
        assert!(!field(&host, screen).1);
        compose(&mut host, h, ime, screen, "글");
        assert_eq!(field(&host, screen).0, "한글");
        let area = field(&host, screen).2;
        let x = ((area.x + 1.) * scale).round() as isize;
        let y = ((area.y + area.h / 2.) * scale).round() as isize;
        send(&mut host, h, WM_PRESS, 0, x | (y << 16));
        send(&mut host, h, WM_IME_ENDCOMPOSITION, 0, 0);
        let result = field(&host, screen);
        println!(
            "{screen:?} IMM composition, commit, Backspace and cancel OK, click leaves {:?}, composing={}",
            result.0, result.1
        );
        assert_eq!(result.0, "한글");
        assert!(!result.1);
        unsafe {
            let _ = ImmReleaseContext(h, ime);
        }
    }
}

#[test]
#[ignore = "registers Alt+Space only on the private desktop"]
fn keys() {
    private();
    let _apartment = tsuta_shell::system::clipboard::drag::Apartment::enter().unwrap();
    let owned = unsafe { RegisterHotKey(None, 42, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0.into()) };
    if let Err(e) = &owned {
        assert_eq!(e.code(), ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult());
    }
    println!("attempting host with conflict, registered test key={}", owned.is_ok());
    let mut trial = host(false, true);
    assert_eq!(trial.program.borrow().state.notice, tsuta_win::words::key_taken());
    println!("conflict notice present");
    turn(&mut trial, 250);
    trial.program.borrow_mut().command(Command::Quit);
    trial.run(None);
    drop(trial);
    println!("first host dropped");
    if owned.is_ok() {
        unsafe {
            UnregisterHotKey(None, 42).unwrap();
        }
    }
    let mut host = host(false, true);
    println!("second host ready");
    assert_eq!(host.program.borrow().state.notice == tsuta_win::words::key_taken(), owned.is_err());
    assert!(unsafe { RegisterHotKey(None, 42, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0.into()) }.is_err());
    let h = unsafe { FindWindowW(w!("TsutaWin"), w!("Tsuta Win")).unwrap() };
    println!("listener found");
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut owner));
    }
    assert_eq!(owner, std::process::id());
    send(&mut host, h, WM_HOTKEY, 1, MOD_ALT.0 as isize | ((VK_SPACE.0 as isize) << 16));
    assert!(host.program.borrow().screen(Screen::Find).is_some_and(|p| p.is_open()));
    drop(host);
    if owned.is_ok() {
        unsafe {
            RegisterHotKey(None, 42, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0.into()).unwrap();
            UnregisterHotKey(None, 42).unwrap();
        }
    }
    println!("Alt+Space conflict notice and finder OK, successful registration + release tested={}", owned.is_ok());
}

fn site(monitor: isize, scale: f32) -> Site {
    let area = Rect::new(0., 0., 1600., 1000.);
    let room = Room { monitor, screen: area, work: area, bar: Rect::new(0., 0., 1600., 46.), at_bottom: false, anchor: None };
    Site { room, scale, corner: if monitor == 1 { (0, 0) } else { (-3200, 80) }, slim: false, covered: false }
}

const SCREENS: [Screen; 7] =
    [Screen::Sheet, Screen::Sound, Screen::Find, Screen::Tidy, Screen::Resume, Screen::Drawer, Screen::Moments];

#[test]
#[ignore = "private desktop, simulated rooms"]
fn scales() {
    let mut host = host(false, false);
    host.program.borrow_mut().set_sites(vec![site(1, 1.), site(2, 2.)]);
    for screen in SCREENS {
        for monitor in [1, 2] {
            host.program.borrow_mut().home = monitor - 1;
            open(&mut host, screen, Part::Usual);
            for scale in [1., 1.5, 2., 1.] {
                let target = site(monitor as isize, scale);
                let mut sites = vec![site(1, 1.), site(2, 2.)];
                sites[monitor - 1] = target;
                host.program.borrow_mut().set_sites(sites);
                turn(&mut host, 60);
                let p = host.program.borrow();
                let pane = p.screen(screen).unwrap();
                assert!(pane.is_open() && !p.trouble);
                assert_eq!(pane.shown.scale, scale);
                assert_eq!(pane.shown.room.monitor, monitor as isize);
                let mut r = RECT::default();
                unsafe {
                    GetWindowRect(pane.frame.window, &mut r).unwrap();
                }
                let px = |v: f32| (v * scale).round() as i32;
                let a = pane.shown.area;
                assert_eq!(
                    (r.left, r.top, r.right - r.left, r.bottom - r.top),
                    (target.corner.0 + px(a.x), target.corner.1 + px(a.y), px(a.w), px(a.h))
                );
            }
            host.program.borrow_mut().close(screen);
            turn(&mut host, 300);
        }
        println!("{screen:?} followed 100%, 150%, 200%, 100% on both simulated rooms");
    }
}

#[test]
#[ignore = "20 minutes on the private desktop with real engines"]
fn soak() {
    let mut host = host(true, false);
    turn(&mut host, 10_000);
    let started = Instant::now();
    let mut rounds = 0;
    loop {
        for screen in SCREENS {
            open(&mut host, screen, Part::Usual);
            host.program.borrow_mut().close(screen);
            turn(&mut host, 350);
        }
        rounds += 1;
        turn(&mut host, 11_000);
        let p = host.program.borrow();
        println!(
            "round {rounds} elapsed {:.1} s, panes {}, index entries {}",
            started.elapsed().as_secs_f32(),
            p.panes.len(),
            p.state.find.known
        );
        if started.elapsed() >= Duration::from_secs(1200) {
            break;
        }
    }
    host.program.borrow_mut().command(Command::Quit);
    host.run(None);
}

#[test]
#[ignore = "private desktop, actual drawer OLE target"]
fn drops() {
    use windows::Win32::System::{Com::*, Memory::*, Ole::*, SystemServices::*};
    use windows::Win32::UI::Shell::*;
    use windows::core::{HSTRING, Interface};
    let root = private();
    let mut host = host(true, false);
    let h = open(&mut host, Screen::Drawer, Part::Usual);
    let path = root.join("Work").join("notes.txt");
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_path()), None).unwrap() };
    let files: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject).unwrap() };
    let text: IDataObject = unsafe { SHCreateDataObject(None, None, None).unwrap() };
    let sentence = "온실 관찰";
    let wide: Vec<_> = sentence.encode_utf16().chain([0]).collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).unwrap();
        let pointer = GlobalLock(memory).cast::<u16>();
        assert!(!pointer.is_null());
        pointer.copy_from_nonoverlapping(wide.as_ptr(), wide.len());
        let _ = GlobalUnlock(memory);
        let medium = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as _, u: STGMEDIUM_0 { hGlobal: memory }, ..Default::default() };
        let format = FORMATETC {
            cfFormat: CF_UNICODETEXT.0,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as _,
            ..Default::default()
        };
        text.SetData(&format, &medium, true).unwrap();
    }
    // The registration belongs to the drawer on this same STA. Never inspect another process's properties.
    let target = unsafe {
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(h, Some(&mut pid));
        assert_eq!(pid, std::process::id());
        assert_eq!(thread, GetCurrentThreadId());
        let raw = GetPropW(h, w!("OleDropTargetInterface")).0;
        IDropTarget::from_raw_borrowed(&raw).expect("registration not exposed by this OLE runtime").clone()
    };
    for (i, object) in [files, text].iter().enumerate() {
        let mut effect = DROPEFFECT_COPY;
        unsafe {
            target.DragEnter(object, MK_LBUTTON, POINTL::default(), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            target.DragOver(MK_LBUTTON, POINTL::default(), &mut effect).unwrap();
            target.Drop(object, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
        }
        eventually("OLE drop", || {
            turn(&mut host, 35);
            host.program.borrow().state.drawer.len() == i + 1
        });
    }
    let things = host.program.borrow().state.drawer.clone();
    assert!(things.iter().any(|t| t.paths == [path.clone()]));
    assert!(things.iter().any(|t| fs::read_to_string(&t.paths[0]).unwrap() == sentence));
    println!("file and Korean text arrived through IDropTarget with COPY");
    // Use exactly the paths received above. The private desktop cannot drive a physical mouse.
    let recipient = env::var_os("LIVE_OLE").unwrap();
    for thing in things {
        let mode = match thing.kind {
            tsuta_win::drawer::Kind::Text => "text",
            tsuta_win::drawer::Kind::File => "file",
            _ => panic!("unexpected item"),
        };
        assert_eq!(thing.paths.len(), 1);
        assert!(Process::new(&recipient).arg(&thing.paths[0]).arg(mode).status().unwrap().success());
    }
}
