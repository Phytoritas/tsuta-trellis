//! Run with paths to measure. Add --large to create and remove a 100k entry test folder.
use std::os::windows::ffi::OsStrExt;
use std::{
    env, fs,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use trellis_files::{Files, api::*};
use windows::{Win32::Storage::FileSystem::*, core::PCWSTR};

fn compare(path: &Path) {
    let pattern: Vec<_> = path
        .join("*")
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    for _ in 0..3 {
        let start = Instant::now();
        let count = fs::read_dir(path)
            .unwrap()
            .map(|v| {
                std::hint::black_box(v.unwrap().metadata().unwrap().len());
                1usize
            })
            .sum::<usize>();
        println!("read_dir with metadata {count} {:?}", start.elapsed());
        for flags in [FIND_FIRST_EX_FLAGS(0), FIND_FIRST_EX_LARGE_FETCH] {
            let mut item = WIN32_FIND_DATAW::default();
            let start = Instant::now();
            // The search handle is released before any assertion.
            let count = unsafe {
                let h = FindFirstFileExW(
                    PCWSTR(pattern.as_ptr()),
                    FindExInfoBasic,
                    (&raw mut item).cast(),
                    FindExSearchNameMatch,
                    None,
                    flags,
                )
                .unwrap();
                let mut n = 1;
                while FindNextFileW(h, &mut item).is_ok() {
                    n += 1;
                }
                FindClose(h).unwrap();
                n
            };
            println!("FindFirstFileExW {} {count} {:?}", flags.0, start.elapsed());
        }
    }
}

// All roots share one engine. Record delivery time in the sink, independent of
// the caller's scheduling or how long the other roots take to open.
fn measure(paths: &[std::path::PathBuf], include_drives: bool) {
    let (tx, rx) = mpsc::channel();
    let launched = Instant::now();
    let files = Files::start(move |e| {
        let _ = tx.send((e, Instant::now()));
    });
    let mut pending = std::collections::HashMap::new();
    for path in paths {
        let start = Instant::now();
        let id = files.open_folder(
            path,
            FolderView {
                show_hidden: true,
                ..Default::default()
            },
        );
        pending.insert(id, (path, start, start.elapsed(), None));
    }
    let mut drives = include_drives;
    let mut letters = false;
    let mut shown = std::collections::HashSet::new();
    while drives || !pending.is_empty() {
        let Ok((event, t)) = rx.recv_timeout(Duration::from_secs(30)) else {
            for (id, (path, _, call, _)) in pending {
                files.close_folder(id);
                println!("{} open={call:?} timed out", path.display());
            }
            if drives {
                println!("Drive metadata timed out");
            }
            break;
        };
        match event {
            FilesEvent::Folder { id, state } => {
                let Some((path, start, call, first)) = pending.get_mut(&id) else {
                    continue;
                };
                match state {
                    FolderState::Listing(v) => {
                        first.get_or_insert(t - *start);
                        if !v.complete {
                            continue;
                        }
                        println!(
                            "{} open={call:?} first={:?} complete={:?} items={}",
                            path.display(),
                            first.unwrap(),
                            t - *start,
                            v.entries.len()
                        );
                    }
                    FolderState::Failed(error) => {
                        println!("{} open={call:?} {error:?}", path.display())
                    }
                }
                files.close_folder(id);
                pending.remove(&id);
            }
            FilesEvent::Drives(all) if drives => {
                if !letters {
                    println!(
                        "letters {:?} {:?}",
                        all.iter().map(|d| d.letter).collect::<Vec<_>>(),
                        t - launched
                    );
                    letters = true;
                }
                for drive in all.iter().filter(|d| d.ready) {
                    if shown.insert(drive.letter) {
                        println!(
                            "{} {:?} target={} {:?}",
                            drive.letter,
                            drive.kind,
                            drive.target.is_some(),
                            t - launched
                        );
                    }
                }
                drives = shown.len() != all.len();
            }
            _ => {}
        }
    }
}

fn large() {
    let parent = env::temp_dir().canonicalize().unwrap();
    let path = parent.join(format!(
        "trellis-measure-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    println!("Preparing {}", path.display());
    for i in 0..100_000 {
        fs::File::create_new(path.join(format!("실험_{i}.txt"))).unwrap();
    }
    compare(&path);
    for _ in 0..3 {
        measure(std::slice::from_ref(&path), false);
    }
    assert!(
        parent.is_absolute()
            && path.parent() == Some(parent.as_path())
            && path.canonicalize().unwrap() == path
    );
    fs::remove_dir_all(&path).unwrap();
}
fn cpu() -> Duration {
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let (mut start, mut end, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
        .unwrap();
    }
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}

fn idle() {
    let parent = env::temp_dir().canonicalize().unwrap();
    let path = parent.join(format!(
        "trellis-idle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    let (tx, rx) = mpsc::channel();
    let files = Files::start(move |event| {
        if let FilesEvent::Folder { id, state } = event {
            let _ = tx.send((id, state));
        }
    });
    for i in 0..20 {
        let p = path.join(i.to_string());
        fs::create_dir(&p).unwrap();
        let opened = files.open_folder(&p, FolderView::default());
        let (id, state) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(id, opened);
        assert!(matches!(state,FolderState::Listing(v) if v.complete));
    }
    std::thread::sleep(Duration::from_secs(1));
    let start = Instant::now();
    let before = cpu();
    std::thread::sleep(Duration::from_secs(10));
    let used = cpu() - before;
    println!(
        "20 local folders, wall={:?} process cpu={used:?} extra listings={}",
        start.elapsed(),
        rx.try_iter().count()
    );
    files.release_below(&path);
    drop(files);
    assert!(
        parent.is_absolute()
            && path.parent() == Some(parent.as_path())
            && path.canonicalize().unwrap() == path
    );
    fs::remove_dir_all(&path).unwrap();
}
fn main() {
    let mut roots = Vec::<std::path::PathBuf>::new();
    let mut drives = false;
    let mut stress = false;
    let mut inspect = false;
    for p in env::args_os().skip(1) {
        if p == "--compare" {
            inspect = true;
        } else if p == "--idle" {
            idle();
        } else if p == "--drives" {
            drives = true;
        } else if p == "--large" {
            stress = true;
        } else {
            roots.push(p.into());
        }
    }
    if inspect {
        for root in &roots {
            compare(root);
        }
    }
    if !roots.is_empty() || drives {
        measure(&roots, drives);
    }
    if stress {
        large();
    }
}
