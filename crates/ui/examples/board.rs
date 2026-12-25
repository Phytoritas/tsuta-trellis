//! Draws a board with everything Tsuta Win is made of into picture files, without a window. For comparing the look
//! with the approved pictures. Usage
//!     board <folder> [scale=2] [wall=picture]
//! The folder gets light.png and dark.png, and every folder and start mark by itself at 512 pixels.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use trellis_files::api::Picture;
use trellis_words::Language;
use tsuta_ui::canvas::{Align, Canvas, Shade, Style, Weight};
use tsuta_ui::desk::{BAR_HEIGHT, Ground, ROW_RADIUS};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::graphics::Device;
use tsuta_ui::icons::Icon;
use tsuta_ui::outline::{Corner, Stem};
use tsuta_ui::theme::{DESK_DARK, DESK_LIGHT, Desk};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Result};

const SIZE: (f32, f32) = (1180.0, 860.0);
const SIDES: [f32; 5] = [16.0, 24.0, 32.0, 48.0, 96.0];

fn main() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let folder = PathBuf::from(arguments.first().expect("the first argument is the folder for the pictures"));
    let option = |name: &str| arguments.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    let scale: f32 = option("scale").map_or(2.0, |scale| scale.parse().expect("invalid scale"));
    std::fs::create_dir_all(&folder).expect("cannot create the folder");
    Language::Korean.select();

    let images: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    let mut canvas = Canvas::new(Device::new()?)?;
    let wall = match option("wall") {
        Some(path) => load(&images, path)?,
        None => meadow(),
    };
    for (name, desk) in [("light", &DESK_LIGHT), ("dark", &DESK_DARK)] {
        let file = folder.join(format!("{name}.png"));
        draw(&images, &mut canvas, SIZE, scale, &file, |canvas| board(canvas, desk, &wall))?;
    }
    let folders = Tone::ALL.map(|tone| (format!("{tone:?}"), Emblem::Folder(tone)));
    let marks = [("Mark".to_owned(), Emblem::Mark), ("Mark-Dusk".to_owned(), Emblem::MarkDusk)];
    for (name, emblem) in folders.into_iter().chain(marks) {
        let area = Rect::new(0.0, 0.0, 512.0, 512.0);
        draw(&images, &mut canvas, (512.0, 512.0), 1.0, &folder.join(format!("{name}.png")), |canvas| {
            canvas.emblem(emblem, area, 1.0);
        })?;
    }
    Ok(())
}

fn board(canvas: &mut Canvas, desk: &Desk, wall: &Arc<Picture>) {
    canvas.picture(wall, Rect::new(0.0, 0.0, SIZE.0, SIZE.1), 0.0, 1.0);
    bar(canvas, desk);
    emblems(canvas, desk, Rect::new(32.0, 76.0, 700.0, 520.0));
    parts(canvas, desk, wall, Rect::new(756.0, 76.0, 392.0, 520.0));
    find(canvas, desk, Rect::new(32.0, 624.0, 700.0, 204.0));
    note(canvas, desk, Rect::new(756.0, 624.0, 392.0, 204.0));
}

fn start_mark(desk: &Desk) -> Emblem {
    if desk.theme.dark { Emblem::MarkDusk } else { Emblem::Mark }
}

fn bar(canvas: &mut Canvas, desk: &Desk) {
    let area = Rect::new(0.0, 0.0, SIZE.0, BAR_HEIGHT);
    canvas.bar_ground(area, desk, Ground::Glass, true);
    let text = Style::new(13.0, Weight::Semibold).tracked(-0.012).tabular();
    let soft = Style { weight: Weight::Regular, ..text };
    canvas.icon(Icon::Sun, Rect::new(22.0, 13.0, 18.0, 18.0), 1.5, desk.ink);
    canvas.text("7°", Rect::new(48.0, 0.0, 30.0, BAR_HEIGHT), text, desk.ink);
    canvas.text("서울 맑음", Rect::new(70.0, 0.0, 80.0, BAR_HEIGHT), soft, desk.ink_soft);
    let open = Rect::new(150.0, 5.0, 124.0, 34.0);
    canvas.round(open, ROW_RADIUS, desk.band);
    canvas.icon(Icon::Clock, Rect::new(160.0, 13.0, 18.0, 18.0), 1.5, desk.ink);
    canvas.text("작업 이어하기", Rect::new(186.0, 5.0, 90.0, 34.0), text, desk.ink);
    canvas.emblem(start_mark(desk), Rect::new(560.0, 8.0, 27.0, 27.0), 1.0);
    canvas.emblem(Emblem::Folder(Tone::Jade), Rect::new(602.0, 8.0, 28.0, 28.0), 1.0);
    canvas.round(Rect::new(611.5, 38.0, 9.0, 3.0), 2.0, desk.accent);
    for (index, (name, part)) in [("CPU 18", 0.18), ("RAM 46", 0.46), ("GPU 9", 0.09)].into_iter().enumerate() {
        let x = 820.0 + index as f32 * 84.0;
        canvas.gauge(Point { x, y: 22.0 }, part, desk);
        let area = Rect::new(x + 18.0, 0.0, 60.0, BAR_HEIGHT);
        canvas.text(name, area, Style::new(12.0, Weight::Regular).tabular(), desk.ink_soft);
    }
    canvas.text("오후 6:24", Rect::new(1076.0, 0.0, 88.0, BAR_HEIGHT), text.aligned(Align::Right), desk.ink);
}

fn emblems(canvas: &mut Canvas, desk: &Desk, area: Rect) {
    canvas.pane(area, desk, Ground::Glass);
    let title = Style::new(22.0, Weight::Bold).tracked(-0.045);
    canvas.text("폴더와 시작 단추", Rect::new(area.x + 28.0, area.y + 18.0, 400.0, 32.0), title, desk.ink);
    let mut y = area.y + 62.0;
    for side in SIDES {
        let step = (area.w - 56.0) / 9.0;
        let all = Tone::ALL.map(Emblem::Folder).into_iter().chain([start_mark(desk)]);
        for (index, emblem) in all.enumerate() {
            // The largest ones overlap a little, like cards in a hand.
            let x = area.x + 28.0 + index as f32 * step + (step - side) / 2.0;
            canvas.emblem(emblem, Rect::new(x, y, side, side), 1.0);
        }
        y += side + 14.0;
    }
    y += 6.0;
    // Three columns, the way Trellis opens them.
    let row = Style::new(14.0, Weight::Regular).tracked(-0.012);
    let column = |index: f32| area.x + 28.0 + index * 216.0;
    let entry = |x: f32, line: f32| Rect::new(x, y + line * 36.0, 196.0, 36.0);
    let (first, second) = (entry(column(0.0), 2.0), entry(column(1.0), 0.0));
    let files = [entry(column(2.0), 1.0), entry(column(2.0), 3.0)];
    for (from, to) in [(first, vec![second]), (second, files.to_vec())] {
        let ends: Vec<Rect> = to.iter().map(|end| end.inset(6.0, 0.0)).collect();
        canvas.stem(from.inset(6.0, 0.0), &ends, Stem { width: 9.0, ..Stem::BAND }, desk.band);
    }
    for open in [first, second].into_iter().chain(files) {
        canvas.round(open, 7.0, desk.band);
    }
    canvas.round(files[1], 7.0, desk.chosen);
    let names = [
        ["토마토 안내서", "온실 센서", "실험 노트", "연구 자료"],
        ["원고", "사진", "관찰 일지", "데이터"],
        ["꽃", "모종", "관찰 기록", "잎"],
    ];
    for (index, names) in names.into_iter().enumerate() {
        for (line, name) in names.into_iter().enumerate() {
            let area = entry(column(index as f32), line as f32);
            let chosen = area == files[1];
            let ink = if chosen { desk.chosen_ink } else { desk.ink };
            canvas.emblem(
                Emblem::Folder(Tone::ALL[(index * 3 + line) % 8]),
                Rect::new(area.x + 11.0, area.y + 7.0, 22.0, 22.0),
                1.0,
            );
            let open = area == first || area == second || files.contains(&area);
            let style = if open { Style { weight: Weight::Semibold, ..row } } else { row };
            canvas.text(name, Rect::new(area.x + 43.0, area.y, 120.0, 36.0), style, ink);
            let arrow = Rect::new(area.right() - 25.0, area.y + 12.0, 12.0, 12.0);
            canvas.icon(Icon::Right, arrow, 1.0, if chosen { ink } else { desk.ink_faint });
        }
    }
}

fn parts(canvas: &mut Canvas, desk: &Desk, wall: &Arc<Picture>, area: Rect) {
    canvas.pane(area, desk, Ground::Solid);
    let (x, width) = (area.x + 26.0, area.w - 52.0);
    canvas.picture(wall, Rect::new(x, area.y + 26.0, 150.0, 100.0), 9.0, 1.0);
    // A light around what is chosen.
    let chosen = Rect::new(x + 178.0, area.y + 26.0, 150.0, 100.0);
    canvas.shade(chosen, 9.0, Shade { down: 0.0, blur: 26.0, grow: 2.0, color: desk.accent.alpha(0.75) });
    canvas.clipped_round(chosen, 9.0, |canvas| {
        canvas.picture(wall, chosen, 0.0, 1.0);
        let name = Rect::new(chosen.x, chosen.bottom() - 30.0, chosen.w, 30.0);
        canvas.fill(name, Color::rgb(0x04160F).alpha(0.6));
        canvas.text("덩굴 길.jpg", name.inset(12.0, 0.0), Style::new(13.0, Weight::Semibold), Color::rgb(0xFFFFFF));
    });
    canvas.outline(chosen.inset(-2.0, -2.0), 11.0, 2.0, desk.accent);
    let text = Style::new(15.0, Weight::Semibold).tracked(-0.025);
    let mut y = area.y + 152.0;
    for (name, part) in [("사진 위에 고정", 1.0), ("화면 공유 모드", 0.0), ("움직이는 중", 0.5)] {
        canvas.text(name, Rect::new(x, y, 200.0, 40.0), text, desk.ink);
        canvas.switch(Rect::new(x + width - 34.0, y + 10.0, 34.0, 20.0), part, desk);
        y += 40.0;
        canvas.fill(Rect::new(x, y - 0.5, width, 1.0), desk.line);
    }
    y += 14.0;
    canvas.slider(Rect::new(x, y, width, 20.0), 0.62, desk);
    y += 40.0;
    for (index, part) in [0.0, 0.18, 0.64, 1.0].into_iter().enumerate() {
        let center = Point { x: x + 30.0 + index as f32 * 88.0, y: y + 28.0 };
        canvas.ring(center, 24.0, 4.0, part, desk.fill_strong, desk.accent);
        let label = format!("{:.0}%", part * 100.0);
        let place = Rect::new(center.x - 24.0, y + 8.0, 48.0, 40.0);
        canvas.text(&label, place, Style::new(13.0, Weight::Semibold).aligned(Align::Center).tabular(), desk.ink);
    }
    y += 76.0;
    let go = Rect::new(x, y, 134.0, 46.0);
    canvas.round(go, 9.0, desk.chosen);
    canvas.text("그대로 펼치기", go, text.aligned(Align::Center), desk.chosen_ink);
    let other = Rect::new(x + 146.0, y, 134.0, 46.0);
    canvas.round(other, 9.0, desk.fill_strong);
    canvas.text("남긴 말 고치기", other, text.aligned(Align::Center), desk.ink);
    y += 62.0;
    let away = desk.accent;
    canvas.dotted_stem(Point { x: x + 6.0, y }, Point { x: x + 160.0, y: y + 36.0 }, 12.0, 3.0, 8.0, away);
    canvas.text("자리 비움", Rect::new(x + 180.0, y + 16.0, 120.0, 40.0), Style::new(13.5, Weight::Medium), desk.ink_soft);
}

/// Words that were understood, each joined with what it means.
fn find(canvas: &mut Canvas, desk: &Desk, area: Rect) {
    canvas.pane(area, desk, Ground::Glass);
    let large = Style::new(34.0, Weight::Bold).tracked(-0.045);
    let small = Style::new(15.0, Weight::Semibold).tracked(-0.02);
    canvas.icon(Icon::Search, Rect::new(area.x + 26.0, area.y + 30.0, 32.0, 32.0), 1.6, desk.ink);
    let mut x = area.x + 78.0;
    let mut place = area.x + 78.0;
    let words = [("지난주", "12월 14일부터 20일까지"), ("온실", "온실 폴더"), ("사진", "사진")];
    let turned = words.len() - 1;
    for (index, (word, meaning)) in words.into_iter().enumerate() {
        let width = canvas.width(word, large) + 18.0;
        let from = Rect::new(x, area.y + 20.0, width, 54.0);
        let to = Rect::new(place, area.y + 118.0, canvas.width(meaning, small) + 32.0, 40.0);
        let start = Rect::new(from.center().x - 5.0, from.y, 10.0, from.h - 1.0);
        let straight = index == 0;
        let end = if straight { start.x } else { to.x + 29.0 };
        let end = Rect::new(end, to.y + 1.0, 10.0, to.h);
        let lane = from.bottom() + 14.0 + (turned - index) as f32 * 13.0;
        canvas.stem(start, &[end], Stem::THIN.upright().along(lane), desk.band);
        for part in [from, to] {
            canvas.round(part, ROW_RADIUS, desk.band);
        }
        canvas.text(word, from, large.aligned(Align::Center), desk.ink);
        canvas.text(meaning, to, small.aligned(Align::Center), desk.ink);
        x += width + 5.0;
        place = to.right() + 10.0;
    }
}

fn note(canvas: &mut Canvas, desk: &Desk, area: Rect) {
    let shade = Shade { down: 14.0, blur: 28.0, grow: -14.0, color: Color::rgb(0x604818).alpha(0.42) };
    let paper = Rect::new(area.x, area.y, area.w, 118.0);
    canvas.shade(paper, 3.0, shade);
    canvas.round(paper, 3.0, desk.note);
    let inside = paper.inset(22.0, 14.0);
    canvas.text("나에게 남긴 말", Rect { h: 20.0, ..inside }, Style::new(13.5, Weight::Medium), desk.note_soft);
    let words = Style::new(22.0, Weight::Semibold).tracked(-0.03);
    let text = Rect::new(inside.x, inside.y + 22.0, inside.w, 80.0);
    canvas.paragraph("표지에 쓸 사진 다시 고르기.\n익어 가는 쪽으로.", text, words, desk.note_ink);
    // A sheet that hangs from an edge with a handle in the middle.
    let (left, top, right, bottom) = (area.x + 20.0, area.y + 138.0, area.right() - 20.0, area.y + 182.0);
    let middle = area.center().x;
    let corner = |x, y, radius| Corner { at: Point { x, y }, radius };
    let sheet = [
        corner(left - 18.0, top, 0.0),
        corner(left, top, 18.0),
        corner(left, bottom, 14.0),
        corner(middle - 84.0, bottom, 16.0),
        corner(middle - 58.0, bottom + 22.0, 16.0),
        corner(middle + 58.0, bottom + 22.0, 16.0),
        corner(middle + 84.0, bottom, 16.0),
        corner(right, bottom, 14.0),
        corner(right, top, 18.0),
        corner(right + 18.0, top, 0.0),
    ];
    if let Some(shape) = canvas.shape_of(&sheet) {
        canvas.fill_shape(&shape, desk.ground);
        canvas.outline_shape(&shape, 1.0, desk.rim);
    }
    canvas.tick(Rect::new(left + 20.0, top + 12.0, 20.0, 20.0), true, desk);
    canvas.tick(Rect::new(left + 52.0, top + 12.0, 20.0, 20.0), false, desk);
}

/// Sky above a slope, for looking at the glass without any file.
fn meadow() -> Arc<Picture> {
    let (width, height) = (590u32, 430u32);
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x as f32, y as f32))).flat_map(|(x, y)| {
        let hill = 250.0 + (x / 70.0).sin() * 28.0 + (x / 23.0).cos() * 6.0;
        let (near, far) =
            if y < hill { (Color::rgb(0x6FC3DF), Color::rgb(0xE8F4DE)) } else { (Color::rgb(0x8CC152), Color::rgb(0x1F5B3A)) };
        let part = if y < hill { y / hill } else { (y - hill) / 180.0 + (x * 0.4 + y).sin() * 0.06 };
        let color = near.mix(far, part.clamp(0.0, 1.0));
        [color.b, color.g, color.r, 1.0].map(|part| (part * 255.0) as u8)
    });
    Arc::new(Picture { width, height, pixels: pixels.collect() })
}

fn load(images: &IWICImagingFactory, path: &str) -> Result<Arc<Picture>> {
    unsafe {
        let decoder =
            images.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let converter = images.CreateFormatConverter()?;
        let (format, palette) = (&GUID_WICPixelFormat32bppPBGRA, WICBitmapPaletteTypeCustom);
        converter.Initialize(&decoder.GetFrame(0)?, format, WICBitmapDitherTypeNone, None, 0.0, palette)?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height)?;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok(Arc::new(Picture { width, height, pixels }))
    }
}

fn draw(
    images: &IWICImagingFactory,
    canvas: &mut Canvas,
    (width, height): (f32, f32),
    scale: f32,
    file: &Path,
    paint: impl FnOnce(&mut Canvas),
) -> Result<()> {
    let context = canvas.device.context.clone();
    let size = D2D_SIZE_U { width: (width * scale) as u32, height: (height * scale) as u32 };
    let bitmap = |options| {
        let about = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            bitmapOptions: options,
            ..Default::default()
        };
        unsafe { context.CreateBitmap(size, None, 0, &about) }
    };
    let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET)?;
    let readable = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
    unsafe {
        context.SetTarget(&target);
        context.SetDpi(96.0 * scale, 96.0 * scale);
        context.BeginDraw();
        context.Clear(Some(&D2D1_COLOR_F::default()));
        canvas.begin(scale);
        paint(canvas);
        context.EndDraw(None, None)?;
        context.SetTarget(None);
        readable.CopyFromBitmap(None, &target, None)?;
        let mapped = readable.Map(D2D1_MAP_OPTIONS_READ)?;
        let pixels = std::slice::from_raw_parts(mapped.bits, (mapped.pitch * size.height) as usize);
        let picture =
            images.CreateBitmapFromMemory(size.width, size.height, &GUID_WICPixelFormat32bppPBGRA, mapped.pitch, pixels)?;
        let stream = images.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
        let encoder = images.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        if let Some(frame) = frame {
            frame.Initialize(None)?;
            frame.WriteSource(&picture, std::ptr::null())?;
            frame.Commit()?;
        }
        encoder.Commit()?;
        readable.Unmap()?;
    }
    println!("{}", file.display());
    Ok(())
}
