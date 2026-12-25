//! 5,000 files of all sizes, about 160 MB together, into a ZIP archive and out again, next to tar.exe and
//! Compress-Archive of Windows. `--own` leaves these out, and a number sets how many warm runs there are.
//!
//! Cold means a new copy of the folder that no program has read, whose contents are on the drive and no longer
//! in memory. Warm means that the same folder is packed again.
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
use trellis_actions::{
    Actions,
    api::{ActionEvent, ActionState, Gather, Request},
};

mod sample;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let name = self.0.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("trellis-measure-"));
        for _ in 0..20 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn run(request: Request) -> (Duration, PathBuf) {
    let (tx, rx) = mpsc::channel();
    let actions = Actions::start(
        move |event| {
            let _ = tx.send(event);
        },
        |_| {},
        None,
    );
    let now = Instant::now();
    let id = actions.run(request);
    loop {
        if let ActionEvent::Status(status) = rx.recv_timeout(Duration::from_secs(300)).unwrap()
            && status.id == id
            && status.state == ActionState::Finished
        {
            let took = now.elapsed();
            assert_eq!(status.failures, Vec::new());
            return (took, status.results[0].clone());
        }
    }
}

fn own(source: &Path, archive: &Path) -> Duration {
    let (took, path) = run(Request::Pack {
        sources: vec![source.to_owned()],
        archive: archive.to_owned(),
    });
    assert_eq!(path, archive);
    took
}

fn tar(source: &Path, archive: &Path) -> Duration {
    let now = Instant::now();
    let answer = Command::new(r"C:\Windows\System32\tar.exe")
        .args(["-a", "-c", "-f"])
        .arg(archive)
        .arg("-C")
        .arg(source.parent().unwrap())
        .arg(source.file_name().unwrap())
        .output()
        .unwrap();
    let took = now.elapsed();
    assert!(answer.status.success(), "{:?}", answer.stderr);
    took
}

fn compress_archive(source: &Path, archive: &Path) -> Duration {
    // Measured inside PowerShell, without its start.
    let script = "$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; Import-Module Microsoft.PowerShell.Archive; $w=[Diagnostics.Stopwatch]::StartNew(); Compress-Archive -LiteralPath $env:PACK_FROM -DestinationPath $env:PACK_TO; $w.ElapsedMilliseconds";
    let answer = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("PACK_FROM", source)
        .env("PACK_TO", archive)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&answer.stdout);
    Duration::from_millis(text.trim().parse().expect("Compress-Archive failed"))
}

fn files(folder: &Path, into: &mut Vec<PathBuf>) {
    for item in fs::read_dir(folder).unwrap() {
        let item = item.unwrap();
        if item.file_type().unwrap().is_dir() {
            files(&item.path(), into);
        } else {
            into.push(item.path());
        }
    }
}

/// Windows drops the contents from memory when a file is opened without buffering.
fn cool(folder: &Path) {
    const NO_BUFFERING: u32 = 0x2000_0000;
    let mut all = Vec::new();
    files(folder, &mut all);
    for path in &all {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.sync_all().unwrap();
        drop(file);
        let _ = fs::OpenOptions::new()
            .read(true)
            .custom_flags(NO_BUFFERING)
            .open(path);
    }
}

fn same(a: &Path, b: &Path) {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    files(a, &mut left);
    files(b, &mut right);
    assert_eq!(left.len(), right.len());
    for (one, two) in left.iter().zip(&right) {
        assert_eq!(one.strip_prefix(a).unwrap(), two.strip_prefix(b).unwrap());
        assert_eq!(fs::read(one).unwrap(), fs::read(two).unwrap());
        assert_eq!(
            fs::metadata(one).unwrap().modified().unwrap(),
            fs::metadata(two).unwrap().modified().unwrap()
        );
    }
}

type Method = fn(&Path, &Path) -> Duration;

fn main() {
    let alone = std::env::args().any(|arg| arg == "--own");
    let runs = std::env::args()
        .skip(1)
        .find_map(|arg| arg.parse::<usize>().ok())
        .unwrap_or(5);
    let path = std::env::temp_dir().join(format!("trellis-measure-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let mut methods = vec![("tsuta-trellis", own as Method, runs)];
    if !alone {
        methods.push(("tar.exe", tar, runs.min(3)));
        methods.push(("Compress-Archive", compress_archive, runs.min(2)));
    }
    for (name, pack, runs) in methods {
        let source = temp.0.join(name).join("관찰 기록");
        fs::create_dir_all(&source).unwrap();
        let bytes = sample::fill(&source, 5000);
        cool(&source);
        let mut size = 0;
        let mut warm = Vec::new();
        for trial in 0..=runs {
            let archive = temp.0.join(format!("{name}-{trial}.zip"));
            std::thread::sleep(Duration::from_millis(400));
            let took = pack(&source, &archive).as_secs_f64();
            size = fs::metadata(&archive).unwrap().len();
            if trial == 0 {
                println!("{name}: {bytes} bytes, cold {took:.3} s");
            } else {
                warm.push(took);
            }
            if trial < runs {
                fs::remove_file(&archive).unwrap();
            }
        }
        warm.sort_by(f64::total_cmp);
        let times = warm.iter().map(|t| format!("{t:.3}"));
        println!(
            "{name}: {size} bytes packed, warm {} s, median {:.3} s",
            times.collect::<Vec<_>>().join(" "),
            warm[warm.len() / 2]
        );
        if name != "tsuta-trellis" {
            continue;
        }
        let archive = temp.0.join(format!("{name}-{runs}.zip"));
        for trial in 1..=3 {
            let into = temp.0.join(format!("out-{trial}"));
            fs::create_dir(&into).unwrap();
            let (took, folder) = run(Request::Unpack {
                archive: archive.clone(),
                into: into.clone(),
                gather: Gather::Several,
            });
            println!("{name}: unpacked in {:.3} s", took.as_secs_f64());
            same(&source, &folder);
        }
        if !alone {
            let into = temp.0.join("out-tar");
            fs::create_dir(&into).unwrap();
            let now = Instant::now();
            let answer = Command::new(r"C:\Windows\System32\tar.exe")
                .arg("-xf")
                .arg(&archive)
                .arg("-C")
                .arg(&into)
                .output()
                .unwrap();
            println!(
                "tar.exe: unpacked the same in {:.3} s",
                now.elapsed().as_secs_f64()
            );
            assert!(answer.status.success(), "{:?}", answer.stderr);
            let mut out = Vec::new();
            files(&into, &mut out);
            assert_eq!(out.len(), 5000);
        }
    }
}
