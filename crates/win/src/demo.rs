//! The content of the approved pictures, for the examples and tests. Nothing here comes from this PC, and no command
//! reaches it.

use crate::engine::{Engine, Reply};
use crate::notes::Notes;
use crate::scenery::Scene;
use crate::screens::Screen;
use crate::settings::{Settings, ThemeChoice};
use crate::state::*;
use crate::weather::{CITIES, DayFacts, Hour, Sky, Weather};
use crate::words::either;
use crate::{assets, deeds, when};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use trellis_files::api::{Facts, Picture, Preview, PreviewBody, ThumbnailKey};
use tsuta_index::{Ask, Date, Delivery, Details, Event, Finder, Listing, Moment, Root, Source};
use tsuta_shell::system::input::InputState;
use tsuta_shell::system::load::LoadState;
use tsuta_shell::system::media::{Buttons, MediaWish};
use tsuta_shell::system::network::{NetworkState, Reach, Way};
use tsuta_shell::system::sound::Output;
use tsuta_shell::tidy::{Layout, Smallest, frames_with};
use tsuta_shell::workspace::desks::{Certainty, Desk, DeskWindow, Place, Stand, What as Opened};
use tsuta_shell::{Monitor, Rect as Pixels, WindowId};
use tsuta_ui::icons::Icon;

/// The day of the pictures, a Thursday.
pub const DAY: Date = Date { year: 2026, month: 12, day: 24 };
/// Folders of the pictures begin here. Nothing is ever opened below it.
pub const FOLDER: &str = r"C:\온실 일";
pub const TRELLIS: &str = "tsuta-trellis.exe";

/// The programs of the bar, in order. The key is also the name of the icon.
const APPS: [(&str, &str); 10] = [
    (TRELLIS, "Tsuta Trellis"),
    ("edge", "Microsoft Edge"),
    ("chrome", "Google Chrome"),
    ("word", "Word"),
    ("excel", "Excel"),
    ("ppt", "PowerPoint"),
    ("zotero", "Zotero"),
    ("code", "Visual Studio Code"),
    ("slack", "Slack"),
    ("powershell", "PowerShell"),
];

/// Name, picture, last change with month, day, hour and minute, folder and size.
type File = (&'static str, &'static str, (u8, u8, u16, u16), &'static str, u64);
const FILES: [File; 21] = [
    ("익어 가는 화방.jpg", "truss", (12, 18, 14, 26), "온실", 1_258_291),
    ("수확한 열매.jpg", "harvest", (12, 19, 10, 12), "온실", 1_677_721),
    ("오후의 온실.jpg", "greenhouse", (12, 17, 15, 10), "온실", 1_468_006),
    ("토마토 잎.jpg", "leaf", (12, 16, 8, 55), "온실", 1_363_148),
    ("첫 화방 개화.jpg", "flower", (12, 15, 9, 40), "온실", 1_153_433),
    ("어린 모종.jpg", "seedlings", (12, 14, 16, 32), "온실", 1_003_520),
    ("붉어진 첫 열매.jpg", "truss", (12, 22, 13, 15), "온실", 1_363_148),
    ("표지 사진.jpg", "harvest", (12, 21, 17, 20), "토마토 안내서", 2_516_582),
    ("온실 통로.jpg", "greenhouse", (12, 8, 11, 5), "온실", 1_572_864),
    ("새로 심은 모종.jpg", "seedlings", (12, 3, 14, 48), "온실", 1_048_576),
    ("물방울 맺힌 잎.jpg", "leaf", (11, 27, 8, 20), "온실", 1_258_291),
    ("토마토 안내서.docx", "word", (12, 23, 18, 38), "토마토 안내서", 5_033_164),
    ("관찰 일지.docx", "word", (12, 18, 17, 12), "관찰 기록", 327_680),
    ("세미나 초대장.docx", "word", (12, 16, 10, 30), "세미나", 98_304),
    ("모종 심는 순서.docx", "word", (12, 4, 15, 25), "토마토 안내서", 215_040),
    ("12월 온실 기록.xlsx", "excel", (12, 22, 16, 12), "관찰 기록", 49_152),
    ("12월 지출.xlsx", "excel", (12, 20, 21, 5), "토마토 안내서", 36_864),
    ("11월 온실 기록.xlsx", "excel", (11, 30, 18, 1), "관찰 기록", 53_248),
    ("12월 세미나.pptx", "ppt", (12, 21, 11, 30), "세미나", 7_130_316),
    ("토마토가 익는 차례.pptx", "ppt", (12, 2, 13, 40), "세미나", 9_542_041),
    ("plot_day.py", "code", (12, 22, 16, 8), "관찰 기록", 2_048),
];

/// Where a file of the pictures would lie.
pub fn path_of(name: &str) -> PathBuf {
    let folder = FILES.iter().find(|file| file.0 == name).map_or("", |file| file.3);
    Path::new(FOLDER).join(folder).join(name)
}

/// The state of the picture that shows this screen. The dark ones are in the evening.
pub fn state_of(screen: Option<Screen>, part: Part, dark: bool) -> State {
    let mut state = state(dark);
    match (screen, part) {
        (Some(Screen::Drawer), _) => drawer(&mut state),
        (Some(Screen::Moments), _) => moments(&mut state),
        (Some(Screen::Resume), Part::Day) => run(&mut state, &[TRELLIS, "word", "excel", "ppt", "code"]),
        (Some(Screen::Resume), _) => {
            state.now.minute = 542;
            // Three windows are open in this picture.
            state.apps.iter_mut().filter(|app| app.key == "edge").for_each(|app| app.windows.truncate(1));
        }
        (Some(Screen::Sound), _) => {
            state.scenery.playing = true;
            state.song.iter_mut().for_each(|song| song.playing = false);
            if dark {
                state.scenery.scene = Scene::Greenhouse;
                state.weather = Some(rainy());
            } else {
                afternoon(&mut state);
            }
            state.scenery.sleeps_at = Some((state.now.minute + 60) % 1440);
        }
        (Some(Screen::Sheet | Screen::Tidy | Screen::Landing), _) if dark => state.weather = Some(rainy()),
        (Some(Screen::Sheet | Screen::Tidy | Screen::Landing), _) => afternoon(&mut state),
        _ => {}
    }
    if let Some(Screen::Tidy | Screen::Landing) = screen {
        in_order(&mut state);
    }
    state
}

/// The windows stand around the manuscript, and a photo stays on top of them.
fn in_order(state: &mut State) {
    (state.tidying.layout, state.tidying.main_right) = (Some(Layout::Middle), true);
    state.tidying.on_top = vec![WindowId(4)];
    for open in state.apps.iter_mut().flat_map(|app| &mut app.windows).filter(|open| open.id == WindowId(4)) {
        open.title = "익어 가는 화방.jpg".to_owned();
    }
}

fn afternoon(state: &mut State) {
    state.now.minute = 864;
    state.weather = Some(sunny(9, 14));
}

/// The usual state, on the evening of the pictures.
pub fn state(dark: bool) -> State {
    let settings = Settings {
        theme: if dark { ThemeChoice::Dark } else { ThemeChoice::Light },
        city: Some(CITIES[0].city()),
        ..Settings::default()
    };
    let mut state = State::new(Moment { date: DAY, minute: 1104 }, settings, notes());
    state.dark = dark;
    (state.starts, state.trellis) = (Some(false), Some(TRELLIS.into()));
    let app = |(place, (key, name)): (usize, (&str, &str))| App {
        key: key.to_owned(),
        name: name.to_owned(),
        icon: None,
        pin: Some(place),
        windows: Vec::new(),
    };
    state.apps = APPS.into_iter().enumerate().map(app).collect();
    run(&mut state, &[TRELLIS, "word", "edge"]);
    state.weather = Some(sunny(7, 18));
    state.song = Some(song(0));
    state.sounds = sounds();
    state.network =
        NetworkState { reach: Reach::Internet, way: Way::Wifi, name: "온실".to_owned(), bars: Some(4), metered: false };
    state.input = Some(InputState { language: "ko-KR".to_owned(), hangul: Some(true) });
    state.load = Some(LoadState { processor: 0.18, memory_used: 46, memory: 100, graphics: Some(0.09), received: 0, sent: 0 });
    (state.tray, state.hides_icons) = (tray(), true);
    state.clips = clips();
    state.desks = desks();
    state.day = Days { recording: true, date: Some(DAY), view: Arc::new(day()), days: vec![DAY.plus(-2), DAY.plus(-1), DAY] };
    state.tidying.windows = vec![WindowId(1), WindowId(2), WindowId(3)];
    state.level = Rc::new(|index| 0.03 + 0.012 * index as f32);
    state
}

/// Lets these programs have windows, and no others.
pub fn run(state: &mut State, keys: &[&str]) {
    let open =
        |id: isize, title: &str| Open { id: WindowId(id), title: title.to_owned(), here: true, monitor: 1, ..Open::default() };
    for (place, app) in state.apps.iter_mut().enumerate() {
        app.windows.clear();
        if keys.contains(&&*app.key) {
            app.windows = match &*app.key {
                "word" => vec![open(1, "토마토 안내서.docx")],
                TRELLIS => vec![open(2, "관찰 기록")],
                "edge" => vec![open(3, "오후의 온실.jpg"), open(4, "겨울 온실에 빛을 들이는 법")],
                "excel" => vec![open(5, "12월 온실 기록.xlsx")],
                "ppt" => vec![open(6, "12월 세미나.pptx")],
                "code" => vec![open(7, "plot_day.py")],
                _ => vec![open(20 + place as isize, &app.name)],
            };
        }
    }
}

/// Programs without a window. They have no pictures here, so signs stand for them.
fn tray() -> Vec<TrayIcon> {
    let icons = [Icon::Cloud, Icon::Refresh, Icon::Star, Icon::Tag, Icon::Download, Icon::Disk];
    let names = [
        either("클라우드", "Cloud"),
        either("동기화", "Sync"),
        either("즐겨찾기", "Favourites"),
        either("이름표", "Labels"),
        either("내려받기", "Downloads"),
        either("백업", "Backup"),
    ];
    let icon =
        |(name, icon): (&str, Icon)| TrayIcon { id: name.to_owned(), name: name.to_owned(), look: Look::Icon(icon), plain: true };
    names.into_iter().zip(icons).map(icon).collect()
}

fn sunny(degrees: i32, now: u16) -> Weather {
    let hour = |hour, sky, degrees, feels| Hour { hour, sky, degrees, feels };
    let (rain, cold) = ((Sky::Rain, 6, 3), Sky::Overcast);
    let first = hour(now, Sky::Clear, degrees, degrees - 2);
    let hours = vec![
        first,
        hour(17, Sky::Cloudy, 8, 6),
        hour(20, rain.0, rain.1, rain.2),
        hour(23, Sky::Rain, 4, 1),
        hour(26, cold, 2, -1),
        hour(29, cold, 2, -1),
    ];
    let outlook = either("저녁부터 밤까지 비가 와요", "Rain from the evening until the night").to_owned();
    let day = Some(DayFacts { high: 9, low: 2, humidity: 48, wind: 7, sunrise: 463, sunset: 1040 });
    Weather { city: CITIES[0].name().to_owned(), now: first, hours, outlook, day }
}

fn rainy() -> Weather {
    let hour = |hour, sky, degrees, feels| Hour { hour, sky, degrees, feels };
    let first = hour(18, Sky::Rain, 7, 4);
    let hours = vec![
        first,
        hour(21, Sky::Rain, 5, 2),
        hour(24, Sky::Rain, 3, 0),
        hour(27, Sky::Overcast, 2, -1),
        hour(30, Sky::Overcast, 2, -1),
        hour(33, Sky::Clear, 6, 5),
    ];
    let outlook = either("자정까지 비가 오고 아침에 개요", "Rain until midnight, then it clears up").to_owned();
    let day = Some(DayFacts { high: 8, low: 2, humidity: 91, wind: 12, sunrise: 463, sunset: 1040 });
    Weather { city: CITIES[0].name().to_owned(), now: first, hours, outlook, day }
}

const SONGS: [(&str, &str, u64); 3] =
    [("비가 그친 뒤", "담쟁이 언덕", 236), ("유리 온실의 밤", "담쟁이 언덕", 204), ("바다로 가는 전차", "담쟁이 언덕", 251)];

fn song(index: usize) -> Song {
    let (title, artist, length) = SONGS[index % SONGS.len()];
    Song {
        title: title.to_owned(),
        artist: artist.to_owned(),
        app: "Music".to_owned(),
        cover: None,
        playing: true,
        length: Duration::from_secs(length),
        can: Buttons { play_pause: true, next: true, previous: true, seek: true },
        place: (Duration::from_secs(if index == 0 { 102 } else { 0 }), tsuta_ui::layers::now()),
    }
}

fn sounds() -> Sounds {
    let voice = |id: &str, name: &str, look, volume| Voice {
        id: id.to_owned(),
        name: name.to_owned(),
        look,
        volume,
        muted: false,
        sounding: id == "music",
    };
    Sounds {
        output: Some("speakers".to_owned()),
        outputs: vec![Output { id: "speakers".to_owned(), name: either("스피커", "Speakers").to_owned() }],
        volume: 0.54,
        muted: false,
        voices: vec![
            voice("music", either("음악", "Music"), Look::Icon(Icon::Note), 0.62),
            voice("edge", "Edge", Look::Icon(Icon::Program), 0.35),
            voice("alerts", either("알림", "Notifications"), Look::Icon(Icon::Bell), 0.48),
            voice("scenery", either("배경음", "Scenery"), Look::Icon(Icon::Waves), 0.24),
        ],
    }
}

fn clips() -> Vec<Clip> {
    let clip = |id: u64, kind: Copied, title: &str, from: &str, pinned| Clip {
        id,
        title: title.to_owned(),
        from: from.to_owned(),
        pinned,
        copied: Some(Moment { date: DAY, minute: 860 - 23 * id as u16 }),
        words: match kind {
            Copied::Text => title.into(),
            Copied::Link => "https://example.com/greenhouse/winter-light".into(),
            _ => Arc::default(),
        },
        files: if matches!(kind, Copied::Files) { vec![path_of(title)] } else { Vec::new() },
        kind,
        size: None,
    };
    vec![
        clip(1, Copied::Text, "먼저 핀 꽃이 먼저 익습니다", "토마토 안내서.docx", true),
        clip(2, Copied::Files, "익어 가는 화방.jpg", "Tsuta Trellis", false),
        clip(3, Copied::Colour([0xD8, 0x43, 0x2B]), "#D8432B", "화면에서 고른 색", false),
        clip(4, Copied::Link, "겨울 온실에 빛을 들이는 법", "Edge", false),
        clip(5, Copied::Text, "20일 밤 최저 기온 14.2°C", "12월 온실 기록.xlsx", false),
        clip(6, Copied::Files, "오후의 온실.jpg", "화면 캡처", false),
    ]
}

pub fn drawer(state: &mut State) {
    use crate::drawer::{Kind, Thing};
    let now = when::seconds(state.now) as u64;
    let photos = vec!["오후의 온실.jpg", "어린 모종.jpg", "수확한 열매.jpg"];
    for (kind, title, from, paths, words) in [
        (Kind::Picture, "발표용 사진 3장", "온실 폴더에서", photos, ""),
        (
            Kind::Text,
            "그림 2. 아침 두 시간 동안 오르는 잎 온도",
            "참고 문헌.pdf에서 복사",
            vec!["잎 온도.txt"],
            "그림 2. 아침 두 시간 동안 오르는 잎 온도",
        ),
        (Kind::File, "12월 온실 기록.xlsx", "관찰 기록 폴더에서", vec!["12월 온실 기록.xlsx"], ""),
        (Kind::Picture, "기온 그래프", "오후 5:48에 잘라 냄", vec!["기온 그래프.png"], ""),
        (
            Kind::Link,
            "온실 토마토의 착색과 온도",
            "Edge에서 복사한 학술지 링크",
            vec!["착색과 온도.url"],
            "https://example.org/tomato",
        ),
    ] {
        let id = state.drawer.len() as u64 + 1;
        state.drawer.push(Thing {
            id,
            kind,
            title: title.into(),
            source: from.into(),
            when: now - id * 540,
            paths: paths.into_iter().map(path_of).collect(),
            words: words.into(),
            pictures: vec![],
            missing: false,
            stamp: None,
        });
    }
}

/// Thumbnail in the drawer sketch. The night of the twentieth has no reading.
fn chart() -> Picture {
    const DAY: [f32; 11] = [23.4, 22.8, 24.1, 23.6, 21.9, 22.4, 24.8, 25.2, 24.4, 22., 21.6];
    const NIGHT: [f32; 11] = [16.1, 15.9, 16.2, 16., 15.8, 15.9, 16.4, 16.7, f32::NAN, 15.7, 15.5];
    // Twice the size of the picture card. Leave the missing night as a gap.
    const WIDTH: usize = 292 * 2;
    const HEIGHT: usize = 84 * 2;
    const MARGIN: usize = 24;
    let mut pixels = [248, 254, 255, 255].repeat(WIDTH * HEIGHT);
    let y = |temp: f32| (148. - (temp - 14.) * 128. / 12.).round() as usize;
    for x in MARGIN..WIDTH - MARGIN {
        let mut mark = |at: usize, colour: [u8; 4]| {
            let start = (at * WIDTH + x) * 4;
            pixels[start..start + 4].copy_from_slice(&colour);
        };
        for line in [15., 20., 25.] {
            mark(y(line), [223, 231, 223, 255]);
        }
        let place = (x - MARGIN) as f32 * (DAY.len() - 1) as f32 / (WIDTH - 2 * MARGIN) as f32;
        let i = place.floor() as usize;
        for (data, ink) in [(&DAY, [31, 80, 200, 255]), (&NIGHT, [75, 122, 11, 255])] {
            let value = data[i] + (data[i + 1] - data[i]) * place.fract();
            if value.is_finite() {
                for at in y(value) - 2..=y(value) + 2 {
                    mark(at, ink)
                }
            }
        }
    }
    Picture { width: WIDTH as u32, height: HEIGHT as u32, pixels }
}

pub fn moments(state: &mut State) {
    use crate::moments::{Id, Moment};
    use tsuta_shell::workspace::{
        downloads::Received,
        link::{Deed, DeedKind, Work as Transfer, WorkState},
    };
    let now = when::seconds(state.now) as u64;
    let m = &mut state.moments;
    let folder = path_of("관찰 기록");
    let path = path_of("다운로드").join("수확한 열매.jpg");
    m.moved(&path, &folder.join("수확한 열매.jpg"));
    m.offer(Received { path, bytes: 3_565_158, from: None });
    let total = 12_455_405_158;
    for speed in [62, 69, 75, 68, 71, 81, 83, 85, 76, 74, 86, 88, 79, 82, 84, 86] {
        m.update(
            Id::Trellis(1),
            Transfer {
                id: 1,
                title: "온실 영상 12개".into(),
                text: "관찰 기록으로 옮기는 중".into(),
                done: total * 64 / 100,
                total,
                bytes_per_second: speed << 20,
                state: WorkState::Running,
                window: 0,
            },
        );
    }
    m.enqueue(Moment::Reading("방울토마토\n씨 뿌린 날 11월 28일\n옮겨 심는 날 1월 6일".into()));
    for (id, kind, title, text, minutes) in [
        (1, DeedKind::Move, "파일 12개 옮김", "관찰 기록", 2),
        (2, DeedKind::Rename, "이름 5개 바꿈", "온실", 6),
        (3, DeedKind::Recycle, "휴지통으로 보냄", "온실 통로.jpg", 9),
    ] {
        m.done(
            Id::Trellis(id),
            Deed {
                id,
                kind: Some(kind),
                title: title.into(),
                text: text.into(),
                when: now - 60 * minutes,
                files: vec![path_of(text)],
            },
        );
    }
    m.enqueue(Moment::Deeds);
}

fn notes() -> Notes {
    let mut notes = Notes::default();
    let todos = [
        ("표지에 쓸 사진 고르기", true),
        ("3장 그림 번호 맞추기", true),
        ("인쇄소에 종이 두께 묻기", false),
        ("20일 밤 기온 채우기", false),
        ("발표 자료 한 장 줄이기", false),
        ("모종 놓을 자리 치우기", false),
        ("잎 사진 날짜별로 옮기기", false),
    ];
    let first = when::seconds(Moment { date: Date { year: 2026, month: 12, day: 21 }, minute: 570 });
    for (number, (text, done)) in todos.into_iter().enumerate() {
        let created = first + number as i64 * 37_020;
        if let Some(todo) = notes.add_todo(text, created).and_then(|id| notes.todo(id)) {
            todo.done = done;
        }
    }
    let plans = [
        (3, Some(900), "모종 받기"),
        (10, Some(600), "안내서 회의"),
        (17, Some(810), "온실 유리 점검"),
        (21, Some(690), "세미나 발표"),
        (24, Some(630), "온습도계 점검"),
        (24, Some(900), "안내서 사진 고르기"),
        (24, Some(1170), "가족과 저녁"),
        (25, None, "성탄절"),
        (28, Some(960), "인쇄소에 원고 보내기"),
        (31, Some(1020), "온실 기록 마감"),
    ];
    for (day, begin, title) in plans {
        notes.add_plan(Date { day, ..DAY }, begin, 60, title);
    }
    let _ =
        notes.add_memo("표지 사진", "해가 들기 전에 찍은 온실 사진을 고르기", when::seconds(Moment { date: DAY, minute: 836 }));
    if let Some(task) = notes.todos.get_mut(2) {
        task.date = Some(DAY);
        task.minute = Some(870);
    }
    if let Some(plan) = notes.plans.get_mut(5) {
        plan.memo = "표지와 3장에 쓸 사진".into();
    }
    notes
}

/// On a screen like that of the pictures.
fn place((left, top, width, height): (i32, i32, i32, i32)) -> Place {
    let area = Pixels::new(0, 0, 1600, 900);
    let monitor = Monitor { handle: 1, name: "demo".to_owned(), area, work: area, dpi: 96, primary: true };
    Place { frame: Pixels::new(left, top, width, height), stand: Stand::Usual, monitor }
}

fn desk_window(app: &str, title: &str, frame: (i32, i32, i32, i32)) -> DeskWindow {
    let what = match app {
        TRELLIS => Opened::Folder(Path::new(FOLDER).join(title.trim_end_matches(" 폴더"))),
        _ if title.rsplit_once('.').is_some_and(|(_, ending)| ending.is_ascii()) => Opened::Document(path_of(title)),
        _ => Opened::Program,
    };
    let certainty = if app != "notes" && what == Opened::Program { Certainty::ProgramOnly } else { Certainty::Exact };
    DeskWindow { what, certainty, title: title.to_owned(), path: Some(PathBuf::from(app)), app_id: None, place: place(frame) }
}

/// Puts away what is open, one window a little below the other.
fn put_away(state: &State, name: String, note: String) -> Desk {
    let open = state.apps.iter().flat_map(|app| app.windows.iter().map(move |window| (&*app.key, &*window.title)));
    let windows =
        open.zip([(620, 150, 910, 560), (70, 90, 760, 770), (300, 330, 700, 480), (980, 420, 560, 420)].into_iter().cycle());
    let windows = windows.map(|((app, title), frame)| desk_window(app, title, frame)).collect();
    // Several can be put away within a minute.
    Desk { id: when::seconds(state.now) as u64 * 1000 + state.desks.len() as u64, name, note, windows }
}

fn desks() -> Vec<Desk> {
    type Window<'a> = (&'a str, &'a str, (i32, i32, i32, i32));
    let desk = |day: i64, minute, name: &str, note: &str, windows: &[Window]| Desk {
        id: when::seconds(Moment { date: DAY.plus(day as _), minute }) as u64 * 1000,
        name: name.to_owned(),
        note: note.to_owned(),
        windows: windows.iter().map(|(app, title, frame)| desk_window(app, title, *frame)).collect(),
    };
    vec![
        desk(
            -1,
            1120,
            "토마토 안내서",
            "표지에 쓸 사진 다시 고르기.\n익어 가는 쪽으로.",
            &[
                ("notes", "메모, 할 일 두 개", (500, 664, 300, 176)),
                ("photo", "익어 가는 화방.jpg", (80, 560, 470, 300)),
                ("word", "토마토 안내서.docx", (716, 120, 800, 744)),
                (TRELLIS, "관찰 기록 폴더", (56, 84, 1010, 520)),
            ],
        ),
        desk(
            -2,
            972,
            "온실 기록 정리",
            "20일 밤 기온이 비어 있음.\n센서 파일에서 다시 찾기.",
            &[
                ("photo", "오후의 온실.jpg", (1010, 470, 470, 380)),
                ("code", "plot_day.py", (860, 120, 670, 380)),
                ("excel", "12월 온실 기록.xlsx", (70, 86, 900, 660)),
            ],
        ),
        desk(
            -3,
            690,
            "세미나 발표",
            "두 번째 장 글을 더 짧게.\n사진을 먼저 보여 주기.",
            &[("ppt", "12월 세미나.pptx", (60, 120, 1080, 680)), ("edge", "겨울 온실에 빛을 들이는 법", (1010, 100, 540, 740))],
        ),
        desk(
            -4,
            1265,
            "영수증 정리",
            "택배비 한 건이 빠졌음.\n끝나면 연구실에 보내기.",
            &[("excel", "12월 지출.xlsx", (600, 150, 940, 620)), ("edge", "주문 내역", (60, 90, 620, 760))],
        ),
    ]
}

fn day() -> DayView {
    type Piece<'a> = (usize, f32, f32, &'a str, &'a str, &'a str, &'a [(&'a str, u32)]);
    let pieces: [Piece; 8] = [
        (
            0,
            9.1,
            10.4,
            "word",
            "3장 첫 문단",
            "3장 첫 문단을 쓰던 때",
            &[("토마토 안내서.docx", 62), ("익어 가는 화방.jpg", 11), ("첫 화방 개화.jpg", 5)],
        ),
        (1, 10.4, 11.2, "excel", "기온", "20일 밤 기온을 채우던 때", &[("12월 온실 기록.xlsx", 39), ("오후의 온실.jpg", 9)]),
        (
            0,
            11.2,
            12.0,
            TRELLIS,
            "사진",
            "표지에 쓸 사진을 고르던 때",
            &[("관찰 기록 폴더", 31), ("익어 가는 화방.jpg", 0), ("수확한 열매.jpg", 10), ("토마토 잎.jpg", 7)],
        ),
        (
            2,
            12.9,
            13.8,
            "ppt",
            "둘째 장",
            "두 번째 장 글을 줄이던 때",
            &[("12월 세미나.pptx", 44), ("겨울 온실에 빛을 들이는 법", 10), ("익어 가는 화방.jpg", 0), ("오후의 온실.jpg", 0)],
        ),
        (
            0,
            13.8,
            15.4,
            "word",
            "그림 7 설명",
            "그림 7 아래 설명을 쓰던 때",
            &[
                ("토마토 안내서.docx", 73),
                ("관찰 기록 폴더", 14),
                ("익어 가는 화방.jpg", 9),
                ("수확한 열매.jpg", 0),
                ("어린 모종.jpg", 0),
            ],
        ),
        (
            1,
            15.4,
            16.25,
            "code",
            "그래프",
            "기온 그래프를 그리던 때",
            &[("plot_day.py", 38), ("12월 온실 기록.xlsx", 13), ("오후의 온실.jpg", 0)],
        ),
        (
            2,
            16.25,
            17.1,
            "ppt",
            "읽을 말",
            "발표할 때 읽을 말을 적던 때",
            &[("12월 세미나.pptx", 51), ("어린 모종.jpg", 0), ("토마토 잎.jpg", 0)],
        ),
        (
            0,
            17.1,
            18.4,
            "word",
            "3장 끝 문단",
            "3장 끝 문단을 다듬던 때",
            &[("토마토 안내서.docx", 61), ("수확한 열매.jpg", 0), ("익어 가는 화방.jpg", 17)],
        ),
    ];
    let used = |(name, minutes): &(&str, u32)| Used {
        name: (*name).to_owned(),
        path: name.contains('.').then(|| path_of(name)),
        app: app_of(name).to_owned(),
        minutes: *minutes,
    };
    let work = |(lane, from, to, app, label, sentence, files): Piece| Work {
        lane,
        from,
        to,
        app: app.to_owned(),
        label: label.to_owned(),
        sentence: sentence.to_owned(),
        used: files.iter().map(used).collect(),
    };
    let lanes = ["토마토 안내서", "온실 기록", "세미나 발표"].map(str::to_owned).to_vec();
    DayView { lanes, works: pieces.into_iter().map(work).collect() }
}

fn app_of(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("docx") => "word",
        Some("xlsx") => "excel",
        Some("pptx") => "ppt",
        Some("py") => "code",
        Some("jpg") => "photo",
        _ if name.ends_with("폴더") => TRELLIS,
        _ => "edge",
    }
}

/// Answers like the real engines, from the content of the pictures alone.
pub struct Demo {
    /// Where the icons and photos of the drafts lie. Without it there are none.
    art: Option<PathBuf>,
    photos: HashMap<String, Option<Arc<Picture>>>,
    song: usize,
    finder: Option<(Finder, Receiver<Event>, PathBuf)>,
}

impl Demo {
    pub fn new(art: Option<PathBuf>) -> Demo {
        Demo { art, photos: HashMap::new(), song: 0, finder: None }
    }

    fn photo(&mut self, name: &str, ending: &str, size: Option<(u32, u32)>) -> Option<Arc<Picture>> {
        let art = self.art.as_ref()?;
        let known = format!("{name}.{ending} {size:?}");
        let read = || assets::decoded(&std::fs::read(art.join(format!("{name}.{ending}"))).ok()?, size).ok();
        self.photos.entry(known).or_insert_with(read).clone()
    }

    /// Puts the icons and photos into the state.
    pub fn dress(&mut self, state: &mut State) {
        for (key, _) in APPS {
            if let Some(icon) = self.photo(key, "png", None) {
                state.icons.insert(key.to_owned(), icon);
            }
        }
        for item in &mut state.drawer {
            if item.id == 4 {
                item.pictures = vec![Arc::new(chart())];
                continue;
            }
            item.pictures = item
                .paths
                .iter()
                .filter_map(|path| {
                    let p = self.photo(art_of(path)?, "jpg", Some((112, 90)))?;
                    Some(Arc::new(Picture { width: p.width, height: p.height, pixels: p.pixels.clone() }))
                })
                .collect();
        }
        for app in &mut state.apps {
            app.icon = state.icons.get(&app.key).cloned();
        }
        if let Some(song) = &mut state.song {
            song.cover = self.photo(["cross-s", "green-s", "summer-s"][self.song % 3], "jpg", Some((200, 200)));
        }
        if let Some(edge) = state.icons.get("edge").cloned() {
            state
                .sounds
                .voices
                .iter_mut()
                .filter(|voice| voice.id == "edge")
                .for_each(|voice| voice.look = Look::Picture(edge.clone()));
        }
        for (id, name) in [(2, "truss"), (6, "greenhouse")] {
            if let Some(photo) = self.photo(name, "jpg", Some((160, 120)))
                && let Some(clip) = state.clips.iter_mut().find(|clip| clip.id == id)
            {
                clip.kind = Copied::Picture(photo);
            }
        }
    }

    /// A real index over files that do not exist. It answers within a few milliseconds.
    fn find(&mut self, state: &mut State, text: &str, limit: usize) {
        if self.finder.is_none() {
            let (tell, told) = channel();
            let count = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
            let file = std::env::temp_dir().join(format!("tsuta-win-demo-{}-{count}.index", std::process::id()));
            let report = move |event| drop(tell.send(event));
            let started = Finder::start(&file, vec![Box::new(Papers)], deeds::commands(), report);
            self.finder = started.ok().map(|finder| (finder, told, file));
        }
        let Some((finder, told, _)) = &self.finder else { return };
        let end = Instant::now() + Duration::from_secs(5);
        while finder.state().entries < FILES.len() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
        }
        let id = finder.ask(Ask { text: text.to_owned(), now: state.now, near: None, limit });
        state.find.asked = id;
        while let Ok(event) = told.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if let Event::Answer(answer) = event
                && answer.id == id
            {
                state.find.answer = Some(Arc::from(answer));
                break;
            }
        }
        state.find.known = finder.state().entries;
    }

    fn thumbnails(&mut self, state: &mut State, wanted: Vec<ThumbnailKey>, reply: &mut Reply) {
        // As in Engines, a cached answer (including a miss) needs no new delivery.
        state.thumbnails.retain(|key, _| wanted.contains(key));
        for key in wanted {
            if state.thumbnails.contains_key(&key) {
                continue;
            }
            let picture = art_of(&key.path).and_then(|name| self.photo(name, "jpg", Some((key.edge, key.edge * 3 / 4))));
            state.thumbnails.insert(key, picture);
            reply.change(What::Files);
        }
    }

    fn preview(&mut self, path: &Path, edge: u32) -> Option<Preview> {
        let picture = self.photo(art_of(path)?, "jpg", Some((edge, edge * 2 / 3)))?;
        let facts = Facts { type_name: "JPG".to_owned(), pixels: Some((3600, 2400)), ..Facts::default() };
        Some(Preview { path: path.to_owned(), facts, body: PreviewBody::Picture(picture) })
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        if let Some((finder, _, file)) = self.finder.take() {
            drop(finder);
            let _ = std::fs::remove_file(file);
        }
    }
}

/// The photo of a file of the pictures.
fn art_of(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    FILES.iter().find(|file| file.0 == name && name.ends_with(".jpg")).map(|file| file.1)
}

impl Engine for Demo {
    fn carry_out(&mut self, state: &mut State, command: Command) -> Reply {
        let mut reply = Reply::default();
        if let Some(what) = state.apply(&command) {
            reply.change(what);
        }
        match command {
            Command::ClearDrawer => {
                state.drawer.clear();
                reply.change(What::Drawer);
            }
            Command::RemoveThing(id) => {
                state.drawer.retain(|t| t.id != id);
                reply.change(What::Drawer);
            }
            Command::OrderThing(id, at) => {
                crate::drawer::reorder(&mut state.drawer, id, at);
                reply.change(What::Drawer);
            }
            Command::HoldWork(id, hold) => {
                use tsuta_shell::workspace::link::WorkState;
                if let Some(r) = state.moments.works.iter_mut().find(|r| r.id == id) {
                    r.work.state = if hold { WorkState::Held } else { WorkState::Running };
                    reply.change(What::Moments);
                }
            }
            Command::UndoDeed(id) => {
                state.moments.deeds.retain(|(key, _)| *key != id);
                reply.change(What::Moments);
            }
            Command::Find { text, limit } => {
                self.find(state, &text, limit);
                reply.change(What::Find);
            }
            Command::Thumbnails(wanted) => self.thumbnails(state, wanted, &mut reply),
            Command::Preview(path, edge) => {
                state.preview = self.preview(&path, edge).map(Arc::new);
                reply.change(What::Files);
            }
            Command::Media(wish) => {
                let now = tsuta_ui::layers::now();
                match wish {
                    MediaWish::PlayPause => {
                        if let Some(song) = &mut state.song {
                            song.place = (song.position(now), now);
                            song.playing = !song.playing;
                        }
                    }
                    MediaWish::Next | MediaWish::Previous => {
                        self.song += if wish == MediaWish::Next { 1 } else { SONGS.len() - 1 };
                        state.song = Some(song(self.song));
                        self.dress(state);
                    }
                    MediaWish::Seek(to) => state.song.iter_mut().for_each(|song| song.place = (to, now)),
                }
                reply.change(What::Song);
            }
            Command::TryLayout(layout) => {
                let work = Pixels::new(0, 44, 1600, 856);
                let (side, share) = (state.tidying.main_right, state.tidying.main_share);
                let places = frames_with(layout, work, 12, side, share, &vec![Smallest::default(); state.tidying.windows.len()]);
                state.tidying.frames = Some((layout, places));
                reply.change(What::Tidying);
            }
            Command::KeepOnTop(window, on) => {
                state.tidying.on_top.retain(|known| *known != window);
                if on {
                    state.tidying.on_top.push(window);
                }
                reply.change(What::Tidying);
            }
            Command::Bring(window) => {
                for open in state.apps.iter_mut().flat_map(|app| &mut app.windows) {
                    open.active = open.id == window;
                }
                reply.change(What::Windows);
            }
            Command::PutAway { name, note } => {
                state.desks.insert(0, put_away(state, name, note));
                reply.change(What::Desks);
            }
            Command::ShowDay(date) => {
                // The day before was a shorter one, and there is nothing about all others.
                let mut view = if state.day.days.contains(&date) { day() } else { DayView::default() };
                view.works.truncate(if date == DAY { 8 } else { 4 });
                (state.day.date, state.day.view) = (Some(date), Arc::new(view));
                reply.change(What::Day);
            }
            Command::ForgetDay(date) => {
                state.day.days.retain(|known| *known != date);
                state.day.view = Arc::default();
                reply.change(What::Day);
            }
            _ => {}
        }
        reply
    }

    fn take(&mut self, _: &mut State) -> Reply {
        Reply::default()
    }

    fn minute(&mut self, _: &mut State) -> Reply {
        Reply::default()
    }
}

/// Lists the files of the pictures.
struct Papers;

impl Source for Papers {
    fn run(self: Box<Self>, desk: tsuta_index::Desk) {
        let root = PathBuf::from(FOLDER);
        let mut folders: HashMap<&str, Listing> = HashMap::new();
        for (name, _, (month, day, hour, minute), folder, size) in FILES {
            let changed = Moment { date: Date { month, day, ..DAY }, minute: hour * 60 + minute };
            let details = Details { folder: false, size, modified: when::seconds(changed) };
            folders.entry(folder).or_default().push(&name.encode_utf16().collect::<Vec<_>>(), details);
        }
        let mut top = Listing::default();
        let details = Details { folder: true, size: 0, modified: when::seconds(Moment { date: DAY.plus(-1), minute: 1118 }) };
        for folder in ["온실", "토마토 안내서", "관찰 기록", "세미나"] {
            top.push(&folder.encode_utf16().collect::<Vec<_>>(), details);
        }
        let about = Root { path: root.clone(), names: Vec::new(), distance: 0 };
        let deliver = |delivery| {
            desk.deliver(delivery);
        };
        deliver(Delivery::Roots(vec![about]));
        deliver(Delivery::Begin(vec![root.clone()]));
        deliver(Delivery::Folder(root.clone(), top));
        for (folder, listing) in folders {
            deliver(Delivery::Folder(root.join(folder), listing));
        }
        deliver(Delivery::End);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trellis_words::Language;

    #[test]
    fn the_line_of_the_picture_finds_the_photos_of_last_week() {
        let _turn = crate::words::speak(Language::Korean);
        let mut state = state(true);
        let mut demo = Demo::new(None);
        demo.carry_out(&mut state, Command::Find { text: "지난주 온실 사진".to_owned(), limit: 30 });
        let answer = state.find.answer.as_ref().expect("an answer");
        assert_eq!(answer.total, 6, "{:?}", answer.hits.iter().map(|hit| &hit.name).collect::<Vec<_>>());
    }

    #[test]
    fn the_day_of_the_picture_is_whole() {
        let state = state_of(Some(Screen::Resume), Part::Day, false);
        assert_eq!((state.day.view.works.len(), state.day.view.lanes.len(), state.notes.left()), (8, 3, 5));
        assert_eq!(when::moment((state.desks[0].id / 1000) as i64).minute, 1120);
    }
}
