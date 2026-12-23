//! Sizes, times and file types in words and symbols.

use crate::geometry::Color;
use crate::icons::Icon;
use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;
use trellis_files::api::{FileTime, LocalTime, SectionKind};
use trellis_words::words;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 999.5 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value < 99.95 { format!("{value:.1} {}", UNITS[unit]) } else { format!("{value:.0} {}", UNITS[unit]) }
}

/// Two amounts that share a unit, such as 2.6 / 7.2 GB.
pub fn size_of(done: u64, total: u64) -> String {
    let (part, whole) = (size(done), size(total));
    match (part.split_once(' '), whole.split_once(' ')) {
        (Some((amount, a)), Some((_, b))) if a == b => format!("{amount} / {whole}"),
        _ => format!("{part} / {whole}"),
    }
}

pub use trellis_words::count;

pub fn remaining(time: Duration) -> String {
    let seconds = time.as_secs().max(1);
    match seconds {
        ..60 => (words().seconds_left)(seconds),
        60..3600 => (words().minutes_left)(seconds / 60, seconds % 60),
        _ => (words().hours_left)(seconds / 3600, seconds % 3600 / 60),
    }
}

pub fn duration(time: Duration) -> String {
    let seconds = time.as_secs();
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds % 3600 / 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

pub fn time(time: LocalTime) -> String {
    display_time(time, true)
}

fn display_time(time: LocalTime, detailed: bool) -> String {
    // Compare local calendar days, even when daylight saving makes a day shorter.
    let day = |date: SYSTEMTIME| {
        let mut ticks = FILETIME::default();
        unsafe { windows::Win32::System::Time::SystemTimeToFileTime(&date, &mut ticks).ok()? };
        Some(((u64::from(ticks.dwHighDateTime) << 32) | u64::from(ticks.dwLowDateTime)) / 864_000_000_000)
    };
    let date = SYSTEMTIME { wYear: time.year, wMonth: time.month.into(), wDay: time.day.into(), ..Default::default() };
    let w = words();
    let relative = match day(unsafe { GetLocalTime() }).zip(day(date)).and_then(|(now, then)| now.checked_sub(then)) {
        Some(0) => Some(w.today),
        Some(1) => Some(w.yesterday),
        _ => None,
    };
    (w.date_time)(time.year, time.month, time.day, time.hour, time.minute, relative, detailed)
}

/// Local wall clock time of a file time.
pub fn local(time: FileTime) -> Option<LocalTime> {
    if time.0 == 0 {
        return None;
    }
    let ticks = FILETIME { dwLowDateTime: time.0 as u32, dwHighDateTime: (time.0 >> 32) as u32 };
    let (mut universal, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ticks, &mut universal).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &universal, &mut here).ok()?;
    }
    Some(LocalTime {
        year: here.wYear,
        month: here.wMonth as u8,
        day: here.wDay as u8,
        hour: here.wHour as u8,
        minute: here.wMinute as u8,
        second: here.wSecond as u8,
    })
}

pub fn file_time(value: FileTime) -> String {
    local(value).map(time).unwrap_or_default()
}

pub fn short_time(value: FileTime) -> String {
    local(value).map(|date| display_time(date, false)).unwrap_or_default()
}

/// What stands above a group of files.
pub fn section(kind: &SectionKind) -> String {
    section_in(kind, unsafe { GetLocalTime() }.wYear)
}

fn section_in(kind: &SectionKind, this_year: u16) -> String {
    match kind {
        SectionKind::Folders => words().folder_group.to_owned(),
        SectionKind::Extension(extension) if extension.is_empty() => words().no_extension.to_owned(),
        SectionKind::Extension(extension) => extension.to_uppercase(),
        SectionKind::Today => words().today.to_owned(),
        SectionKind::Yesterday => words().yesterday.to_owned(),
        SectionKind::Week => words().week.to_owned(),
        SectionKind::Month { year, month } if *year == this_year => (words().month)(*month),
        SectionKind::Month { year, month } => (words().month_year)(*year, *month),
        SectionKind::Year(year) => (words().year)(*year),
        SectionKind::Other => words().unknown_date.to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Movie,
    Music,
    Pdf,
    Excel,
    Table,
    Word,
    Slides,
    Hangul,
    Text,
    Code,
    Archive,
    Program,
    Shortcut,
    Font,
    Other,
}

impl Kind {
    pub fn of(name: &OsStr) -> Kind {
        let Some(extension) = Path::new(name).extension() else {
            return Kind::Other;
        };
        match extension.to_string_lossy().to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "heic" | "heif" | "avif"
            | "ico" | "svg" | "svgz" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "orf" | "rw2" | "raf" | "psd" | "jxl" | "jp2" => {
                Kind::Picture
            }
            "mp4" | "mov" | "mkv" | "avi" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "mts" | "m2ts" | "3gp" => Kind::Movie,
            "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma" => Kind::Music,
            "pdf" | "xps" | "oxps" => Kind::Pdf,
            "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" | "cell" => Kind::Excel,
            "csv" | "tsv" | "parquet" | "sav" | "dta" | "jmp" | "sas7bdat" | "rds" | "rdata" => Kind::Table,
            "docx" | "doc" | "docm" | "dot" | "dotx" | "dotm" | "odt" | "rtf" | "epub" => Kind::Word,
            "pptx" | "ppt" | "pptm" | "pps" | "ppsx" | "ppsm" | "potx" | "odp" | "key" => Kind::Slides,
            "hwp" | "hwpx" | "hwt" => Kind::Hangul,
            "txt" | "md" | "markdown" | "log" | "ini" | "cfg" | "conf" | "bib" | "ris" | "nbib" | "enw" | "tex" | "fasta"
            | "fa" | "fastq" | "gff" | "gtf" | "vcf" | "nex" => Kind::Text,
            "py" | "ipynb" | "r" | "rmd" | "qmd" | "rs" | "js" | "ts" | "tsx" | "jsx" | "json" | "jsonl" | "toml" | "yaml"
            | "yml" | "xml" | "html" | "htm" | "css" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "kt" | "go" | "rb" | "php"
            | "sql" | "sh" | "ps1" | "psm1" | "bat" | "cmd" | "ahk" | "lua" | "m" | "jl" | "sas" | "do" | "swift" => Kind::Code,
            "zip" | "7z" | "rar" | "tar" | "tgz" | "gz" | "bz2" | "xz" | "zst" | "alz" | "egg" | "iso" | "cab" | "cbz"
            | "jar" | "apk" | "jwpub" => Kind::Archive,
            "exe" | "msi" | "msix" | "appx" | "dll" | "sys" | "com" | "scr" => Kind::Program,
            "lnk" | "url" | "website" => Kind::Shortcut,
            "ttf" | "otf" | "ttc" | "woff" | "woff2" => Kind::Font,
            _ => Kind::Other,
        }
    }

    /// Whether the content itself, or an icon of its own, is worth asking for.
    pub fn has_thumbnail(self) -> bool {
        matches!(self, Kind::Picture | Kind::Movie | Kind::Pdf | Kind::Program | Kind::Shortcut)
    }

    /// The symbol drawn on the page, and its colour on light and dark glass.
    pub fn symbol(self) -> (Icon, Color, Color) {
        let (icon, light, dark) = match self {
            Kind::Picture => (Icon::Picture, 0x2E7D4F, 0x93E8B1),
            Kind::Movie => (Icon::Movie, 0x7A4BB0, 0xC9A7F2),
            Kind::Music => (Icon::Music, 0xB23A78, 0xF2A3C7),
            Kind::Pdf => (Icon::Pdf, 0xC93A2B, 0xFF9C8F),
            Kind::Excel => (Icon::Excel, 0x16803C, 0x7FE0A0),
            Kind::Table => (Icon::Sheet, 0x2A8A45, 0x9ADFA8),
            Kind::Word => (Icon::Word, 0x2B5FC2, 0x9DBEFF),
            Kind::Slides => (Icon::Slides, 0xC8551B, 0xFFB38A),
            Kind::Hangul => (Icon::Hangul, 0x1F7FB8, 0x8FD2F7),
            Kind::Text => (Icon::TextLines, 0x4A5A52, 0xC3D3CC),
            Kind::Code => (Icon::Code, 0x3D6A8A, 0xA5CCE6),
            Kind::Archive => (Icon::Archive, 0x8A6A1F, 0xE8CB85),
            Kind::Program => (Icon::Program, 0x4A5A52, 0xC3D3CC),
            Kind::Shortcut => (Icon::Link, 0x4A5A52, 0xC3D3CC),
            Kind::Font => (Icon::Letter, 0x4A5A52, 0xC3D3CC),
            Kind::Other => (Icon::Page, 0x5A675F, 0x9DB2A9),
        };
        (icon, Color::rgb(light), Color::rgb(dark))
    }
}

/// Splits a file name in front of its extension, as when renaming.
pub fn stem_length(name: &str) -> usize {
    match name.rfind('.') {
        Some(dot) if dot > 0 => dot,
        _ => name.len(),
    }
}

/// Where in a file something stands, as people count.
pub fn place(name: &OsStr, page: Option<u32>, line: Option<u32>) -> String {
    let kind = Kind::of(name);
    let from_one = |number: u32| count(u64::from(number) + 1);
    // These are divided into pages only for the preview.
    let flows = Path::new(name).extension().is_some_and(|extension| extension.eq_ignore_ascii_case("epub"));
    match (page, line) {
        (Some(0), Some(row)) if matches!(kind, Kind::Excel | Kind::Table) => (words().row)(&from_one(row)),
        (Some(sheet), Some(row)) if kind == Kind::Excel => (words().sheet_row)(&from_one(sheet), &from_one(row)),
        (Some(page), None) if kind == Kind::Slides => (words().slide)(&from_one(page)),
        (Some(page), None) if matches!(kind, Kind::Word | Kind::Hangul | Kind::Pdf) && !flows => (words().page)(&from_one(page)),
        (None, Some(line)) if kind != Kind::Pdf => (words().line)(&from_one(line)),
        _ => String::new(),
    }
}

/// Splits Hangul into the keys that type it, so half typed words match. Other letters become lower case.
pub fn keystrokes(text: &str) -> String {
    const FIRST: [&str; 19] =
        ["ㄱ", "ㄲ", "ㄴ", "ㄷ", "ㄸ", "ㄹ", "ㅁ", "ㅂ", "ㅃ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅉ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ"];
    const MIDDLE: [&str; 21] = [
        "ㅏ", "ㅐ", "ㅑ", "ㅒ", "ㅓ", "ㅔ", "ㅕ", "ㅖ", "ㅗ", "ㅗㅏ", "ㅗㅐ", "ㅗㅣ", "ㅛ", "ㅜ", "ㅜㅓ", "ㅜㅔ", "ㅜㅣ", "ㅠ",
        "ㅡ", "ㅡㅣ", "ㅣ",
    ];
    const LAST: [&str; 28] = [
        "", "ㄱ", "ㄲ", "ㄱㅅ", "ㄴ", "ㄴㅈ", "ㄴㅎ", "ㄷ", "ㄹ", "ㄹㄱ", "ㄹㅁ", "ㄹㅂ", "ㄹㅅ", "ㄹㅌ", "ㄹㅍ", "ㄹㅎ", "ㅁ",
        "ㅂ", "ㅂㅅ", "ㅅ", "ㅆ", "ㅇ", "ㅈ", "ㅊ", "ㅋ", "ㅌ", "ㅍ", "ㅎ",
    ];
    let mut keys = String::with_capacity(text.len() * 2);
    for letter in crate::canvas::composed(text).chars() {
        match letter {
            '가'..='힣' => {
                let index = letter as usize - '가' as usize;
                keys.push_str(FIRST[index / 588]);
                keys.push_str(MIDDLE[index % 588 / 28]);
                keys.push_str(LAST[index % 28]);
            }
            'ㅘ' => keys.push_str("ㅗㅏ"),
            'ㅙ' => keys.push_str("ㅗㅐ"),
            'ㅚ' => keys.push_str("ㅗㅣ"),
            'ㅝ' => keys.push_str("ㅜㅓ"),
            'ㅞ' => keys.push_str("ㅜㅔ"),
            'ㅟ' => keys.push_str("ㅜㅣ"),
            'ㅢ' => keys.push_str("ㅡㅣ"),
            _ => keys.extend(letter.to_lowercase()),
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_well() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(6_081_740), "5.8 MB");
        assert_eq!(size(442_381_631_488), "412 GB");
        assert_eq!(size_of(2_791_728_742, 7_730_941_133), "2.6 / 7.2 GB");
        assert_eq!(count(1_234_567), "1,234,567");
    }

    #[test]
    fn every_step_of_typing_a_korean_word_matches_it() {
        let name = keystrokes("과실 성숙");
        for step in ["ㄱ", "고", "과", "괏", "과시", "과실", "과실 ", "과실 ㅅ"] {
            assert!(name.starts_with(&keystrokes(step)), "{step}");
        }
        assert!(!name.starts_with(&keystrokes("개")));
    }

    #[test]
    fn groups_have_short_names() {
        trellis_words::Language::Korean.select();
        let name = |kind| section_in(&kind, 2026);
        assert_eq!(name(SectionKind::Extension("hwpx".to_owned())), "HWPX");
        assert_eq!(name(SectionKind::Extension(String::new())), "확장자 없음");
        assert_eq!(name(SectionKind::Month { year: 2026, month: 11 }), "11월");
        assert_eq!(name(SectionKind::Month { year: 2025, month: 12 }), "2025년 12월");
    }

    #[test]
    fn extensions() {
        assert_eq!(stem_length("과실_03.jpg"), "과실_03".len());
        assert_eq!(stem_length(".gitignore"), ".gitignore".len());
        assert_eq!(Kind::of(OsStr::new("스캔.TIF")), Kind::Picture);
    }
}
