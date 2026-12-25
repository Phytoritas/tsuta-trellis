//! What a font costs that travels with the program. One choice in each run, because Windows keeps what it has read.
//!     measure_font [plain|packed|stored=<file>,<file>…] [weights=400,500,700] [picture=<file.ppm>]
//! Without files the installed font is used. Files are mapped as the program file is, so that plain ones cost what
//! they would cost inside it.

use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::time::Instant;
use trellis_words::Language;
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::fonts::FontFile;
use tsuta_ui::geometry::{Color, Rect};
use tsuta_ui::graphics::Device;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::Result;

const LINES: [&str; 6] = [
    "오후 2:24 12월 24일 목요일, 서울 맑음 9°",
    "작업 이어하기, 클립보드, 메모, 일정, 풍경 소리",
    "온실 사진 최종 수정본 (3).jpg 12.4 MB",
    "뷁뷃 쌃 똠방각하 펲시 꽯 봟 샾 녘 힣",
    "The quick brown fox jumps over 0123456789",
    "漢字 かな → ★ é ß",
];

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| arguments.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    let weights: Vec<Weight> = option("weights")
        .unwrap_or("400,500,700")
        .split(',')
        .map(|weight| match weight {
            "400" => Weight::Regular,
            "500" => Weight::Medium,
            "600" => Weight::Semibold,
            _ => Weight::Bold,
        })
        .collect();
    let list = |name| option(name).into_iter().flat_map(|files| files.split(',')).map(PathBuf::from).collect::<Vec<_>>();
    let (plain, packed, stored) = (list("plain"), list("packed"), list("stored"));
    let mut files: Vec<FontFile> = plain.iter().map(|path| FontFile::Plain(mapped(path))).collect();
    files.extend(packed.iter().map(|path| FontFile::Packed(mapped(path))));
    files.extend(stored.iter().map(|path| FontFile::Stored(path)));

    Language::Korean.select();
    let mut canvas = Canvas::new(Device::quick()?)?;
    // What the first text of all costs does not belong to the font.
    paint(&mut canvas, &["Consolas"], &[Weight::Regular], true)?;
    let before = private();
    let start = Instant::now();
    if !files.is_empty() {
        canvas.use_korean_font(&files)?;
    }
    let (ready, opened) = (start.elapsed(), private());
    let start = Instant::now();
    paint(&mut canvas, &LINES[..3], &weights, false)?;
    let (first, screens) = (start.elapsed(), private());
    let start = Instant::now();
    // Every syllable once, as a long list of names would bring them in time.
    let all: Vec<char> = ('가'..='힣').collect();
    let rows: Vec<String> = all.chunks(40).map(|row| row.iter().collect()).collect();
    for rows in rows.chunks(24) {
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        paint(&mut canvas, &rows, &weights[..1], false)?;
    }
    println!(
        "ready {:5.1} ms  first screen {:5.1} ms  private MB: opened {:+.2}  a screen {:+.2}  every syllable {:+.2} ({:.0} ms)",
        ready.as_secs_f64() * 1e3,
        first.as_secs_f64() * 1e3,
        opened - before,
        screens - before,
        private() - before,
        start.elapsed().as_secs_f64() * 1e3,
    );
    if let Some(path) = option("picture") {
        let picture = paint(&mut canvas, &LINES, &weights, false)?;
        let mut bytes = format!("P6 {} {} 255\n", picture.width, picture.height).into_bytes();
        bytes.extend(picture.pixels.as_chunks::<4>().0.iter().flat_map(|[b, g, r, _]| [*r, *g, *b]));
        std::fs::write(path, bytes).expect("cannot write the picture");
    }
    Ok(())
}

fn paint(canvas: &mut Canvas, lines: &[&str], weights: &[Weight], fixed: bool) -> Result<trellis_files::api::Picture> {
    let height = (lines.len() * weights.len()) as f32 * 24.0 + 16.0;
    canvas.picture_of((1400, (height * 2.0) as u32), 2.0, |canvas| {
        canvas.fill(Rect::new(0.0, 0.0, 700.0, height), Color::rgb(0xffffff));
        let mut y = 8.0;
        for line in lines {
            for weight in weights {
                let style = Style { fixed, ..Style::new(13.5, *weight) };
                canvas.text(line, Rect::new(12.0, y, 680.0, 24.0), style, Color::rgb(0x20302a));
                y += 24.0;
            }
        }
    })
}

fn mapped(path: &std::path::Path) -> &'static [u8] {
    let file = File::open(path).expect("cannot open the font");
    let length = file.metadata().expect("no length").len() as usize;
    unsafe {
        let section = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, None);
        let view = MapViewOfFile(section.expect("cannot map the font"), FILE_MAP_READ, 0, 0, 0);
        assert!(!view.Value.is_null(), "cannot map the font");
        std::slice::from_raw_parts(view.Value.cast(), length)
    }
}

fn private() -> f64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&counters) as u32;
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    counters.PrivateUsage as f64 / 1048576.0
}
