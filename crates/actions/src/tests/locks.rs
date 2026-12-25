//! A second process of this test program holds files and has a window outside the screen.
use super::*;
use crate::locks::*;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
};
use windows::{
    Win32::UI::WindowsAndMessaging::*,
    core::{HSTRING, w},
};

const FILE: &str = "TSUTA_TEST_HOLD_FILE";
const FOLDER: &str = "TSUTA_TEST_HOLD_FOLDER";
const WINDOW: &str = "TSUTA_TEST_WINDOW";

/// Does nothing unless another test starts this program with a file to hold.
#[test]
fn child() {
    let file = std::env::var_os(FILE).map(|path| {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap()
    });
    if let Some(folder) = std::env::var_os(FOLDER) {
        std::env::set_current_dir(folder).unwrap();
    } else if file.is_none() {
        return;
    }
    // The other side closes this pipe when it is done.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(0);
    });
    let Ok(title) = std::env::var(WINDOW) else {
        println!("holding");
        std::thread::park();
        return;
    };
    let window = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("STATIC"),
            &HSTRING::from(&title),
            WS_POPUP,
            -30000,
            -30000,
            10,
            10,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    println!("holding");
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        if message.message == WM_CLOSE && title.contains("stubborn") {
            continue;
        }
        unsafe { DispatchMessageW(&message) };
        if !unsafe { IsWindow(Some(window)) }.as_bool() {
            break;
        }
    }
    drop(file);
    // The process stays, so only the file tells that it is free.
    std::thread::park();
}

struct Other(Child);
impl Other {
    fn start(settings: &[(&str, &std::ffi::OsStr)]) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::locks::child", "--nocapture"])
            .envs(settings.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|line| line.unwrap().contains("holding")));
        // Reading on keeps the pipe open.
        std::thread::spawn(move || lines.count());
        Self(child)
    }
    fn end(&mut self) {
        drop(self.0.stdin.take());
        self.0.wait().unwrap();
    }
}
impl Drop for Other {
    fn drop(&mut self) {
        self.end();
    }
}

fn only(paths: &[PathBuf], other: &Other) -> Holder {
    let mut found = holders(paths).unwrap();
    found.retain(|holder| holder.process == other.0.id());
    assert_eq!(found.len(), 1);
    found.remove(0)
}

#[test]
fn the_holder_is_named_and_closes_its_window_when_asked() {
    let tmp = Temp::new();
    let file = tmp.0.join("관찰 일지.txt");
    fs::write(&file, b"x").unwrap();
    let paths = vec![file.clone()];
    assert_eq!(holders(&paths).unwrap(), []);
    let title = "관찰 일지.txt - test";
    let other = Other::start(&[(FILE, file.as_os_str()), (WINDOW, title.as_ref())]);
    let holder = only(&paths, &other);
    assert!(holder.sure && !holder.own && !holder.name.is_empty());
    assert_eq!(holder.window().unwrap().title, title);
    let program = holder.program.clone().unwrap();
    assert_eq!(
        program.canonicalize().unwrap(),
        std::env::current_exe().unwrap().canonicalize().unwrap()
    );
    // The same through the folder around it, and on a thread of its own.
    let (tx, rx) = mpsc::channel();
    find(vec![tmp.0.clone()], move |found| tx.send(found).unwrap());
    let found = rx.recv_timeout(Duration::from_secs(20)).unwrap().unwrap();
    assert!(found.iter().any(|one| one.process == holder.process));

    let (tx, rx) = mpsc::channel();
    let waiting = close_and_wait(
        paths.clone(),
        holder.clone(),
        Duration::from_secs(20),
        move |release| tx.send(release).unwrap(),
    );
    assert!(waiting.is_some());
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(25)).unwrap(),
        Release::Free
    );
    fs::remove_file(&file).unwrap();
    // The window is gone, and no other one is closed in its place.
    let window = holder.window().unwrap();
    assert_eq!(ask_to_close(&holder, window), Err(Release::NoWindow));
    let stranger = Holder {
        started: holder.started + 1,
        ..holder.clone()
    };
    assert_eq!(ask_to_close(&stranger, window), Err(Release::NoWindow));
}

#[test]
fn a_program_that_keeps_the_file_is_left_alone() {
    let tmp = Temp::new();
    let file = tmp.0.join("kept.txt");
    fs::write(&file, b"x").unwrap();
    let paths = vec![file.clone()];
    let mut other = Other::start(&[(FILE, file.as_os_str()), (WINDOW, "stubborn".as_ref())]);
    let holder = only(&paths, &other);
    // The title does not name the file, and the only window is still the one that is meant.
    assert!(!holder.sure && holder.window().is_some());
    let (tx, rx) = mpsc::channel();
    let answer = tx.clone();
    let waiting = close_and_wait(
        paths.clone(),
        holder.clone(),
        Duration::from_millis(600),
        move |release| answer.send(release).unwrap(),
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10)).unwrap(),
        Release::Held
    );
    drop(waiting);
    assert!(other.0.try_wait().unwrap().is_none());

    // Nobody hears from a wait that was given up.
    let answer = tx.clone();
    let given_up = wait_until_free(
        paths.clone(),
        vec![holder.clone()],
        Duration::from_secs(60),
        move |release| answer.send(release).unwrap(),
    );
    drop(given_up);
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());

    // The end of the program ends the wait.
    let answer = tx.clone();
    let waiting = wait_until_free(
        paths,
        vec![holder],
        Duration::from_secs(60),
        move |release| answer.send(release).unwrap(),
    );
    other.end();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(20)).unwrap(),
        Release::Free
    );
    drop(waiting);
}

#[test]
fn a_program_that_stands_in_a_folder_is_found() {
    let tmp = Temp::new();
    let folder = dir(tmp.0.join("folder"));
    let other = Other::start(&[(FOLDER, folder.as_os_str())]);
    let holder = only(std::slice::from_ref(&folder), &other);
    assert!(holder.windows.is_empty() && holder.window().is_none());
    let (tx, rx) = mpsc::channel();
    let none = close_and_wait(
        vec![folder],
        holder,
        Duration::from_secs(1),
        move |release| tx.send(release).unwrap(),
    );
    assert!(none.is_none());
    assert_eq!(rx.recv().unwrap(), Release::NoWindow);
}
