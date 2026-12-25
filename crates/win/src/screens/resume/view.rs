//! Reads a day out of the record. Pieces of time become work in lanes, and a lane is a folder, a document or a
//! program, whichever says best what somebody was busy with.

use super::phrases as say;
use crate::state::{DayView, Used, Work};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tsuta_shell::windows::Program;
use tsuta_shell::workspace::day::{self, Span};

/// A shorter look at something else belongs to the work around it.
const SHORTEST: u64 = 4 * 60;
/// After a longer break it is another piece of work.
const BREAK: u64 = 6 * 60;
/// More lanes than this are hard to follow, so the last one takes all the rest.
pub const LANES: usize = 5;
const REST: &str = "rest";

/// Runs on a worker, because it looks for the files that belong to the titles.
pub fn day_view(spans: &[Span], midnight: u64) -> DayView {
    let mut recent = Recent::default();
    build(spans, midnight, &mut |title, program| recent.file(title, program))
}

/// What a title and its program say.
struct Subject {
    /// Pieces of time with the same one are the same work.
    lane: String,
    lane_name: String,
    /// The file, the page or the program in a few words.
    name: String,
    path: Option<PathBuf>,
}

fn build(spans: &[Span], midnight: u64, find: &mut dyn FnMut(&str, &str) -> Option<PathBuf>) -> DayView {
    let mut subjects: HashMap<(String, String), Subject> = HashMap::new();
    for span in spans {
        let key = (span.program.clone(), span.title.clone());
        subjects.entry(key).or_insert_with(|| subject(&span.title, &span.program, find));
    }
    let of = |program: &str, title: &str| &subjects[&(program.to_owned(), title.to_owned())];
    // Only the lane counts for what belongs together, so it takes the place of the program.
    let laned = |lane: &dyn Fn(&Span) -> String| -> Vec<Span> {
        spans.iter().map(|span| Span { program: lane(span), title: String::new(), ..span.clone() }).collect()
    };
    let own = |span: &Span| of(&span.program, &span.title).lane.clone();
    let first = day::stretches(&laned(&own), SHORTEST, BREAK);
    let mut lanes: Vec<(String, u64)> = Vec::new();
    for piece in &first {
        match lanes.iter_mut().find(|lane| lane.0 == piece.program) {
            Some(lane) => lane.1 += piece.seconds(),
            None => lanes.push((piece.program.clone(), piece.seconds())),
        }
    }
    lanes.sort_by_key(|lane| std::cmp::Reverse(lane.1));
    let pieces = if lanes.len() > LANES {
        lanes.truncate(LANES - 1);
        let kept = |span: &Span| Some(own(span)).filter(|lane| lanes.iter().any(|known| known.0 == *lane));
        let pieces = day::stretches(&laned(&|span| kept(span).unwrap_or_else(|| REST.to_owned())), SHORTEST, BREAK);
        lanes.push((REST.to_owned(), 0));
        pieces
    } else {
        first
    };

    let name_of = |lane: &str| {
        let subject = subjects.values().find(|subject| subject.lane == lane);
        subject.map_or_else(|| say::the_rest().to_owned(), |subject| subject.lane_name.clone())
    };
    let hour = |time: u64| time.saturating_sub(midnight) as f32 / 3600.0;
    let work = |piece: &Span| {
        let lane = lanes.iter().position(|lane| lane.0 == piece.program)?;
        let all = day::used(spans, piece.from, piece.to);
        let belongs = |used: &&day::Used| piece.program == REST || of(&used.program, &used.title).lane == piece.program;
        let main = all.iter().find(belongs).or(all.first())?;
        let about = of(&main.program, &main.title);
        // Titles that differ only in what the program adds to them are one entry.
        let mut used: Vec<(Used, u64)> = Vec::new();
        for one in &all {
            let subject = of(&one.program, &one.title);
            let app = one.program.to_lowercase();
            match used.iter_mut().find(|(known, _)| known.name == subject.name && known.app == app) {
                Some((_, seconds)) => *seconds += one.seconds,
                None => {
                    used.push((Used { name: subject.name.clone(), path: subject.path.clone(), app, minutes: 0 }, one.seconds))
                }
            }
        }
        used.sort_by_key(|(_, seconds)| std::cmp::Reverse(*seconds));
        let used = used.into_iter().map(|(used, seconds)| Used { minutes: (seconds / 60) as u32, ..used });
        // What was seen for a moment only says something when it is a picture or a file.
        let used = used.filter(|used| used.minutes > 0 || used.path.is_some()).collect();
        Some(Work {
            lane,
            from: hour(piece.from),
            to: hour(piece.to),
            app: main.program.to_lowercase(),
            label: stem(&about.name).to_owned(),
            sentence: say::doing(&about.name, about.path.as_deref(), &main.program),
            used,
        })
    };
    let works = pieces.iter().filter_map(work).collect();
    DayView { lanes: lanes.iter().map(|lane| name_of(&lane.0)).collect(), works }
}

fn subject(title: &str, program: &str, find: &mut dyn FnMut(&str, &str) -> Option<PathBuf>) -> Subject {
    let app = program_name(program);
    let name = clean(title, program);
    if name.is_empty() {
        return Subject { lane: program.to_lowercase(), lane_name: app.clone(), name: app, path: None };
    }
    let is_file = has_ending(&name);
    let path = is_file.then(|| find(&name, program)).flatten();
    let folder = path.as_deref().and_then(Path::parent).filter(|folder| tells(folder));
    let (lane, lane_name) = match folder.and_then(|folder| Some((folder, folder.file_name()?))) {
        Some((folder, last)) => (folder.to_string_lossy().to_lowercase(), last.to_string_lossy().into_owned()),
        None if is_file => (stem(&name).to_lowercase(), stem(&name).to_owned()),
        None => (program.to_lowercase(), app),
    };
    Subject { lane, lane_name, name, path }
}

/// A name for people. Windows has better ones, but only for programs that run.
pub fn program_name(program: &str) -> String {
    let short = Program::new(Some(program.into()), None).short_name();
    // A program from the Store is named by its maker, its package and its entry.
    let short = short.split('!').next().unwrap_or(&short).rsplit('.').next().unwrap_or(&short);
    let short = short.split('_').next().unwrap_or(short);
    let known = match short.to_lowercase().as_str() {
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "msedge" => "Edge",
        "code" => "Visual Studio Code",
        "windowsterminal" => return say::terminal().to_owned(),
        "explorer" => return say::explorer().to_owned(),
        "hwp" => return say::hangul().to_owned(),
        "tsuta-trellis" => "Tsuta Trellis",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let mut letters = short.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The part of a title that names a file or a page, without what the program adds.
pub fn clean(title: &str, program: &str) -> String {
    let plain: String = title.chars().filter(|letter| !matches!(letter, '\u{200B}'..='\u{200F}' | '\u{FEFF}')).collect();
    let plain = plain.replace(['–', '—', '|'], "-");
    let mut parts: Vec<&str> = plain.split(" - ").collect();
    if let Some(file) = parts.iter().find(|part| has_ending(part.trim())) {
        return file
            .trim_start_matches(|letter: char| !letter.is_alphanumeric() && !"([_.".contains(letter))
            .trim_end()
            .to_owned();
    }
    let own = program_name(program).to_lowercase();
    let stem = Program::new(Some(program.into()), None).short_name().to_lowercase();
    let is_program = |part: &str| {
        let part = part.trim().to_lowercase();
        !part.is_empty() && (part == own || part == stem || part.ends_with(&own) || part.split(' ').any(|word| word == stem))
    };
    if parts.len() > 1 && parts.last().is_some_and(|last| is_program(last)) {
        parts.pop();
        // Browsers put the name of the user before their own.
        let browser = is_browser(program);
        if browser && parts.len() > 1 && parts.last().is_some_and(|last| last.chars().count() < 12) {
            parts.pop();
        }
    }
    let mut name = parts.join(" - ");
    for more in [" 외 페이지 ", " 및 추가 페이지 ", " and "] {
        if let Some(at) = name.rfind(more)
            && name[at + more.len()..].starts_with(|letter: char| letter.is_ascii_digit())
            && is_browser(program)
        {
            name.truncate(at);
        }
    }
    let name = name.trim();
    if is_program(name) { String::new() } else { name.to_owned() }
}

pub fn is_browser(program: &str) -> bool {
    let name = Program::new(Some(program.into()), None).short_name().to_lowercase();
    ["msedge", "edge", "chrome", "firefox", "whale", "brave", "opera", "vivaldi", "arc"].contains(&&*name)
}

/// Whether a name ends like that of a file.
pub fn has_ending(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ending)| {
        !stem.trim().is_empty()
            && (1..=5).contains(&ending.len())
            && ending.chars().all(|letter| letter.is_ascii_alphanumeric())
            && ending.chars().any(|letter| letter.is_ascii_alphabetic())
            && !matches!(ending, "com" | "net" | "org" | "io" | "kr")
    })
}

pub fn stem(name: &str) -> &str {
    if has_ending(name) { name.rsplit_once('.').map_or(name, |(stem, _)| stem) } else { name }
}

/// Folders in which everything lies together say nothing about the work.
fn tells(folder: &Path) -> bool {
    let Some(name) = folder.file_name().map(|name| name.to_string_lossy().to_lowercase()) else { return false };
    let is_home = folder.parent().and_then(Path::file_name).is_some_and(|above| above.eq_ignore_ascii_case("users"));
    let common = ["desktop", "바탕 화면", "documents", "문서", "downloads", "다운로드", "pictures", "사진", "temp", "onedrive"];
    !is_home && !common.contains(&&*name)
}

/// Files that were opened lately, as Windows remembers them in a folder of links.
#[derive(Default)]
struct Recent {
    /// Names in small letters with their links.
    links: Option<HashMap<String, PathBuf>>,
    known: HashMap<String, Option<PathBuf>>,
}

impl Recent {
    fn file(&mut self, name: &str, _program: &str) -> Option<PathBuf> {
        let key = name.to_lowercase();
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        let links = self.links.get_or_insert_with(|| links_in(&recent_folder()));
        let found = links.get(&key).and_then(|link| target_of(link));
        // The link may belong to another file by now.
        let found = found.filter(|path| path.file_name().is_some_and(|last| last.to_string_lossy().to_lowercase() == key));
        self.known.insert(key, found.clone());
        found
    }
}

fn recent_folder() -> PathBuf {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    roaming.join(r"Microsoft\Windows\Recent")
}

fn links_in(folder: &Path) -> HashMap<String, PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let named = |link: PathBuf| Some((link.file_name()?.to_string_lossy().to_lowercase().strip_suffix(".lnk")?.to_owned(), link));
    files.filter_map(named).collect()
}

fn target_of(link: &Path) -> Option<PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::{HSTRING, Interface};
    let mut letters = [0u16; 1024];
    unsafe {
        // Refused on a thread that already uses COM in another way, which serves as well.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        shell.GetPath(&mut letters, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
    }
    let end = letters.iter().position(|letter| *letter == 0).unwrap_or(letters.len());
    Some(PathBuf::from(String::from_utf16_lossy(&letters[..end]))).filter(|path| path.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;
    use trellis_words::Language;

    const WORD: &str = r"C:\Office\WINWORD.EXE";
    const EXCEL: &str = r"C:\Office\EXCEL.EXE";
    const EDGE: &str = r"C:\Edge\msedge.exe";

    fn span(from: u64, to: u64, program: &str, title: &str) -> Span {
        Span { from: from * 60, to: to * 60, program: program.into(), title: title.into() }
    }

    fn nowhere(_: &str, _: &str) -> Option<PathBuf> {
        None
    }

    fn at_home(name: &str, _: &str) -> Option<PathBuf> {
        let folder = if name.ends_with(".xlsx") { r"D:\일\온실 기록" } else { r"D:\일\토마토 안내서" };
        Some(Path::new(folder).join(name))
    }

    #[test]
    fn titles_lose_what_the_program_adds() {
        assert_eq!(clean("토마토 안내서.docx - Word", WORD), "토마토 안내서.docx");
        assert_eq!(clean("토마토 안내서.docx  -  저장됨 - Word", WORD), "토마토 안내서.docx");
        assert_eq!(clean("● plot_day.py - tomato - Visual Studio Code", r"C:\a\Code.exe"), "plot_day.py");
        assert_eq!(clean("겨울 온실 외 페이지 3개 - 개인 - Microsoft\u{200B} Edge", EDGE), "겨울 온실");
        assert_eq!(clean("Winter light and 3 more pages - Personal - Microsoft Edge", EDGE), "Winter light");
        assert_eq!(clean("Slack", r"C:\a\slack.exe"), "");
        assert_eq!(clean("", WORD), "");
        assert_eq!(clean("모종 - 심는 차례", r"C:\a\memo.exe"), "모종 - 심는 차례");
    }

    #[test]
    fn names_of_files_are_recognized() {
        assert!(has_ending("plot_day.py") && has_ending("a.b.docx") && has_ending("x.7z"));
        assert!(!has_ending("example.com") && !has_ending("3.5") && !has_ending(".git") && !has_ending("끝. 그리고"));
        assert_eq!((stem("a.b.docx"), stem("1.2")), ("a.b", "1.2"));
    }

    #[test]
    fn work_in_one_folder_is_one_lane() {
        let _turn = crate::words::speak(Language::Korean);
        let spans = [
            span(540, 600, WORD, "토마토 안내서.docx - Word"),
            span(600, 602, WORD, "차례.docx - Word"),
            span(602, 640, WORD, "토마토 안내서.docx - Word"),
            span(640, 700, EXCEL, "12월 온실 기록.xlsx - Excel"),
            span(760, 800, WORD, "차례.docx - Word"),
        ];
        let view = build(&spans, 0, &mut at_home);
        assert_eq!(view.lanes, ["토마토 안내서", "온실 기록"]);
        let told: Vec<_> = view.works.iter().map(|work| (work.lane, work.from * 60.0, work.to * 60.0, &*work.label)).collect();
        assert_eq!(told, [(0, 540.0, 640.0, "토마토 안내서"), (1, 640.0, 700.0, "12월 온실 기록"), (0, 760.0, 800.0, "차례")]);
        let first = &view.works[0];
        assert_eq!(first.sentence, "‘토마토 안내서’를 쓰던 때");
        let used: Vec<_> = first.used.iter().map(|used| (&*used.name, used.minutes, used.path.is_some())).collect();
        assert_eq!(used, [("토마토 안내서.docx", 98, true), ("차례.docx", 2, true)]);
    }

    #[test]
    fn what_has_no_place_is_a_lane_by_itself() {
        let _turn = crate::words::speak(Language::Korean);
        let spans = [
            span(540, 600, WORD, "토마토 안내서.docx - Word"),
            span(600, 640, EDGE, "겨울 온실 - Microsoft Edge"),
            span(640, 660, EDGE, "모종 값 - Microsoft Edge"),
        ];
        let view = build(&spans, 0, &mut nowhere);
        assert_eq!(view.lanes, ["토마토 안내서", "Edge"]);
        assert_eq!(view.works.len(), 2);
        assert_eq!(view.works[1].label, "겨울 온실");
        assert_eq!(view.works[1].used.len(), 2);
        // Folders that hold everything do not say what the work was.
        let desktop = build(&spans, 0, &mut |name, _| Some(Path::new(r"C:\Users\me\Desktop").join(name)));
        assert_eq!(desktop.lanes[0], "토마토 안내서");
    }

    #[test]
    fn many_kinds_of_work_leave_one_lane_for_the_rest() {
        let _turn = crate::words::speak(Language::Korean);
        let names = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt"];
        let mut spans = Vec::new();
        for (place, name) in (0u64..).zip(names) {
            spans.push(span(place * 60, place * 60 + 50 - place * 5, r"C:\a\pad.exe", name));
        }
        let view = build(&spans, 0, &mut nowhere);
        assert_eq!(view.lanes, ["a", "b", "c", "d", "그 밖의 일"]);
        assert_eq!(view.works.len(), 7);
        assert!(view.works[4..].iter().all(|work| work.lane == 4));
        assert_eq!(view.works[5].label, "f");
    }

    #[test]
    fn an_empty_or_restless_day_stays_calm() {
        assert_eq!(build(&[], 0, &mut nowhere), DayView::default());
        let hops: Vec<Span> = (0..300)
            .map(|place| {
                let title = if place % 2 == 0 { "a.txt" } else { "b.txt" };
                Span { from: place * 20, to: place * 20 + 20, program: "p.exe".into(), title: title.into() }
            })
            .collect();
        let view = build(&hops, 0, &mut nowhere);
        assert!(view.works.iter().all(|work| work.to - work.from >= SHORTEST as f32 / 3600.0));
        assert!(view.works.windows(2).all(|pair| pair[0].to <= pair[1].from + 0.001));
        assert_eq!(view.works.last().map(|work| (work.to * 3600.0).round()), Some(6000.0));
    }

    #[test]
    fn links_of_recent_files_lead_to_them() {
        let folder = std::env::temp_dir().join(format!("tsuta-resume-links-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("차례.docx.lnk"), "no link").unwrap();
        std::fs::write(folder.join("desktop.ini"), "").unwrap();
        let links = links_in(&folder);
        assert_eq!(links.keys().collect::<Vec<_>>(), ["차례.docx"]);
        assert_eq!(target_of(&links["차례.docx"]), None);
        std::fs::remove_file(folder.join("차례.docx.lnk")).unwrap();
        std::fs::remove_file(folder.join("desktop.ini")).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }
}
