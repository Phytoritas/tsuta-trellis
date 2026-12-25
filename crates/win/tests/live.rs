//! Run only via docs/win/live-checks/live.py. None of these tests uses the input desktop.
#[path = "live/panels.rs"]
mod panels;
#[path = "live/places.rs"]
mod places;

use std::env;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tsuta_shell::workspace::desks::What;
use tsuta_shell::workspace::link::{LinkToWin, TrellisTab, WorkState};
use tsuta_win::engine::Engine;
use tsuta_win::engines::Engines;
use tsuta_win::moments::Id;
use tsuta_win::state::{Command, State};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetThreadDesktop(thread: u32) -> isize;
    fn GetUserObjectInformationW(handle: isize, item: i32, name: *mut u16, size: u32, needed: *mut u32) -> i32;
}

fn private() -> PathBuf {
    let name = env::var("TSUTA_LIVE_DESKTOP").unwrap();
    assert!(name.starts_with("TsutaLive-"));
    let mut actual = [0u16; 256];
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        assert_ne!(desktop, 0);
        assert_ne!(GetUserObjectInformationW(desktop, 2, actual.as_mut_ptr(), 512, std::ptr::null_mut()), 0);
    }
    assert_eq!(name, String::from_utf16_lossy(&actual[..actual.iter().position(|c| *c == 0).unwrap()]));
    assert_eq!(env::var("TRELLIS_TEST_PIPE").unwrap(), format!("Trellis test {name}"));
    let base = env::temp_dir();
    assert!(base.file_name().unwrap().to_string_lossy().starts_with("tsuta-live-"));
    for (var, suffix) in [("TSUTA_HOME", "win"), ("TRELLIS_HOME", "trellis")] {
        assert_eq!(PathBuf::from(env::var_os(var).unwrap()), base.join(suffix));
    }
    base
}

fn eventually(label: &str, mut check: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !check() {
        assert!(Instant::now() < until, "waiting for {label}");
        sleep(Duration::from_millis(8));
    }
}

struct Real {
    engines: Engines,
    state: State,
    messages: Vec<String>,
}

impl Real {
    fn new(root: &Path) -> Real {
        let (engines, state) = Engines::start(HWND::default(), 0, &root.join("win"), Default::default(), false).unwrap();
        Real { engines, state, messages: vec![] }
    }

    fn send(&mut self, command: Command) {
        let reply = self.engines.carry_out(&mut self.state, command);
        self.record(reply.commands);
    }

    fn record(&mut self, output: Vec<Command>) {
        for item in output {
            if let Command::Say(text) = item {
                self.messages.push(text);
            }
        }
    }

    fn wait(&mut self, what: &str, check: impl Fn(&Self) -> bool) {
        eventually(what, || {
            let reply = self.engines.take(&mut self.state);
            self.record(reply.commands);
            check(self)
        })
    }

    fn save(&mut self) {
        let count = self.state.desks.len();
        self.send(Command::PutAway { name: format!("test {count}"), note: String::new() });
        self.wait("saved desk", |w| w.state.desks.len() > count);
    }

    fn undo(&mut self) {
        self.wait("new deed", |w| w.state.moments.deeds.len() == 1);
        let id = self.state.moments.deeds[0].0;
        self.send(Command::UndoDeed(id));
        self.wait("deed removed", |w| w.state.moments.deeds.is_empty());
    }
}

struct ChildApp(Child);

impl ChildApp {
    fn trellis(path: &Path) -> Self {
        let exe = env::var_os("LIVE_TRELLIS").unwrap();
        let app = Process::new(exe).arg(path).env_remove("TRELLIS_TRAY").spawn().unwrap();
        let mut child = Self(app);
        eventually("Trellis window", || {
            assert!(child.0.try_wait().unwrap().is_none());
            !child.windows().is_empty()
        });
        sleep(Duration::from_millis(900));
        child
    }

    fn windows(&self) -> Vec<HWND> {
        unsafe extern "system" fn each(h: HWND, data: LPARAM) -> BOOL {
            unsafe {
                let (wanted, out) = &mut *(data.0 as *mut (u32, Vec<HWND>));
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == *wanted && IsWindowVisible(h).as_bool() {
                    let mut class = [0u16; 64];
                    let len = GetClassNameW(h, &mut class);
                    if matches!(
                        String::from_utf16_lossy(&class[..len as usize]).as_str(),
                        "TsutaTrellisWindow" | "TsutaTrellisExtra"
                    ) {
                        out.push(h);
                    }
                }
                true.into()
            }
        }
        let mut args = (self.0.id(), Vec::<HWND>::new());
        if let Err(e) = unsafe { EnumWindows(Some(each), LPARAM(std::ptr::addr_of_mut!(args) as isize)) } {
            // EnumWindows can return FALSE without a last error on an empty desktop.
            assert_eq!(e.code().0, 0);
        }
        args.1
    }

    fn close(mut self) {
        for window in self.windows() {
            unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
        }
        eventually("child close", || self.0.try_wait().unwrap().is_some());
        assert!(self.0.wait().unwrap().success());
    }
}

impl Drop for ChildApp {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[test]
#[ignore = "requires the private desktop launcher"]
fn link() {
    let root = private();
    let work = root.join("Work");
    let mut w = Real::new(&root);
    w.save();
    let first = ChildApp::trellis(&work);
    w.save();
    let mut desk = w.state.desks[0].clone();
    assert_eq!(desk.windows.len(), 1);
    let What::Trellis(saved) = &mut desk.windows[0].what else { panic!("no window report") };
    assert_eq!(saved.tabs[0].folder, work);
    saved.tabs.push(TrellisTab { folder: work.clone(), selected: vec![work.join("notes.txt")], ..Default::default() });
    saved.active = 1;
    let frame = saved.frame;
    // The hand-edited desk must never cause a fallback launch of a program.
    desk.windows[0].path = None;
    w.state.desks[0] = desk.clone();
    w.send(Command::LayOut(desk.id, vec![0]));
    eventually("second window", || first.windows().len() == 2);
    sleep(Duration::from_millis(600));
    w.save();
    let restored = w.state.desks[0]
        .windows
        .iter()
        .find_map(|item| match &item.what {
            What::Trellis(report) if report.tabs.len() == 2 => Some(report),
            _ => None,
        })
        .unwrap();
    assert_eq!(restored.active, 1);
    assert_eq!(restored.tabs[1].selected, [work.join("notes.txt")]);
    assert_eq!(restored.frame, frame);
    println!("saved desk, two windows, two tabs, selection and frame OK");
    drop(w);
    sleep(Duration::from_millis(300));
    let mut w = Real::new(&root);
    w.save();
    sleep(Duration::from_millis(600));
    w.save();
    assert_eq!(w.state.desks[0].windows.iter().filter(|d| matches!(d.what, What::Trellis(_))).count(), 2);
    first.close();
    let next = ChildApp::trellis(&work);
    w.save();
    assert!(matches!(w.state.desks[0].windows[0].what, What::Trellis(_)));
    next.close();
    println!("either side reconnects");
    let name = env::var("TRELLIS_TEST_PIPE").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let old = LinkToWin::connect(&name, move |m| {
        let _ = tx.send(m);
    })
    .unwrap();
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        Some(tsuta_shell::workspace::link::ToTrellis::Hello { version: 1 })
    ));
    // An old client does not know how to answer TellWindows.
    w.save();
    assert!(w.state.desks[0].windows.is_empty());
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        Some(tsuta_shell::workspace::link::ToTrellis::TellWindows { .. })
    ));
    drop(old);
    println!("an unresponsive legacy peer leaves the desk usable");
}

fn ordinary(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path).unwrap().map(|e| e.unwrap().path()).collect()
}

#[test]
#[ignore = "requires the private desktop launcher"]
fn files() {
    downloads(false);
}

#[test]
#[ignore = "uses Recycle Bin on a disposable Windows runner only"]
fn recycled_undos() {
    assert_eq!(env::var("RUNNER_ENVIRONMENT").as_deref(), Ok("github-hosted"));
    transfers(true);
    downloads(true);
}

fn downloads(recycle: bool) {
    let root = private();
    let mut win = Real::new(&root);
    let from = root.join("win/Downloads/draft.txt");
    let into = root.join("Work/Papers");
    let other = root.join("Work");
    fs::write(&from, b"download").unwrap();
    let move_into = |dest: &Path| Command::MoveDownload { path: from.clone(), into: Some(dest.to_owned()) };
    for folder in [&into, &other, &into] {
        win.send(move_into(folder));
        win.wait("completed download", |w| !w.state.moments.deeds.is_empty());
        assert!(!from.exists());
        let found =
            ordinary(folder).into_iter().filter(|p| p.is_file() && fs::read(p).unwrap() == b"download").collect::<Vec<_>>();
        assert_eq!(found.len(), 1);
        win.undo();
        assert_eq!(fs::read(&from).unwrap(), b"download");
        assert!(!found[0].exists());
        fs::write(into.join("draft.txt"), b"old").unwrap();
    }
    assert_eq!(fs::read(into.join("draft.txt")).unwrap(), b"old");
    println!("three moves, two folders, name collision, three undos OK");
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(&from).unwrap();
    win.messages.clear();
    win.send(move_into(&into));
    win.wait("locked download failure", |w| !w.messages.is_empty());
    assert!(from.is_file() && win.state.moments.deeds.is_empty());
    drop(held);
    assert_eq!(ordinary(&into).len(), 1);
    println!("held download stayed put");
    let missing = other.join("gone.txt");
    fs::write(&missing, b"file").unwrap();
    win.send(Command::AddToDrawer(vec![missing.clone(), from.clone()]));
    win.wait("drawer", |w| w.state.drawer.len() == 2);
    fs::remove_file(missing).unwrap();
    for pack in [false, true] {
        win.messages.clear();
        let out = root.join(if pack { "packed" } else { "collected" });
        fs::create_dir(&out).unwrap();
        let count = win.state.moments.deeds.len();
        win.send(if pack { Command::Pack(Some(out.clone())) } else { Command::Collect(Some(out.clone())) });
        win.wait("gather with missing item", |w| w.state.moments.deeds.len() == count + 1);
        assert!(win.messages.iter().any(|s| s == tsuta_win::words::skipped_items()));
        let result = ordinary(&out);
        assert_eq!(result.len(), 1);
        let data = fs::read(&result[0]).unwrap();
        if pack {
            assert!(data.starts_with(b"PK"));
            fs::write(root.join("verify.zip"), &data).unwrap();
        } else {
            assert_eq!(data, b"download");
        }
        if recycle {
            win.undo();
            assert!(ordinary(&out).is_empty());
        }
        assert_eq!(fs::read(&from).unwrap(), b"download");
        println!("{} present file, warning and undo offered, executed={recycle}", if pack { "pack" } else { "collect" });
    }
}

#[test]
#[ignore = "requires the private desktop launcher and Trellis harness"]
fn transfers_with_trellis() {
    transfers(false);
}

fn transfers(recycle: bool) {
    let root = private();
    let mut w = Real::new(&root);
    w.save();
    let exe = env::var_os("LIVE_SIDE").unwrap();
    let mut side = ChildApp(Process::new(exe).arg("transfer").spawn().unwrap());
    w.wait("Ctrl+Shift+D", |w| w.state.drawer.len() == 2);
    assert!(w.state.drawer.iter().all(|t| t.paths[0].parent() == Some(&root.join("names"))));
    println!("Ctrl+Shift+D across the private pipe OK");
    w.wait("Trellis rename", |w| !w.state.moments.deeds.is_empty());
    assert!(matches!(w.state.moments.deeds[0].0, Id::Trellis(_)));
    assert!(root.join("names/sample 007.txt").is_file());
    w.undo();
    assert!(root.join("names/a.txt").is_file());
    println!("rename undo from Win over the pipe OK");
    w.wait("Trellis copy", |w| {
        w.state.moments.works.iter().any(|r| r.work.done > 0 && r.work.done < r.work.total && r.work.bytes_per_second > 0)
    });
    let id = w.state.moments.works[0].id;
    assert!(matches!(id, Id::Trellis(_)));
    println!("running rate {} B/s", w.state.moments.works[0].work.bytes_per_second);
    w.send(Command::HoldWork(id, true));
    w.wait("paused copy", |w| w.state.moments.work(id).is_some_and(|r| r.work.state == WorkState::Held));
    let progress = w.state.moments.work(id).unwrap().work.done;
    sleep(Duration::from_millis(350));
    w.engines.take(&mut w.state);
    let work = &w.state.moments.work(id).unwrap().work;
    assert_eq!((work.done, work.state), (progress, WorkState::Held));
    assert_eq!((work.total, work.bytes_per_second), (640 * 128 * 1024, 0));
    println!("held at {progress} of {}, rate {} B/s", work.total, work.bytes_per_second);
    w.send(Command::HoldWork(id, false));
    w.wait("continuing", |w| w.state.moments.work(id).is_some_and(|r| r.work.state == WorkState::Running));
    w.wait("copy completed", |w| !w.state.moments.deeds.is_empty());
    let copied = ordinary(&root.join("out"));
    assert_eq!(copied.len(), 640);
    let contents = vec![7; 128 * 1024];
    for path in copied {
        assert_eq!(fs::read(path).unwrap(), contents);
    }
    if recycle {
        w.undo();
        assert!(ordinary(&root.join("out")).is_empty());
        assert_eq!(ordinary(&root.join("source")).len(), 640);
        // The collect and pack cases follow in the same disposable home.
        w.send(Command::ClearDrawer);
        w.wait("cleared drawer", |w| w.state.drawer.is_empty());
    }
    println!("continued to completion, copy undo offered, executed={recycle}");
    fs::write(root.join("finish"), []).unwrap();
    eventually("harness exit", || side.0.try_wait().unwrap().is_some());
    assert!(side.0.wait().unwrap().success());
}

#[test]
#[ignore = "requires the private desktop launcher and Trellis harness"]
fn held_batch() {
    private();
    let exe = env::var_os("LIVE_SIDE").unwrap();
    assert!(Process::new(exe).arg("held").status().unwrap().success());
}
