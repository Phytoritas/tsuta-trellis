//! The path of the day, a record of which window was in front and when. It never starts by itself, stays on this
//! machine, and every day is deleted after thirty days.

mod clock;
mod spans;

pub use clock::Date;
pub use spans::{Span, Used, stretches, used};

use crate::pump::{Ear, Listener, Pump, WM_SEEN, Watch};
use crate::windows::{Program, title};
use crate::{Event, Sink, Trouble, WindowId};
use clock::now;
use spans::Recorder;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

const KEPT_DAYS: i64 = 30;
/// Without mouse and keyboard for so long the user is away.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// While away, a look every minute is enough to notice the return.
const RETURN: Duration = Duration::from_secs(60);
const TITLE_PAUSE: u32 = 1_000;

const CHECK: usize = 1;
const TITLE: usize = 2;

/// Words by which browsers mark a private window.
const PRIVATE: [&str; 5] = [
    "inprivate",
    "incognito",
    "시크릿",
    "private browsing",
    "사생활 보호",
];

#[derive(Clone, Debug, Default)]
pub struct DayOptions {
    /// File names or whole paths of programs that are never recorded.
    pub without_programs: Vec<String>,
    /// Windows with one of these words in the title are never recorded.
    pub without_words: Vec<String>,
}

impl DayOptions {
    fn allows(&self, program: &str, title: &str) -> bool {
        let (program, title) = (program.to_lowercase(), title.to_lowercase());
        let file = program.rsplit('\\').next().unwrap_or_default();
        let is_named = |name: &String| {
            let name = name.to_lowercase();
            name == program || name == file || file.strip_suffix(".exe") == Some(&name)
        };
        let holds = |word: &str| !word.is_empty() && title.contains(word);
        !self.without_programs.iter().any(is_named)
            && !PRIVATE.iter().any(|word| holds(word))
            && !self
                .without_words
                .iter()
                .any(|word| holds(&word.to_lowercase()))
    }
}

pub struct Day {
    pump: Pump<Keeper>,
}

impl Day {
    pub(crate) fn start(
        options: DayOptions,
        home: &Path,
        sink: Sink,
        trouble: Trouble,
    ) -> std::io::Result<Day> {
        let folder = folder(home);
        let make = move |window| Keeper::new(window, folder, options, sink);
        Pump::start("day", Ear::Broadcasts, make, trouble).map(|pump| Day { pump })
    }

    pub fn set_options(&self, options: DayOptions) {
        self.pump.run(move |keeper| {
            keeper.options = options;
            keeper.look();
        });
    }
}

fn folder(home: &Path) -> PathBuf {
    home.join("days")
}

fn file(folder: &Path, date: Date) -> PathBuf {
    folder.join(format!("{date}.jsonl"))
}

/// Everything recorded on this day, in order. Reads a file, so it belongs on a worker.
pub fn read(home: &Path, date: Date) -> Vec<Span> {
    let text = std::fs::read_to_string(file(&folder(home), date)).unwrap_or_default();
    // The last line may be incomplete after a sudden end.
    spans::tidied(
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect(),
    )
}

/// The days with a record, oldest first.
pub fn days(home: &Path) -> Vec<Date> {
    days_in(&folder(home))
}

fn days_in(folder: &Path) -> Vec<Date> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let name = |file: std::fs::DirEntry| file.file_name().into_string().ok();
    let mut days: Vec<Date> = files
        .filter_map(name)
        .filter_map(|name| Date::parse(name.strip_suffix(".jsonl")?))
        .collect();
    days.sort();
    days
}

pub fn forget_day(home: &Path, date: Date) -> std::io::Result<()> {
    std::fs::remove_file(file(&folder(home), date))
}

pub fn forget_all(home: &Path) -> std::io::Result<()> {
    days(home)
        .into_iter()
        .try_for_each(|date| forget_day(home, date))
}

fn forget_old(folder: &Path, today: Date) {
    for date in days_in(folder)
        .into_iter()
        .filter(|date| today.number() - date.number() >= KEPT_DAYS)
    {
        let _ = std::fs::remove_file(file(folder, date));
    }
}

fn write(folder: &Path, spans: &[Span]) -> std::io::Result<()> {
    for span in spans {
        let mut line = serde_json::to_vec(span)?;
        line.push(b'\n');
        std::fs::create_dir_all(folder)?;
        let path = file(folder, Date::of(span.from));
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(&line)?;
    }
    Ok(())
}

struct Keeper {
    window: HWND,
    folder: PathBuf,
    options: DayOptions,
    sink: Sink,
    shell_hook: u32,
    recorder: Recorder,
    away: bool,
    locked: bool,
    /// A new title is looked at only once a second, however often it changes.
    title_waits: bool,
    front: HWND,
    programs: HashMap<WindowId, String>,
    today: Date,
    _watch: Watch,
}

impl Keeper {
    fn new(window: HWND, folder: PathBuf, options: DayOptions, sink: Sink) -> Result<Keeper> {
        let shell_hook = unsafe {
            RegisterShellHookWindow(window).ok()?;
            WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION)?;
            RegisterWindowMessageW(w!("SHELLHOOK"))
        };
        let today = Date::today();
        forget_old(&folder, today);
        let front = (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND);
        let mut keeper = Keeper {
            window,
            folder,
            options,
            sink,
            shell_hook,
            recorder: Recorder::default(),
            away: false,
            locked: false,
            title_waits: false,
            front: HWND::default(),
            programs: HashMap::new(),
            today,
            _watch: Watch::new(window, 0, &[front]),
        };
        keeper.look();
        keeper.check_after(IDLE);
        Ok(keeper)
    }

    fn check_after(&self, pause: Duration) {
        unsafe { SetTimer(Some(self.window), CHECK, pause.as_millis() as u32, None) };
    }

    fn keep(&mut self, spans: Vec<Span>) {
        if spans.is_empty() {
            return;
        }
        let _ = write(&self.folder, &spans);
        for span in spans {
            (self.sink)(Event::Day(span));
        }
        let today = Date::today();
        if today != self.today {
            self.today = today;
            forget_old(&self.folder, today);
        }
    }

    fn look(&mut self) {
        if self.away || self.locked {
            return;
        }
        self.front = unsafe { GetForegroundWindow() };
        let work = self.work_in_front();
        let finished = self.recorder.front(now(), work);
        self.keep(finished);
    }

    fn work_in_front(&mut self) -> Option<(String, String)> {
        if self.front.is_invalid() {
            return None;
        }
        // A question of the program belongs to the document behind it.
        let main = unsafe { GetAncestor(self.front, GA_ROOTOWNER) };
        let window = if main.is_invalid() { self.front } else { main };
        if self.programs.len() > 64 {
            self.programs
                .retain(|window, _| unsafe { IsWindow(Some(window.handle())) }.as_bool());
        }
        let program = self.programs.entry(window.into()).or_insert_with(|| {
            let program = Program::of(window);
            program
                .path
                .map_or(program.key, |path| path.display().to_string())
        });
        let title = calm(&title(window)).to_owned();
        (!title.is_empty() && self.options.allows(program, &title))
            .then(|| (program.clone(), title))
    }

    fn stop(&mut self, at: u64) {
        let finished = self.recorder.stop(at);
        self.keep(finished);
    }

    /// Notices that the user went away or came back.
    fn check(&mut self) {
        let idle = idle();
        if self.away {
            if idle < RETURN {
                self.away = false;
                self.look();
            }
        } else if idle >= IDLE {
            self.stop(now().saturating_sub(idle.as_secs()));
            self.away = true;
        } else {
            let finished = self.recorder.save_point(now());
            self.keep(finished);
        }
        // While away one look a minute, otherwise when the pause could be long enough at the earliest.
        self.check_after(if self.away {
            RETURN
        } else {
            IDLE.saturating_sub(idle).max(Duration::from_secs(1))
        });
    }
}

impl Listener for Keeper {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_SEEN => {
                self.away = self.away && idle() >= RETURN;
                self.look();
            }
            WM_TIMER if wparam.0 == CHECK => self.check(),
            WM_TIMER => {
                let _ = unsafe { KillTimer(Some(window), wparam.0) };
                self.title_waits = false;
                self.look();
            }
            WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_LOCK => {
                self.stop(now());
                self.locked = true;
            }
            WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_UNLOCK => {
                self.locked = false;
                self.away = false;
                self.look();
            }
            WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMSUSPEND => self.stop(now()),
            WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC => self.look(),
            WM_ENDSESSION if wparam.0 != 0 => self.stop(now()),
            message if message == self.shell_hook => {
                let is_title =
                    wparam.0 as u32 == HSHELL_REDRAW && lparam.0 == self.front.0 as isize;
                if is_title && !self.away && !self.title_waits {
                    self.title_waits = true;
                    unsafe { SetTimer(Some(window), TITLE, TITLE_PAUSE, None) };
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.stop(now());
        unsafe {
            let _ = DeregisterShellHookWindow(self.window);
            let _ = WTSUnRegisterSessionNotification(self.window);
        }
    }
}

fn idle() -> Duration {
    let mut about = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    let known = unsafe { GetLastInputInfo(&mut about) }.as_bool();
    let since = unsafe { GetTickCount() }.wrapping_sub(about.dwTime);
    if known {
        Duration::from_millis(since.into())
    } else {
        Duration::ZERO
    }
}

/// The title without the turning signs that some programs put before it, and without the star of an unsaved file.
fn calm(title: &str) -> &str {
    let is_sign = |letter: char| {
        !letter.is_alphanumeric()
            && !matches!(
                letter,
                '(' | '[' | '<' | '"' | '\'' | '\\' | '/' | '~' | '.'
            )
    };
    let rest = title.trim_start_matches(is_sign);
    if rest.is_empty() {
        title.trim()
    } else {
        rest.trim_end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestFolder;

    #[test]
    fn excluded_and_private_windows_are_never_recorded() {
        let options = DayOptions {
            without_programs: vec!["KeePass".into(), r"C:\a\b.exe".into()],
            without_words: vec!["은행".into()],
        };
        assert!(options.allows(r"C:\Office\WINWORD.EXE", "토마토 안내서.docx"));
        assert!(!options.allows(r"C:\Tools\KeePass.exe", "a"));
        assert!(!options.allows(r"c:\A\B.exe", "a"));
        assert!(!options.allows(r"C:\edge.exe", "우리 은행"));
        assert!(!options.allows(r"C:\edge.exe", "New tab - [InPrivate]"));
        assert!(!DayOptions::default().allows(r"C:\chrome.exe", "새 탭 (시크릿 모드)"));
    }

    #[test]
    fn a_day_is_kept_in_its_own_file_for_thirty_days() {
        let home = TestFolder::new("day");
        let own = folder(&home.0);
        let today = Date::today();
        let from = today.begin() + 60;
        let span = |from, title: &str| Span {
            from,
            to: from + 60,
            program: "p".into(),
            title: title.into(),
        };
        write(
            &own,
            &[span(from, "a"), span(from + 60, "a"), span(from + 120, "b")],
        )
        .unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(file(&own, today))
            .unwrap()
            .write_all(b"{\"from\":1")
            .unwrap();
        let old = Date::of(today.begin() - 31 * 86_400);
        let kept = Date::of(today.begin() - 28 * 86_400);
        write(
            &own,
            &[span(old.begin(), "old"), span(kept.begin(), "kept")],
        )
        .unwrap();
        std::fs::write(own.join("notes.txt"), "mine").unwrap();
        forget_old(&own, today);
        assert_eq!(days(&home.0), [kept, today]);
        let read = read(&home.0, today);
        assert_eq!(
            read.iter().map(Span::seconds).collect::<Vec<_>>(),
            [120, 60]
        );
        forget_all(&home.0).unwrap();
        assert!(days(&home.0).is_empty());
        assert!(own.join("notes.txt").exists());
    }

    #[test]
    fn turning_signs_do_not_make_a_new_title() {
        assert_eq!(calm("⠋ build"), "build");
        assert_eq!(calm("✳ build"), "build");
        assert_eq!(calm("*notes.txt - Notepad"), "notes.txt - Notepad");
        assert_eq!(calm("(3) Mail"), "(3) Mail");
        assert_eq!(calm("~/work"), "~/work");
        assert_eq!(calm("***"), "***");
    }
}
