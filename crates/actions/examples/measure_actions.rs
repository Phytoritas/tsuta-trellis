//! Local folder copies by default, --loose for selected files, --move for C: to D:,
//! --mixed for 5,000 files of all sizes in 50 folders, about 160 MB together, --rename for 5,000 new names
//! at once, their undo, and the question who holds a file.
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
use trellis_actions::{
    Actions,
    api::{ActionEvent, ActionState, NewName, Request},
};

mod sample;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let name = self.0.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("trellis-measure-"));
        let abs = self.0.canonicalize().unwrap();
        assert_eq!(abs.file_name(), self.0.file_name());
        let parent = abs.parent().unwrap();
        assert!(
            parent == std::env::temp_dir().canonicalize().unwrap()
                || parent == Path::new("D:\\").canonicalize().unwrap()
        );
        fs::remove_dir_all(&abs).unwrap();
    }
}

fn robot(source: &Path, target: &Path, moving: bool) -> Duration {
    robocopy(source, target, moving, false)
}

fn robocopy(source: &Path, target: &Path, moving: bool, loose: bool) -> Duration {
    let now = Instant::now();
    let result = Command::new("robocopy.exe")
        .arg(source)
        .arg(target)
        .args(moving.then_some(if loose { "/MOV" } else { "/MOVE" }))
        .args(loose.then_some("/MT:1"))
        .args([
            "/E",
            "/COPY:DAT",
            "/DCOPY:DAT",
            "/R:0",
            "/W:0",
            "/NDL",
            "/NFL",
            "/NP",
        ])
        .output()
        .unwrap();
    let elapsed = now.elapsed();
    assert_eq!(
        result.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    elapsed
}

fn engine(source: &Path, target: &Path, moving: bool) -> Duration {
    run(vec![source.to_owned()], target.parent().unwrap(), moving)
}

fn run(sources: Vec<PathBuf>, into: &Path, moving: bool) -> Duration {
    let expected = sources
        .iter()
        .map(|p| into.join(p.file_name().unwrap()))
        .collect::<Vec<_>>();
    let (tx, rx) = mpsc::channel();
    let actions = Actions::start(
        move |event| {
            let _ = tx.send(event);
        },
        |_| {},
        None,
    );
    let into = into.to_owned();
    let request = if moving {
        Request::Move { sources, into }
    } else {
        Request::Copy { sources, into }
    };
    let now = Instant::now();
    let id = actions.run(request);
    loop {
        if let ActionEvent::Status(status) = rx.recv_timeout(Duration::from_secs(300)).unwrap()
            && status.id == id
        {
            assert!(!matches!(
                status.state,
                ActionState::Asking(_) | ActionState::Cancelled
            ));
            if status.state == ActionState::Finished {
                let elapsed = now.elapsed();
                assert_eq!(status.failures, Vec::new());
                assert_eq!(status.results, expected);
                assert_eq!(status.bytes_done, status.bytes_total);
                assert_eq!(status.items_done, status.items_total);
                return elapsed;
            }
        }
    }
}
struct Shutdown;
impl Drop for Shutdown {
    fn drop(&mut self) {
        trellis_actions::wait_for_shell();
    }
}

fn main() {
    let _shutdown = Shutdown;
    if std::env::args().nth(1).as_deref() == Some("--loose") {
        return loose();
    }
    if std::env::args().nth(1).as_deref() == Some("--move") {
        return moves();
    }
    if std::env::args().nth(1).as_deref() == Some("--rename") {
        return renames();
    }
    if std::env::args().nth(1).as_deref() == Some("--mixed") {
        return mixed();
    }
    let path = std::env::temp_dir().join(format!("trellis-measure-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let block = vec![0x53; 1024 * 1024];
    let flush_source = std::env::args().any(|arg| arg == "--flush-source");
    let repeat = std::env::args().any(|arg| arg == "--repeat");
    let repeat_large = std::env::args().any(|arg| arg == "--repeat-large");
    for (label, count, bytes) in [
        ("1GiB", 1, 1024 * 1024 * 1024usize),
        ("4KiBx5000", 5000, 4096),
    ] {
        if repeat_large && count > 1 {
            continue;
        }
        let source = temp.0.join(label);
        fs::create_dir(&source).unwrap();
        for number in 0..count {
            let mut file = fs::File::create_new(source.join(format!("{number:04}.dat"))).unwrap();
            for _ in 0..bytes.div_ceil(block.len()) {
                file.write_all(&block[..bytes.min(block.len())]).unwrap()
            }
            if flush_source {
                file.sync_all().unwrap()
            }
        }
        let mut methods = [
            (
                "tsuta-trellis",
                engine as fn(&Path, &Path, bool) -> Duration,
            ),
            ("robocopy", robot),
        ];
        for trial in 1..=if repeat_large {
            4
        } else if repeat {
            3
        } else {
            1
        } {
            for (name, run) in methods {
                let parent = temp.0.join(format!("{trial}-{name}-{label}"));
                fs::create_dir(&parent).unwrap();
                let target = parent.join(label);
                let elapsed = run(&source, &target, false);
                let mut total = 0;
                for file in fs::read_dir(&target).unwrap() {
                    assert_eq!(file.unwrap().metadata().unwrap().len(), bytes as u64);
                    total += 1;
                }
                assert_eq!(total, count);
                println!(
                    "trial {trial} {name} {label}: {:.3} s",
                    elapsed.as_secs_f64()
                );
            }
            methods.reverse();
        }
    }
}
fn tally(path: &Path) -> (u64, u64) {
    fs::read_dir(path)
        .unwrap()
        .map(|item| {
            let item = item.unwrap();
            if item.file_type().unwrap().is_dir() {
                tally(&item.path())
            } else {
                (1, item.metadata().unwrap().len())
            }
        })
        .fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1))
}

fn mixed() {
    let trials: usize = std::env::args()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .unwrap_or(5);
    let path = std::env::temp_dir().join(format!("trellis-measure-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let source = temp.0.join("mixed");
    fs::create_dir(&source).unwrap();
    let bytes = sample::fill(&source, 5000);
    println!("5000 files, {bytes} bytes");
    let mut methods = [
        (
            "tsuta-trellis",
            engine as fn(&Path, &Path, bool) -> Duration,
        ),
        ("robocopy", robot),
    ];
    for trial in 1..=trials {
        for (name, run) in methods {
            let parent = temp.0.join(format!("{trial}-{name}"));
            fs::create_dir(&parent).unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let target = parent.join("mixed");
            let elapsed = run(&source, &target, false);
            println!("trial {trial} {name}: {:.3} s", elapsed.as_secs_f64());
            assert_eq!(tally(&target), (5000, bytes));
            fs::remove_dir_all(&parent).unwrap();
        }
        methods.reverse();
    }
}

fn renames() {
    let path = std::env::temp_dir().join(format!("trellis-measure-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let name = |number: usize| format!("{:04}.txt", number % 5000);
    for number in 0..5000 {
        fs::write(temp.0.join(name(number)), number.to_string()).unwrap();
    }
    let (tx, rx) = mpsc::channel();
    let actions = Actions::start(
        move |event| {
            let _ = tx.send(event);
        },
        |_| {},
        None,
    );
    let wait = |id| loop {
        if let ActionEvent::Status(status) = rx.recv_timeout(Duration::from_secs(300)).unwrap()
            && status.id == id
            && status.state == ActionState::Finished
        {
            assert_eq!(status.failures, Vec::new());
            return;
        }
    };
    let first = temp.0.join(name(0));
    for trial in 1..=5 {
        // Every name is taken by the next file, the hardest case.
        let items = (0..5000).map(|number| NewName {
            path: temp.0.join(name(number)),
            name: name(number + 1).into(),
        });
        let request = Request::RenameMany {
            items: items.collect(),
        };
        let now = Instant::now();
        let id = actions.run(request);
        wait(id);
        let renamed = now.elapsed().as_secs_f64();
        assert_eq!(fs::read_to_string(&first).unwrap(), "4999");
        let now = Instant::now();
        wait(actions.undo_record(id).unwrap());
        let undone = now.elapsed().as_secs_f64();
        assert_eq!(fs::read_to_string(&first).unwrap(), "0");
        let held = fs::File::open(&first).unwrap();
        let now = Instant::now();
        let holders = trellis_actions::locks::holders(std::slice::from_ref(&first)).unwrap();
        let asked = now.elapsed().as_secs_f64();
        assert!(holders.iter().any(|holder| holder.own));
        drop(held);
        println!("trial {trial} rename {renamed:.3} s, undo {undone:.3} s, holder {asked:.3} s");
    }
}

fn moves() {
    let count: usize = std::env::args()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .unwrap_or(5000);
    let name = format!("trellis-measure-{}", std::process::id());
    let near = std::env::temp_dir().join(&name);
    let far = Path::new("D:\\").join(&name);
    fs::create_dir(&near).unwrap();
    let near = Temp(near);
    fs::create_dir(&far).unwrap();
    let far = Temp(far);
    let block = vec![0x53u8; 4096];
    for trial in 1..=3 {
        let mut methods = [
            (0, "trellis move"),
            (1, "robocopy move"),
            (2, "trellis copy"),
        ];
        methods.rotate_left(trial - 1);
        for (kind, label) in methods {
            let source = near.0.join(format!("{trial}-{kind}"));
            fs::create_dir(&source).unwrap();
            for number in 0..count {
                fs::write(source.join(format!("{number:05}.dat")), &block).unwrap();
            }
            std::thread::sleep(Duration::from_millis(1500));
            let target = far.0.join(source.file_name().unwrap());
            let took = match kind {
                0 => engine(&source, &target, true),
                1 => robot(&source, &target, true),
                _ => engine(&source, &target, false),
            };
            assert_eq!(fs::read_dir(&target).unwrap().count(), count);
            for number in 0..count {
                assert_eq!(
                    fs::metadata(target.join(format!("{number:05}.dat")))
                        .unwrap()
                        .len(),
                    block.len() as u64
                );
            }
            if kind != 2 {
                assert!(!source.exists() || fs::read_dir(&source).unwrap().count() == 0);
            }
            println!(
                "trial {trial} {label} {count} files: {:.2} s",
                took.as_secs_f64()
            );
        }
    }
}

fn loose() {
    let count: usize = std::env::args()
        .nth(2)
        .and_then(|n| n.parse().ok())
        .unwrap_or(5000);
    let path = std::env::temp_dir().join(format!("trellis-measure-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temp = Temp(path);
    let mut source = temp.0.join("source");
    fs::create_dir(&source).unwrap();
    let mut state = 0xd15e_a5e5_abad_1deau64;
    let files = (0..count)
        .map(|index| {
            let name = format!("{index:05}.dat");
            let mut block = vec![0u8; 4096];
            for word in block.as_chunks_mut::<8>().0 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *word = state.to_le_bytes();
            }
            fs::write(source.join(&name), &block).unwrap();
            (name, block)
        })
        .collect::<Vec<_>>();
    for moving in [false, true] {
        let label = if moving { "move" } else { "copy" };
        let mut order = [true, false];
        for trial in 1..=3 {
            for app in order {
                let method = if app { "tsuta-trellis" } else { "robocopy" };
                let target = temp.0.join(format!("{label}-{method}-{trial}"));
                fs::create_dir(&target).unwrap();
                std::thread::sleep(Duration::from_millis(600));
                let took = if app {
                    run(
                        files.iter().map(|(name, _)| source.join(name)).collect(),
                        &target,
                        moving,
                    )
                } else {
                    robocopy(&source, &target, moving, true)
                };
                println!(
                    "trial {trial} {method} {label} {count} files: {:.3} s",
                    took.as_secs_f64()
                );
                assert_eq!(fs::read_dir(&target).unwrap().count(), count);
                for (name, data) in &files {
                    assert_eq!(fs::read(target.join(name)).unwrap(), *data);
                }
                if moving {
                    assert_eq!(fs::read_dir(&source).unwrap().count(), 0);
                    source = target;
                }
            }
            order.reverse();
        }
    }
}
