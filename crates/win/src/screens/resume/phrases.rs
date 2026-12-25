//! Texts of this screen in Korean and English. Those of the pictures are kept as they are there.

use super::view::{has_ending, is_browser, stem};
use crate::words::{self, either, is_korean};
use std::path::Path;
use tsuta_index::{Date, Moment};
use tsuta_shell::workspace::desks::Certainty;

macro_rules! phrases {
    ($($name:ident: $korean:literal, $english:literal;)+) => {
        $(pub fn $name() -> &'static str { either($korean, $english) })+
    };
}

phrases! {
    // Desks.
    note: "나에게 남긴 말", "A note to myself";
    note_hint: "돌아왔을 때 읽을 말을 적어 두세요", "Write what you want to read when you return";
    lay_out: "다시 열기", "Open again";
    write_note: "남길 말 적기", "Write a note";
    edited: "다 고쳤어요", "Done";
    put_away: "지금 책상 저장", "Save this desk";
    putting_away: "지금 책상", "This desk";
    new_desk: "새 책상", "New desk";
    keep: "저장", "Save";
    never_mind: "그만두기", "Never mind";
    name_hint: "책상 이름", "Name of the desk";
    name: "이름 바꾸기", "Change the name";
    rename: "이름 바꾸기", "Rename";
    delete: "삭제", "Delete";
    remove: "이 책상 지우기", "Delete this desk";
    undo: "되돌리기", "Undo";
    tick_one: "창을 골라 주세요", "Choose a window";
    exact: "그대로 열려요", "Opens as it was";
    likely: "아마 이 파일이에요", "Probably this file";
    program_only: "프로그램만 열려요", "Only the program opens";
    missing: "파일을 찾을 수 없어요", "The file is not there";
    no_desk: "아직 저장한 책상이 없어요", "No desk has been saved yet";
    no_desk_more: "지금 열린 창과 자리를 저장해 두면 나중에 그대로 다시 열어 드려요",
        "Save the open windows with their places, and they open again later just as they were";
    no_window: "열린 창이 없어요", "No window is open";
    earlier_desks: "앞의 책상 보기", "Newer desks";
    later_desks: "뒤의 책상 보기", "Older desks";
    folder_words: " 폴더", " folder";

    // The day.
    today: "오늘의 덩굴", "Vine of the day";
    stays: "이 PC에만 남고 30일 뒤에 지워져요", "Stays on this PC and goes after 30 days";
    paused: "기록을 잠시 멈췄어요", "Recording is paused";
    record: "활동 기록", "Record the day";
    desks: "두고 간 책상", "Saved desks";
    away: "자리 비움", "Away";
    away_long: "자리를 비운 시간이에요", "You were away";
    go_back: "그때 책상으로 열기", "Open that desk";
    files_only: "파일만 열기", "Open the files only";
    forget: "이날 기록 지우기", "Forget this day";
    forget_ask: "이날 기록을 모두 지울까요?", "Delete everything of this day?";
    forget_yes: "지우기", "Delete";
    forget_no: "그대로 두기", "Keep it";
    handle: "하루 살펴보기", "Move through the day";
    off: "하루를 덩굴로 이어 드려요", "Your day can grow into a vine";
    off_keeps: "켜 두면 앞에 둔 창의 이름과 시각을 적어서 오늘 한 일을 다시 찾아 드려요.",
        "When it is on, the names and times of the windows in front are written down, so you find your work again.";
    off_stays: "기록은 이 PC에만 남고 30일 뒤에 지워져요.", "The record stays on this PC and is deleted after 30 days.";
    turn_on: "기록 켜기", "Start recording";
    begins: "창을 몇 분 쓰면 여기에 잎이 하나씩 달려요", "After a few minutes of work the first leaf appears here";
    nothing_then: "이날은 기록이 없어요", "Nothing was recorded on this day";
    the_rest: "그 밖의 일", "Everything else";

    // Names of programs.
    terminal: "터미널", "Terminal";
    explorer: "파일 탐색기", "Explorer";
    hangul: "한글", "Hangul";
}

pub fn certainty(known: Certainty) -> &'static str {
    match known {
        Certainty::Exact => exact(),
        Certainty::Likely => likely(),
        Certainty::ProgramOnly => program_only(),
    }
}

/// How many windows will be laid out.
pub fn lay_out_some(count: usize, of: usize) -> String {
    match (count, is_korean()) {
        (0, _) => tick_one().to_owned(),
        (count, _) if count == of => lay_out().to_owned(),
        (count, true) => format!("{count}개만 다시 열기"),
        (count, false) => format!("Open {count} of {of}"),
    }
}

pub fn open_windows(count: usize) -> String {
    match (count, is_korean()) {
        (0, _) => no_window().to_owned(),
        (count, true) => format!("열린 창 {count}개"),
        (1, false) => "1 open window".to_owned(),
        (count, false) => format!("{count} open windows"),
    }
}

pub fn removed(name: &str) -> String {
    if is_korean() { format!("‘{name}’ 책상을 지웠어요") } else { format!("Deleted “{name}”") }
}

fn part_of_day(hour: u16) -> &'static str {
    match hour {
        0..=5 => "새벽",
        6..=11 => "오전",
        12..=17 => "오후",
        18..=20 => "저녁",
        _ => "밤",
    }
}

/// 어제, 화요일 or 12월 3일, as seen from today.
pub fn day(date: Date, today: Date) -> String {
    match (today.days() - date.days(), is_korean()) {
        (0, _) => either("오늘", "Today").to_owned(),
        (1, _) => either("어제", "Yesterday").to_owned(),
        (2..=6, true) => format!("{}요일", words::weekday(date)),
        (2..=6, false) => FULL_DAYS[usize::from(date.weekday()) % 7].to_owned(),
        _ => words::day(date),
    }
}

const FULL_DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// 어제 저녁 6:40, below the picture of a desk.
pub fn when_short(then: Moment, today: Date) -> String {
    if !is_korean() {
        return format!("{} {}", day(then.date, today), words::clock(then.minute));
    }
    let (hour, minute) = (then.minute / 60, then.minute % 60);
    format!("{} {} {}:{minute:02}", day(then.date, today), part_of_day(hour), (hour + 11) % 12 + 1)
}

/// 어제 저녁 6시 40분에 저장했어요.
pub fn when_long(then: Moment, today: Date) -> String {
    if !is_korean() {
        return format!("Saved {} at {}", lower_day(then.date, today), words::clock(then.minute));
    }
    let (hour, minute) = (then.minute / 60, then.minute % 60);
    let minute = if minute == 0 { String::new() } else { format!(" {minute}분") };
    format!("{} {} {}시{minute}에 저장했어요", day(then.date, today), part_of_day(hour), (hour + 11) % 12 + 1)
}

fn lower_day(date: Date, today: Date) -> String {
    match today.days() - date.days() {
        0 | 1 => day(date, today).to_lowercase(),
        _ => format!("on {}", day(date, today)),
    }
}

/// The name a new desk begins with.
pub fn new_name(now: Moment) -> String {
    if is_korean() {
        format!("{} {}의 책상", words::day(now.date), part_of_day(now.minute / 60))
    } else {
        format!("Desk of {}", words::day(now.date))
    }
}

/// 오늘은 세 가지 일을 오갔어요.
pub fn title_of_day(date: Date, today: Date, kinds: usize) -> String {
    if !is_korean() {
        let (day, was) = (day(date, today), if date == today { "has been" } else { "was" });
        return match kinds {
            0 => format!("{day} is still empty"),
            1 => format!("{day} {was} about one thing"),
            kinds => format!("{day} went between {} things", NUMBERS[kinds.min(NUMBERS.len() - 1)]),
        };
    }
    let day = match today.days() - date.days() {
        0 | 1 => format!("{}는", day(date, today)).replace("오늘는", "오늘은"),
        _ => format!("{}에는", day(date, today)),
    };
    match kinds {
        0 => format!("{day} 아직 기록이 없어요"),
        1 => format!("{day} 한 가지 일을 했어요"),
        kinds => format!("{day} {} 가지 일을 오갔어요", ["", "한", "두", "세", "네", "다섯", "여섯"][kinds.min(6)]),
    }
}

const NUMBERS: [&str; 7] = ["no", "one", "two", "three", "four", "five", "six"];

/// 8시간 24분 동안 7번 옮겨 다녔어요.
pub fn length_of_day(minutes: u32, moves: usize) -> String {
    let length = words::length(minutes);
    match (is_korean(), moves) {
        (true, 0) => format!("{length} 동안 이어 갔어요"),
        (true, moves) => format!("{length} 동안 {moves}번 옮겨 다녔어요"),
        (false, 0) => format!("{length} without a change"),
        (false, 1) => format!("{length} with one change"),
        (false, moves) => format!("{length} with {moves} changes"),
    }
}

/// ‘토마토 안내서’를 쓰던 때.
pub fn doing(name: &str, path: Option<&Path>, program: &str) -> String {
    let ending = path.and_then(Path::extension).map(|ending| ending.to_string_lossy().to_lowercase());
    let ending = ending.or_else(|| has_ending(name).then(|| name.rsplit('.').next().unwrap_or_default().to_lowercase()));
    let what = stem(name);
    let korean = is_korean();
    match super::faces::kind_of_file(ending.as_deref().unwrap_or_default()) {
        super::faces::Kind::Photo if korean => format!("‘{what}’ 사진을 보던 때"),
        super::faces::Kind::Photo => format!("Looking at “{what}”"),
        super::faces::Kind::Code if korean => format!("‘{name}’{} 고치던 때", object(name)),
        super::faces::Kind::Code => format!("Working on “{name}”"),
        super::faces::Kind::Plain if is_browser(program) && korean => format!("‘{what}’{} 보던 때", object(what)),
        super::faces::Kind::Plain if is_browser(program) => format!("Reading “{what}”"),
        _ if korean => format!("‘{what}’{} 쓰던 때", object(what)),
        _ => format!("Working on “{what}”"),
    }
}

/// 을 or 를 behind a word. Letters that are not Hangul are read as they usually sound.
fn object(word: &str) -> &'static str {
    let last = word.chars().rev().find(|letter| letter.is_alphanumeric());
    let closed = match last {
        Some(letter @ '가'..='힣') => !(letter as u32 - 0xAC00).is_multiple_of(28),
        Some(letter) => "bcklmnpt013678".contains(letter.to_ascii_lowercase()),
        None => false,
    };
    if closed { "을" } else { "를" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trellis_words::Language;

    const TODAY: Date = Date { year: 2026, month: 12, day: 24 };

    fn then(day: u8, minute: u16) -> Moment {
        Moment { date: Date { day, ..TODAY }, minute }
    }

    #[test]
    fn times_read_like_in_the_picture() {
        let _turn = words::speak(Language::Korean);
        assert_eq!(when_long(then(23, 1120), TODAY), "어제 저녁 6시 40분에 저장했어요");
        assert_eq!(when_short(then(23, 1120), TODAY), "어제 저녁 6:40");
        assert_eq!(when_short(then(22, 972), TODAY), "화요일 오후 4:12");
        assert_eq!(when_short(then(21, 690), TODAY), "월요일 오전 11:30");
        assert_eq!(when_short(then(20, 1265), TODAY), "일요일 밤 9:05");
        assert_eq!(when_long(then(3, 720), TODAY), "12월 3일 오후 12시에 저장했어요");
        assert_eq!(title_of_day(TODAY, TODAY, 3), "오늘은 세 가지 일을 오갔어요");
        assert_eq!(title_of_day(then(23, 0).date, TODAY, 1), "어제는 한 가지 일을 했어요");
        assert_eq!(title_of_day(then(21, 0).date, TODAY, 5), "월요일에는 다섯 가지 일을 오갔어요");
        assert_eq!(length_of_day(504, 7), "8시간 24분 동안 7번 옮겨 다녔어요");
        assert_eq!(lay_out_some(3, 4), "3개만 다시 열기");
    }

    #[test]
    fn sentences_choose_the_right_ending() {
        let _turn = words::speak(Language::Korean);
        assert_eq!(doing("12월 온실 기록.xlsx", None, "excel.exe"), "‘12월 온실 기록’을 쓰던 때");
        assert_eq!(doing("화방.jpg", None, "photos.exe"), "‘화방’ 사진을 보던 때");
        assert_eq!(doing("plot_day.py", None, "code.exe"), "‘plot_day.py’를 고치던 때");
        assert_eq!(doing("겨울 온실", None, "msedge.exe"), "‘겨울 온실’을 보던 때");
        assert_eq!(doing("Slack", None, "slack.exe"), "‘Slack’을 쓰던 때");
    }

    #[test]
    fn english_is_whole() {
        let _turn = words::speak(Language::English);
        assert_eq!(when_long(then(23, 1120), TODAY), "Saved yesterday at 6:40 PM");
        assert_eq!(when_long(then(22, 1120), TODAY), "Saved on Tuesday at 6:40 PM");
        assert_eq!(title_of_day(TODAY, TODAY, 3), "Today went between three things");
        assert_eq!(open_windows(1), "1 open window");
        assert_eq!(doing("화방.jpg", None, "photos.exe"), "Looking at “화방”");
    }
}
