//! Draws a desk as a small picture, on a worker with a canvas of its own. Everything is drawn in the size it has on the
//! screen, and only the resolution is small, so all proportions are right.

use super::faces::{Block, Board, Column, Face, Inside, Kind};
use super::phrases as say;
use crate::assets;
use crate::demo::names;
use crate::parts::{bold, sign, text};
use crate::scenery::Scene;
use crate::state::State;
use crate::words;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_index::Moment;
use tsuta_ui::canvas::{Align, Canvas, Keep, Style, Weight};
use tsuta_ui::desk::{BAR_HEIGHT, Ground, PANE_RADIUS};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::graphics::Device;
use tsuta_ui::icons::Icon;
use tsuta_ui::outline::Stem;
use tsuta_ui::theme::{DESK_DARK, DESK_LIGHT, Desk};
use windows::core::Result;

/// Room around a window for its shadow, in units of the drawn screen.
const AROUND: f32 = 64.0;

/// Paper and what is written on it look the same in both themes.
const PAPER: Color = Color::rgb(0xFFFFFF);
const PRINT: Color = Color::rgb(0x1D2622);
const PRINT_SOFT: Color = Color::rgb(0x5B6B62);
const PRINT_GREEN: Color = Color::rgb(0x026E3E);
const GRID: Color = Color::rgb(0xE8EFEA);
const SCREEN: Color = Color::rgb(0x0D2226);
const SCREEN_INK: Color = Color::rgb(0xCFE9DD);
const SCREEN_WORD: Color = Color::rgb(0xFF9D6C);
const SCREEN_TEXT: Color = Color::rgb(0xB7E88A);

/// The bar along the upper edge of a drawn screen.
#[derive(Clone, Default)]
pub struct Bar {
    weather: Option<(Icon, String, String)>,
    song: Option<(String, Option<Arc<Picture>>)>,
    /// Key and icon. Trellis is a folder.
    apps: Vec<(String, bool, Option<Arc<Picture>>)>,
    gauges: Vec<(f32, String)>,
}

impl Bar {
    pub fn of(state: &State) -> Bar {
        let sky = |weather: &crate::weather::Weather| {
            let now = weather.now;
            (now.sky.icon(), format!("{}°", now.degrees), format!("{} {}", weather.city, now.sky.name()))
        };
        let gauge = |name: &str, part: f32| (part, format!("{name} {}", words::percent(part)));
        let gauges = state.load.iter().filter(|_| state.settings.gauges).flat_map(|load| {
            let memory = load.memory_used as f32 / load.memory.max(1) as f32;
            let own = [gauge(words::processor(), load.processor), gauge(words::memory(), memory)];
            own.into_iter().chain(load.graphics.map(|part| gauge(words::graphics(), part)))
        });
        Bar {
            weather: state.weather.as_ref().map(sky),
            song: state.song.as_ref().map(|song| (song.title.clone(), song.cover.clone())),
            apps: state.apps.iter().take(14).map(|app| (app.key.clone(), app.is_trellis(), app.icon.clone())).collect(),
            gauges: gauges.collect(),
        }
    }
}

/// What is to be drawn.
#[derive(Clone)]
pub struct Order {
    pub boards: Vec<Board>,
    /// The one in front first.
    pub faces: Vec<Face>,
    pub scene: Scene,
    pub bar: Bar,
    pub then: Moment,
    /// Physical pixels in a unit of the picture.
    pub scale: f32,
    /// Corners of a monitor in the picture.
    pub radius: f32,
    /// Windows by themselves, so that each can fade.
    pub apart: bool,
}

/// A part of the finished picture.
pub struct Piece {
    pub area: Rect,
    /// None for the ground.
    pub face: Option<usize>,
    pub picture: Arc<Picture>,
}

/// Every day has a wallpaper of its own, so desks of the same day look alike.
pub fn scene_of(date: tsuta_index::Date) -> Scene {
    match date.days().rem_euclid(4) {
        0 => Scene::Rooftop,
        1 => Scene::Greenhouse,
        2 => Scene::Hill,
        _ => Scene::Crossing,
    }
}

/// Takes some ten milliseconds for a large picture.
pub fn paint(orders: &[Order]) -> Result<Vec<Vec<Piece>>> {
    let mut canvas = Canvas::new(Device::quick()?)?;
    orders.iter().map(|order| paint_one(&mut canvas, order)).collect()
}

fn paint_one(canvas: &mut Canvas, order: &Order) -> Result<Vec<Piece>> {
    let base = if order.scene.is_dark() { &DESK_DARK } else { &DESK_LIGHT };
    let pixels = |length: f32, scale: f32| (length * scale).round().max(1.0) as u32;
    let mut pieces = Vec::new();
    for (place, board) in order.boards.iter().enumerate() {
        let grow = board.area.w / board.size.0;
        let scale = grow * order.scale;
        // Thin strokes get too strong when a text is only a few pixels high.
        let strength = (0.66 + 0.21 * scale).clamp(0.7, 1.0);
        let [ink, ink_soft, ink_faint] = [base.ink, base.ink_soft, base.ink_faint].map(|ink| ink.fade(strength));
        let desk = &Desk { ink, ink_soft, ink_faint, ..*base };
        let size = (pixels(board.size.0, scale), pixels(board.size.1, scale));
        let wall = if size.0 <= 480 { assets::small(order.scene) } else { assets::wallpaper(order.scene, size.0, size.1) }?;
        let whole = Rect::new(0.0, 0.0, board.size.0, board.size.1);
        let radius = order.radius / grow;
        let mine = |face: &&(usize, &Face)| face.1.board == place && !face.1.minimized;
        let faces: Vec<(usize, &Face)> = order.faces.iter().enumerate().filter(|face| mine(&face)).collect();
        canvas.begin(scale);
        let ground = canvas.picture_of(size, scale, |canvas| {
            canvas.clipped_round(whole, radius, |canvas| {
                canvas.picture(&wall, whole, 0.0, 1.0);
                bar(canvas, whole.w, order, desk);
                if !order.apart {
                    faces.iter().rev().for_each(|(_, face)| window(canvas, face, desk));
                }
            });
        })?;
        pieces.push(Piece { area: board.area, face: None, picture: Arc::new(ground) });
        for (index, face) in faces.into_iter().rev().filter(|_| order.apart) {
            // On whole pixels, so that nothing gets blurred when it is put together.
            let unit = |value: f32| (value * scale).round() / scale;
            let around = face.frame.inset(-AROUND, -AROUND).overlap(whole);
            if around.is_empty() {
                continue;
            }
            let (x, y) = (unit(around.x), unit(around.y));
            let area = Rect::new(x, y, unit(around.right()) - x, unit(around.bottom()) - y);
            let picture = canvas.picture_of((pixels(area.w, scale), pixels(area.h, scale)), scale, |canvas| {
                canvas.moved(-area.x, -area.y, |canvas| {
                    canvas.clipped_round(whole, radius, |canvas| window(canvas, face, desk));
                });
            })?;
            let area = Rect::new(board.area.x + area.x * grow, board.area.y + area.y * grow, area.w * grow, area.h * grow);
            pieces.push(Piece { area, face: Some(index), picture: Arc::new(picture) });
        }
    }
    Ok(pieces)
}

fn bar(canvas: &mut Canvas, width: f32, order: &Order, desk: &Desk) {
    let about = &order.bar;
    let middle = BAR_HEIGHT / 2.0;
    let square = |x: f32, side: f32| Rect::new(x, middle - side / 2.0, side, side);
    let line = |x: f32, width: f32| Rect::new(x, 0.0, width + 3.0, BAR_HEIGHT);
    canvas.bar_ground(Rect::new(0.0, 0.0, width, BAR_HEIGHT), desk, Ground::Glass, true);
    let mut x = 24.0;
    if let Some((icon, degrees, name)) = &about.weather {
        sign(canvas, *icon, square(x, 18.0), desk.ink);
        x += 26.0;
        for (words, style, ink) in [(degrees, bold(13.0), desk.ink), (name, text(13.0), desk.ink_soft)] {
            let width = canvas.width(words, style);
            canvas.text(words, line(x, width), style, ink);
            x += width + 8.0;
        }
        x += 16.0;
    }
    if let Some((title, cover)) = &about.song {
        match cover {
            Some(cover) => canvas.picture(cover, square(x, 24.0), 5.0, 1.0),
            None => canvas.round(square(x, 24.0), 5.0, desk.fill_strong),
        }
        let width = canvas.width(title, bold(13.0)).min(180.0);
        canvas.text(title, line(x + 32.0, width), bold(13.0), desk.ink);
        sign(canvas, Icon::Pause, square(x + 56.0 + width, 15.0), desk.ink);
        x += 95.0 + width;
    }
    sign(canvas, Icon::Flow, square(x, 17.0), desk.ink);
    let own = canvas.width(words::resume(), bold(13.0));
    canvas.text(words::resume(), line(x + 25.0, own), bold(13.0), desk.ink);
    x += 49.0 + own;
    for icon in [Icon::Edit, Icon::Clipboard, Icon::Capture] {
        sign(canvas, icon, square(x, 17.0), desk.ink);
        x += 41.0;
    }

    let open: HashSet<&str> = order.faces.iter().map(|face| &*face.app).collect();
    let count = about.apps.len() + 1;
    let mut x = (width - 2.0) / 2.0 - (count as f32 * 42.0 - 15.0) / 2.0;
    canvas.emblem(if desk.theme.dark { Emblem::MarkDusk } else { Emblem::Mark }, square(x, 27.0), 1.0);
    for (key, trellis, icon) in &about.apps {
        x += 42.0;
        match icon {
            _ if *trellis => canvas.emblem(Emblem::Folder(Tone::Jade), square(x, 28.0), 1.0),
            Some(icon) => canvas.picture(icon, square(x, 27.0), 0.0, 1.0),
            None => canvas.round(square(x, 27.0), 7.0, desk.fill_strong),
        }
        if open.contains(&**key) {
            canvas.round(Rect::new(x + 9.0, middle + 16.5, 9.0, 3.0), 1.5, desk.accent);
        }
    }

    let mut x = width - 33.0;
    sign(canvas, Icon::Bell, square(x, 17.0), desk.ink);
    let day = words::day_short(order.then.date);
    let time = words::clock(order.then.minute);
    for (words, style, ink, gap) in [(&day, text(13.0), desk.ink_soft, 13.0), (&time, bold(13.0), desk.ink, 9.0)] {
        let width = canvas.width(words, style);
        x -= width + gap;
        canvas.text(words, line(x, width), style, ink);
    }
    for icon in [Icon::Speaker, Icon::Wifi] {
        x -= 30.0;
        sign(canvas, icon, square(x, 17.0), desk.ink);
    }
    x -= 26.0;
    canvas.text(words::either("가", "A"), line(x, 13.0), bold(13.0), desk.ink);
    x -= 26.0;
    sign(canvas, Icon::Up, square(x, 13.0), desk.ink_soft);
    for (part, words) in about.gauges.iter().rev() {
        let width = canvas.width(words, text(12.0));
        x -= 13.0 + width;
        canvas.text(words, line(x, width), text(12.0), desk.ink_soft);
        x -= 29.0;
        canvas.gauge(Point { x: x + 11.0, y: middle }, *part, desk);
    }
}

fn window(canvas: &mut Canvas, face: &Face, desk: &Desk) {
    let area = face.frame;
    if face.kind == Kind::Notes {
        return notes(canvas, area, face, desk);
    }
    if face.kind == Kind::Code {
        for shade in desk.shades {
            canvas.shade(area, PANE_RADIUS, shade);
        }
        canvas.outline(area.inset(-1.0, -1.0), PANE_RADIUS + 1.0, 1.0, desk.rim);
        canvas.round(area, PANE_RADIUS, SCREEN);
    } else {
        canvas.pane(area, desk, Ground::Glass);
    }
    canvas.clipped_round(area, PANE_RADIUS, |canvas| {
        if face.kind == Kind::Explorer {
            canvas.fill(area, desk.sheet);
            canvas.fill(Rect { h: 42.0, ..area }, desk.fill_strong);
            canvas.round(Rect::new(area.x + 6.0, area.y + 6.0, 230.0, 44.0), 7.0, desk.sheet);
        }
        title(canvas, face, desk);
        let below = Rect::new(area.x, area.y + 42.0, area.w, (area.h - 42.0).max(0.0));
        match face.kind {
            Kind::Folder => folder(canvas, below, face, desk),
            Kind::Explorer => explorer(canvas, below, face, desk),
            Kind::Paper => paper(canvas, below, face, desk),
            Kind::Table => table(canvas, below, face, desk),
            Kind::Slides => slides(canvas, below, face, desk),
            Kind::Photo => photo(canvas, below, face, desk),
            Kind::Code => code(canvas, below, face),
            Kind::Page => page(canvas, below, face, desk),
            Kind::Notes | Kind::Plain => plain(canvas, below, desk),
        }
    });
}

/// The icon of the program, or a sign for the kind of window.
pub fn icon(canvas: &mut Canvas, face: &Face, area: Rect, desk: &Desk) {
    if face.kind == Kind::Folder {
        return canvas.emblem(Emblem::Folder(Tone::Jade), area.inset(-0.5, -0.5), 1.0);
    }
    if let Some(icon) = &face.icon {
        return canvas.picture(icon, area, 0.0, 1.0);
    }
    if face.kind == Kind::Explorer {
        return canvas.emblem(Emblem::Folder(Tone::Ginkgo), area, 1.0);
    }
    let icon = match face.kind {
        Kind::Photo => Icon::Photo,
        Kind::Notes => Icon::Edit,
        Kind::Code => Icon::Code,
        Kind::Paper | Kind::Table | Kind::Slides => Icon::Document,
        _ => Icon::Program,
    };
    let ink = if face.kind == Kind::Code { SCREEN_INK } else { desk.ink };
    sign(canvas, icon, area.inset(area.w * 0.06, area.h * 0.06), ink);
}

fn title(canvas: &mut Canvas, face: &Face, desk: &Desk) {
    let line = Rect::new(face.frame.x, face.frame.y, face.frame.w, 42.0);
    let on_dark = face.kind == Kind::Code;
    let (ink, soft, faint) =
        if on_dark { (SCREEN_INK, SCREEN_INK, SCREEN_INK) } else { (desk.ink, desk.ink_soft, desk.ink_faint) };
    let middle = line.center().y;
    let square = |x: f32, side: f32| Rect::new(x, middle - side / 2.0, side, side);
    let mut right = line.right() - 14.0;
    for (icon, side) in [(Icon::Close, 14.0), (Icon::Maximize, 13.0), (Icon::Minimize, 15.0)] {
        right -= side;
        sign(canvas, icon, square(right, side), soft);
        right -= 18.0;
    }
    let side = if face.kind == Kind::Photo { 18.0 } else { 21.0 };
    let side = if face.kind == Kind::Folder { 24.0 } else { side };
    icon(canvas, face, square(line.x + 14.0, side), desk);
    let mut x = line.x + 24.0 + side;
    let style = bold(13.5);
    let put = |canvas: &mut Canvas, x: &mut f32, words: &str, style: Style, ink: Color, gap: f32| {
        let width = canvas.width(words, style).min((right - *x).max(0.0));
        canvas.text(words, Rect::new(*x, line.y, width + 2.0, line.h), style, ink);
        *x += width + gap;
    };
    match face.kind {
        Kind::Explorer => {
            let tab = Rect::new(x, line.y, 150.0, line.h);
            canvas.text(&face.name, tab, text(13.0).keeping(Keep::Ends), ink);
            sign(canvas, Icon::Close, square(line.x + 211.0, 13.0), soft);
            sign(canvas, Icon::Plus, square(line.x + 249.0, 15.0), soft);
        }
        Kind::Folder => {
            put(canvas, &mut x, "Tsuta Trellis", style, ink, 26.0);
            for icon in [Icon::Back, Icon::Forward] {
                sign(canvas, icon, square(x, 16.0), soft);
                x += 30.0;
            }
            x -= 5.0;
            let above = face.path.as_deref().and_then(Path::parent).into_iter().flat_map(Path::ancestors);
            let mut steps: Vec<String> =
                above.filter_map(|part| Some(part.file_name()?.to_string_lossy().into_owned())).take(2).collect();
            steps.reverse();
            if super::sample::holds(face.path.as_deref().unwrap_or(Path::new(""))) || face.path.is_none() {
                steps = vec![names::projects().to_owned(), names::guide().to_owned()];
            }
            for step in steps {
                put(canvas, &mut x, &step, Style::new(13.5, Weight::Medium), soft, 9.0);
                sign(canvas, Icon::Right, square(x, 11.0), faint);
                x += 20.0;
            }
            put(canvas, &mut x, face.name.trim_end_matches(say::folder_words()), style, ink, 0.0);
            if line.w > 1000.0 {
                let field = Rect::new(right - 187.0, middle - 15.0, 190.0, 30.0);
                canvas.round(field, 7.0, desk.fill);
                sign(canvas, Icon::Search, square(field.x + 11.0, 14.0), faint);
                canvas.text(words::either("찾기", "Find"), field.inset(34.0, 0.0), Style::new(13.5, Weight::Medium), faint);
            }
        }
        Kind::Page => {
            for (icon, side) in [(Icon::Back, 16.0), (Icon::Refresh, 15.0)] {
                sign(canvas, icon, square(x, side), soft);
                x += side + 14.0;
            }
            let field = Rect::new(x, middle - 14.0, (right - x - 4.0).max(0.0), 28.0);
            canvas.round(field, 7.0, desk.fill);
            let words = if matches!(face.inside, Inside::Unknown) { &face.name[..] } else { address(face) };
            canvas.text(words, field.inset(14.0, 0.0), Style::new(13.0, Weight::Medium), soft);
        }
        Kind::Paper if matches!(face.inside, Inside::Blocks(_)) => {
            put(canvas, &mut x, &face.name, style, ink, 10.0);
            put(canvas, &mut x, words::either("저장됨", "Saved"), Style::new(13.0, Weight::Medium), faint, 0.0);
        }
        _ => put(canvas, &mut x, &face.name, style.keeping(Keep::Ends), ink, 0.0),
    }
}

fn address(face: &Face) -> &'static str {
    if face.name == names::orders() { "shop.example.com/orders" } else { "example.org/greenhouse/winter" }
}

/// Explorer has one list below its address bar, even when Trellis normally opens folders.
fn explorer(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    let (x, y) = (area.x, area.y);
    let strip = Rect { h: 48.0, ..area };
    canvas.fill(strip, desk.fill);
    for (i, icon) in [Icon::Back, Icon::Forward, Icon::Up, Icon::Refresh].into_iter().enumerate() {
        sign(canvas, icon, Rect::new(x + 16.0 + i as f32 * 42.0, y + 16.0, 16.0, 16.0), desk.ink_soft);
    }
    let field = Rect::new(x + 180.0, y + 7.0, (area.w - 196.0).max(0.0), 34.0);
    if field.w > 90.0 {
        canvas.round(field, 6.0, desk.sheet);
        sign(canvas, Icon::Computer, Rect::new(field.x + 12.0, y + 16.0, 16.0, 16.0), desk.ink_soft);
        sign(canvas, Icon::Right, Rect::new(field.x + 40.0, y + 18.0, 12.0, 12.0), desk.ink_soft);
        canvas.text(&face.name, Rect::new(field.x + 64.0, field.y, field.w - 76.0, field.h), text(14.0), desk.ink);
    }
    for (i, icon) in [Icon::Plus, Icon::Scissors, Icon::Copy, Icon::Paste, Icon::Share, Icon::Trash].into_iter().enumerate() {
        sign(canvas, icon, Rect::new(x + 18.0 + i as f32 * 47.0, y + 62.0, 16.0, 16.0), desk.ink_soft);
    }
    canvas.fill(Rect::new(x, y + 92.0, area.w, 1.0), desk.line);
    canvas.fill(Rect::new(x + 162.0, y + 93.0, 1.0, (area.h - 93.0).max(0.0)), desk.line);
    let places = [
        (Icon::Home, words::either("홈", "Home")),
        (Icon::Photo, words::either("갤러리", "Gallery")),
        (Icon::Desktop, words::either("바탕 화면", "Desktop")),
        (Icon::Download, words::either("다운로드", "Downloads")),
        (Icon::Document, words::either("문서", "Documents")),
        (Icon::Picture, words::either("사진", "Pictures")),
        (Icon::Computer, words::either("내 PC", "This PC")),
    ];
    for (i, (icon, label)) in places.into_iter().enumerate() {
        let top = y + 104.0 + 32.0 * i as f32;
        sign(canvas, icon, Rect::new(x + 26.0, top + 8.0, 16.0, 16.0), Color::rgb(0x458ADB));
        canvas.text(label, Rect::new(x + 52.0, top, 108.0, 32.0), text(13.0), desk.ink);
    }
    let width = area.w - 220.0;
    if width < 1.0 {
        return;
    }
    canvas.text(words::either("이름", "Name"), Rect::new(x + 202.0, y + 94.0, width, 34.0), text(13.0), desk.ink_soft);
    if let Inside::Columns(columns) = &face.inside
        && let Some(list) = columns.last()
    {
        for (i, (name, folder, _)) in list.entries.iter().enumerate() {
            let top = y + 129.0 + i as f32 * 28.0;
            let icon = Rect::new(x + 180.0, top + 5.0, 18.0, 18.0);
            if *folder {
                sign(canvas, Icon::Folder, icon, Color::rgb(0xFFC437));
            } else {
                sign(canvas, Icon::Document, icon, desk.ink_soft);
            }
            canvas.text(name, Rect::new(x + 204.0, top, width, 28.0), text(13.0).keeping(Keep::Ends), desk.ink);
        }
    }
}

fn folder(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    let side = Rect::new(area.x + 10.0, area.y + 4.0, 156.0, area.h);
    let chosen = matches!(&face.inside, Inside::Columns(columns) if columns.first().is_some_and(|first| first.width > 200.0));
    let project = if chosen { names::projects() } else { words::either("문서", "Documents") };
    let places = [
        (Icon::Home, words::either("홈", "Home")),
        (Icon::FolderLine, project),
        (Icon::Photo, words::either("사진", "Pictures")),
        (Icon::Download, words::either("다운로드", "Downloads")),
        (Icon::Clock, words::either("최근 항목", "Recent")),
        (Icon::Computer, words::either("내 PC", "This PC")),
        (Icon::Disk, words::either("자료 (D:)", "Data (D:)")),
        (Icon::CloudDrive, "OneDrive"),
    ];
    let mut y = side.y;
    for (index, (icon, name)) in places.into_iter().enumerate() {
        if index == 0 || index == 5 {
            let words =
                if index == 0 { words::either("바로 가기", "Quick access") } else { words::either("위치", "Places") };
            canvas.text(words, Rect::new(side.x + 9.0, y + 10.0, side.w, 18.0), text(12.5), desk.ink_faint);
            y += 33.0;
        }
        let row = Rect::new(side.x, y, side.w, 33.0);
        if index == 1 && chosen {
            canvas.round(row, 7.0, desk.band);
        }
        sign(canvas, icon, Rect::new(row.x + 9.0, row.y + 8.0, 17.0, 17.0), desk.ink);
        canvas.text(name, Rect::new(row.x + 36.0, row.y, row.w - 40.0, row.h), text(14.0), desk.ink);
        y += 33.0;
    }
    if let Inside::Columns(columns) = &face.inside {
        let left = area.x + 182.0;
        let list = Rect::new(left, area.y, (area.right() - left).max(0.0), area.h);
        canvas.clipped(list, |canvas| lists(canvas, list, columns, face, desk));
    }
}

fn lists(canvas: &mut Canvas, area: Rect, columns: &[Column], face: &Face, desk: &Desk) {
    const ROW: f32 = 36.0;
    const GAP: f32 = 20.0;
    // What does not fit goes away at the left, as in Trellis.
    let whole: f32 = columns.iter().map(|column| column.width + GAP).sum();
    let is_real = columns.first().is_some_and(|first| first.width < 200.0);
    let mut x = area.x + if is_real { (area.w - whole).min(0.0) } else { 0.0 };
    let top = area.y + 4.0;
    for (place, column) in columns.iter().enumerate() {
        let row = |index: usize| Rect::new(x, top + index as f32 * ROW, column.width, ROW);
        if let (Some(chosen), Some(next)) = (column.chosen, columns.get(place + 1).and_then(|next| next.chosen)) {
            let from = Rect::new(x, row(chosen).y, column.width - 3.0, ROW);
            let to = Rect::new(x + column.width + GAP + 3.0, top + next as f32 * ROW, 40.0, ROW);
            canvas.stem(from, &[to], Stem::BAND, desk.band);
        }
        for (index, (name, is_folder, tone)) in column.entries.iter().enumerate() {
            let row = row(index);
            let (is_chosen, is_last) = (column.chosen == Some(index), place + 1 == columns.len());
            let mut ink = desk.ink;
            if is_chosen {
                canvas.round(row, 7.0, if is_last { desk.chosen } else { desk.band });
                ink = if is_last { desk.chosen_ink } else { desk.ink };
            }
            let sign_area = Rect::new(row.x + 11.0, row.center().y - 11.0, 22.0, 22.0);
            let photo = face.photos.iter().find(|(path, _)| path.file_name().is_some_and(|last| last == &**name));
            match photo {
                _ if *is_folder => canvas.emblem(Emblem::Folder(Tone::ALL[tone % 8]), sign_area, 1.0),
                Some((_, photo)) => canvas.picture(photo, sign_area.inset(-1.0, -1.0), 4.0, 1.0),
                None => sign(canvas, Icon::Document, sign_area.inset(2.0, 2.0), desk.ink_soft),
            }
            let style = if is_chosen { bold(14.0) } else { text(14.0) };
            let words = Rect::new(row.x + 43.0, row.y, row.w - 43.0 - if *is_folder { 33.0 } else { 11.0 }, row.h);
            canvas.text(name, words, style.keeping(Keep::Ends), ink);
            if *is_folder {
                sign(canvas, Icon::Right, Rect::new(row.right() - 23.0, row.center().y - 6.0, 12.0, 12.0), desk.ink_faint);
            }
        }
        x += column.width + GAP;
    }
}

fn paper(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    let is_written = !face.path.as_deref().and_then(Path::extension).is_some_and(|ending| ending.eq_ignore_ascii_case("pdf"));
    let mut top = area.y;
    if is_written {
        let line = Rect::new(area.x, top, area.w, 40.0);
        let mut x = area.x + 18.0;
        for (place, words) in ["본문", "Pretendard", "11", "가", "가", "가", "제목 1", "제목 2", "그림", "표"].iter().enumerate()
        {
            let english = ["Body", "Pretendard", "11", "A", "A", "A", "Title 1", "Title 2", "Picture", "Table"][place];
            let words = if words::is_korean() { words } else { english };
            let strong = place == 0 || place == 3;
            let style = if strong { bold(13.0) } else { text(13.0) };
            let width = canvas.width(words, style);
            canvas.text(
                words,
                Rect::new(x, line.y, width + 2.0, line.h),
                style,
                if place == 0 { desk.ink } else { desk.ink_soft },
            );
            if place == 5 {
                canvas.fill(Rect::new(x, line.center().y + 7.0, width, 1.0), desk.ink_soft);
            }
            x += width + 20.0;
        }
        canvas.fill(Rect::new(area.x, line.bottom() - 1.0, area.w, 1.0), desk.line);
        top += 40.0;
    }
    let ground = Rect::new(area.x, top, area.w, area.bottom() - top);
    canvas.fill(ground, desk.fill);
    let width = (area.w - 56.0).min(700.0);
    let sheet = Rect::new(area.x + (area.w - width) / 2.0, top + 24.0, width, 1000.0);
    canvas.shadow(sheet, 0.0, 8.0, Color::rgb(0x001E14).alpha(0.16));
    canvas.fill(sheet, PAPER);
    let own = face.path.as_deref().and_then(|path| face.photo(path));
    if let (Inside::Unknown, Some(page)) = (&face.inside, own) {
        let page_area = Rect::new(sheet.x, sheet.y, sheet.w, sheet.w * page.height as f32 / page.width.max(1) as f32);
        return canvas.picture(page, page_area, 0.0, 1.0);
    }
    blocks(canvas, sheet.inset(62.0_f32.min(sheet.w * 0.09), 46.0), face, desk);
}

/// Lines of a text on paper. Where the words are not known, soft lines stand for them.
fn blocks(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    let mut y = area.y;
    let known = match &face.inside {
        Inside::Blocks(blocks) => &blocks[..],
        _ => {
            let title = Style::new(30.0, Weight::Bold).tracked(-0.04);
            y += lines(
                canvas,
                super::view::stem(&face.name),
                Rect::new(area.x, y, area.w, 0.0),
                title,
                1.25,
                3,
                PRINT.fade(desk.ink.a),
            ) + 18.0;
            const LENGTHS: [f32; 13] = [1.0, 0.94, 0.98, 0.62, 0.0, 0.97, 1.0, 0.91, 0.36, 0.0, 0.99, 0.93, 0.7];
            for length in LENGTHS.iter().cycle().take(26) {
                canvas.round(Rect::new(area.x, y + 8.0, area.w * length, 9.0), 4.5, PRINT.alpha(0.11));
                y += 27.0;
            }
            return;
        }
    };
    let mut first = true;
    for block in known {
        let line = Rect::new(area.x, y, area.w, 0.0);
        y += match block {
            Block::Small(words) => {
                canvas.text(words, Rect { h: 20.0, ..line }, bold(14.0), PRINT_GREEN.fade(desk.ink.a));
                25.0
            }
            Block::Title(words) => {
                let size = if first { 30.0 } else { 32.0 };
                let after = if first { 8.0 } else { 18.0 };
                lines(canvas, words, line, Style::new(size, Weight::Bold).tracked(-0.04), 1.25, 3, PRINT.fade(desk.ink.a)) + after
            }
            Block::Text(words) => lines(canvas, words, line, text(16.0), 1.78, 9, PRINT.fade(desk.ink.a)) + 12.0,
            Block::Note(words) => {
                canvas.text(words, Rect { h: 19.0, ..line }, text(13.0), PRINT_SOFT.fade(desk.ink.a));
                37.0
            }
            Block::Photo(path) => {
                let place = Rect::new(area.x, y + 4.0, area.w, area.w * 9.0 / 16.0);
                match face.photo(path) {
                    Some(photo) => canvas.picture(photo, place, 4.0, 1.0),
                    None => canvas.round(place, 4.0, GRID),
                }
                place.h + 13.0
            }
            Block::Pair(name, value) => {
                let row = Rect { h: 62.0, ..line };
                canvas.text(name, row, text(18.0), PRINT.fade(desk.ink.a));
                canvas.text(value, row, bold(18.0).aligned(Align::Right), PRINT.fade(desk.ink.a));
                canvas.fill(Rect::new(row.x, row.bottom(), row.w, 1.0), GRID);
                63.0
            }
        };
        first = false;
    }
}

/// Several lines with the distance a design asks for. Returns their height.
pub fn lines(canvas: &mut Canvas, words: &str, area: Rect, style: Style, height: f32, most: usize, ink: Color) -> f32 {
    let step = style.size * height;
    let wrapped = super::note::wrapped(canvas, words, area.w, style);
    let count = wrapped.len().min(most);
    for (index, range) in wrapped.into_iter().take(count).enumerate() {
        let line = Rect::new(area.x, area.y + index as f32 * step, area.w + 6.0, step);
        canvas.text(words[range].trim_end(), line, style, ink);
    }
    count as f32 * step
}

fn table(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    canvas.fill(area, PAPER);
    let own = face.path.as_deref().and_then(|path| face.photo(path));
    if let (Inside::Unknown, Some(page)) = (&face.inside, own) {
        let whole = Rect::new(area.x, area.y, area.w, area.w * page.height as f32 / page.width.max(1) as f32);
        return canvas.picture(page, whole, 0.0, 1.0);
    }
    let empty = (Vec::new(), Vec::new(), usize::MAX);
    let (head, rows, marked) = match &face.inside {
        Inside::Rows { head, rows, marked } => (head.clone(), rows.clone(), *marked),
        _ => empty,
    };
    let count = head.len().max(6);
    let part = (area.w - 44.0) / (count as f32 + 0.5);
    let left = |column: usize| area.x + 44.0 + part * column as f32;
    let cell = |column: usize, y: f32, h: f32| {
        let width = if column + 1 == count { part * 1.5 } else { part };
        Rect::new(left(column) + 12.0, y, width - 20.0, h)
    };
    let top = Rect::new(area.x, area.y, area.w, 34.0);
    canvas.fill(top, Color::rgb(0xE7F3EA));
    canvas.fill(Rect::new(top.x, top.bottom() - 1.0, top.w, 1.0), Color::rgb(0xCFE2D5));
    for (column, name) in head.iter().enumerate() {
        canvas.text(name, cell(column, top.y, top.h), bold(14.0), Color::rgb(0x1B5A3C));
    }
    for index in 0..((area.h - 34.0) / 33.0).ceil().max(0.0) as usize {
        let row = Rect::new(area.x, area.y + 34.0 + index as f32 * 33.0, area.w, 33.0);
        if index == marked {
            canvas.fill(row, Color::rgb(0xD9F3D8));
        }
        canvas.fill(Rect::new(row.x, row.bottom() - 1.0, row.w, 1.0), GRID);
        let number = Rect::new(row.x, row.y, 44.0, row.h);
        canvas.text(&(index + 1).to_string(), number, text(12.0).aligned(Align::Center), Color::rgb(0x8B9B92));
        for (column, words) in rows.get(index).into_iter().flatten().enumerate() {
            canvas.text(words, cell(column, row.y, row.h), text(14.0), PRINT.fade(desk.ink.a));
        }
        if head.is_empty() && index < 12 {
            // Soft lines, because the numbers are not known.
            for column in 0..count {
                let part = [0.5, 0.36, 0.42, 0.3, 0.46, 0.7][(column + index / 5) % 6];
                let place = cell(column, row.y, row.h);
                canvas.round(Rect::new(place.x, row.center().y - 4.0, place.w * part, 8.0), 4.0, PRINT.alpha(0.1));
            }
        }
    }
}

fn slides(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    canvas.fill(Rect::new(area.x, area.y, area.w, 1.0), desk.line);
    let own = face.path.as_deref().and_then(|path| face.photo(path)).cloned();
    type Slide<'a> = (&'a str, Option<Arc<Picture>>);
    let (list, words): (Vec<Slide>, &str) = match &face.inside {
        Inside::Slides(slides, words) => (slides.iter().map(|slide| (slide.0, face.photo(&slide.1).cloned())).collect(), *words),
        _ => (vec![(super::view::stem(&face.name), own.clone())], ""),
    };
    let is_whole = !matches!(face.inside, Inside::Slides(..));
    let shown = if list.len() > 1 { 1 } else { 0 };
    let slide = |canvas: &mut Canvas, (title, photo): &(&str, Option<Arc<Picture>>), area: Rect| {
        let grow = area.w / 960.0;
        canvas.fill(area, Color::rgb(0xF7F5EA));
        if is_whole && let Some(photo) = photo {
            return canvas.picture(photo, area, 0.0, 1.0);
        }
        let half = Rect::new(area.right() - 520.0 * grow, area.y, 520.0 * grow, area.h);
        if let Some(photo) = photo {
            canvas.picture(photo, half, 0.0, 1.0);
        }
        let mut place = Rect::new(area.x + 48.0 * grow, area.y + 150.0 * grow, 360.0 * grow, 28.0 * grow);
        if !is_whole {
            canvas.text(words::either("12월 세미나", "December seminar"), place, bold(20.0 * grow), PRINT_GREEN.fade(desk.ink.a));
        }
        place.y += 39.0 * grow;
        lines(canvas, title, place, Style::new(50.0 * grow, Weight::Bold).tracked(-0.045), 1.16, 3, Color::rgb(0x14281F));
    };
    let side = Rect::new(area.x, area.y, 190.0, area.h);
    canvas.fill(Rect::new(side.right() - 1.0, side.y, 1.0, side.h), desk.line);
    for (index, one) in list.iter().enumerate() {
        let place = Rect::new(side.x + 16.0, side.y + 17.0 + index as f32 * 101.0, 158.0, 89.0);
        canvas.clipped_round(place, 5.0, |canvas| slide(canvas, one, place));
        let (width, ink) = if index == shown { (2.5, desk.accent) } else { (1.0, desk.rim) };
        canvas.outline(place.inset(-width, -width), 5.0 + width, width, ink);
    }
    let main = Rect::new(side.right(), area.y, area.right() - side.right(), area.h);
    canvas.fill(main, desk.fill);
    let width = main.w - 52.0;
    let place = Rect::new(main.x + 26.0, main.y + 27.0, width, width * 540.0 / 960.0);
    canvas.shadow(place, 0.0, 10.0, Color::rgb(0x001E14).alpha(0.22));
    slide(canvas, &list[shown], place);
    canvas.text(words, Rect::new(place.x, place.bottom() + 20.0, width, 22.0), text(15.0), desk.ink_soft);
}

fn photo(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    match face.path.as_deref().and_then(|path| face.photo(path)) {
        Some(photo) => canvas.picture(photo, area, 0.0, 1.0),
        None => {
            canvas.fill(area, desk.fill_strong);
            let side = (area.w.min(area.h) * 0.3).min(90.0);
            sign(canvas, Icon::Photo, area.centered(side, side), desk.ink_faint);
        }
    }
}

fn code(canvas: &mut Canvas, area: Rect, face: &Face) {
    const STEP: f32 = 26.25;
    let style = Style::new(15.0, Weight::Regular).fixed();
    let place = |index: usize| Rect::new(area.x + 24.0, area.y + 8.0 + index as f32 * STEP, area.w - 40.0, STEP);
    let Inside::Lines(lines) = &face.inside else {
        const LENGTHS: [(f32, f32); 9] =
            [(0.0, 0.3), (0.0, 0.42), (0.0, 0.0), (0.0, 0.36), (0.05, 0.4), (0.05, 0.52), (0.1, 0.3), (0.05, 0.24), (0.0, 0.0)];
        for (index, (left, length)) in LENGTHS.iter().cycle().take((area.h / STEP).max(0.0) as usize).enumerate() {
            let line = place(index);
            canvas.round(Rect::new(line.x + line.w * left, line.y + 9.0, line.w * length, 8.0), 4.0, SCREEN_INK.alpha(0.22));
        }
        return;
    };
    for (index, line) in lines.iter().enumerate() {
        let line_area = place(index);
        if line_area.y > area.bottom() {
            return;
        }
        let mut x = line_area.x;
        for (part, ink) in colored(line) {
            canvas.text(part, Rect::new(x, line_area.y, 2_000.0, STEP), style, ink);
            x += canvas.width(part, style);
        }
    }
}

/// Words of the language and texts in quotation marks have colours of their own.
fn colored(line: &str) -> Vec<(&str, Color)> {
    const WORDS: [&str; 16] = [
        "import", "from", "as", "def", "return", "for", "in", "if", "else", "fn", "let", "use", "pub", "const", "function",
        "class",
    ];
    let mut parts = Vec::new();
    for (index, piece) in line.split_inclusive('"').enumerate() {
        // The closing mark belongs to the text, the opening one stands at the end of the piece before.
        if index % 2 == 1 {
            parts.push((piece, SCREEN_TEXT));
            continue;
        }
        let (words, mark) = piece.split_at(piece.len() - usize::from(piece.ends_with('"')));
        for word in words.split_inclusive(' ') {
            parts.push((word, if WORDS.contains(&word.trim()) { SCREEN_WORD } else { SCREEN_INK }));
        }
        parts.push((mark, SCREEN_TEXT));
    }
    parts.retain(|part| !part.0.is_empty());
    parts
}

fn page(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    canvas.fill(area, PAPER);
    blocks(canvas, area.inset(46.0_f32.min(area.w * 0.08), 38.0), face, desk);
}

fn plain(canvas: &mut Canvas, area: Rect, desk: &Desk) {
    let inside = area.inset(18.0, 6.0);
    let side = Rect::new(inside.x, inside.y, (inside.w * 0.24).min(220.0), inside.h - 8.0);
    canvas.round(side, 8.0, desk.fill);
    let main = Rect::new(side.right() + 14.0, inside.y, inside.right() - side.right() - 14.0, inside.h - 8.0);
    canvas.round(main, 8.0, desk.fill);
    for index in 0..((side.h - 30.0) / 34.0).max(0.0) as usize {
        let part = [0.62, 0.48, 0.7, 0.4, 0.55][index % 5];
        let y = side.y + 24.0 + index as f32 * 34.0;
        if index < 7 {
            canvas.round(Rect::new(side.x + 16.0, y, (side.w - 32.0) * part, 9.0), 4.5, desk.fill_strong);
        }
        let part = [0.82, 0.74, 0.9, 0.3, 0.66][index % 5];
        canvas.round(Rect::new(main.x + 24.0, y, (main.w - 48.0) * part, 9.0), 4.5, desk.fill_strong);
    }
}

fn notes(canvas: &mut Canvas, area: Rect, face: &Face, desk: &Desk) {
    for shade in desk.shades {
        canvas.shade(area, PANE_RADIUS, shade);
    }
    let ink = desk.note_ink;
    canvas.outline(area.inset(-1.0, -1.0), PANE_RADIUS + 1.0, 1.0, Color::rgb(0x50420A).alpha(0.16));
    canvas.round(area, PANE_RADIUS, Color::rgb(0xFFF5CF));
    let left = area.x + 20.0;
    canvas.text(words::notes(), Rect::new(left, area.y + 18.0, area.w - 40.0, 22.0), bold(15.0), ink);
    let Inside::Tasks(tasks) = &face.inside else { return };
    for (index, (name, done)) in tasks.iter().enumerate() {
        let row = Rect::new(left, area.y + 48.0 + index as f32 * 34.0, area.w - 40.0, 34.0);
        let mark = Rect::new(row.x, row.center().y - 8.5, 17.0, 17.0);
        if *done {
            canvas.round(mark, 5.0, DESK_LIGHT.chosen);
            sign(canvas, Icon::Check, mark.inset(2.5, 2.5), DESK_LIGHT.chosen_ink);
        } else {
            canvas.outline(mark, 5.0, 1.6, Color::rgb(0xA1966C));
        }
        let words = Rect::new(row.x + 28.0, row.y, row.w - 28.0, row.h);
        let ink = if *done { Color::rgb(0x8D8462) } else { ink };
        canvas.text(name, words, text(15.5), ink);
        if *done {
            let width = canvas.width(name, text(15.5)).min(words.w);
            canvas.fill(Rect::new(words.x, words.center().y, width, 1.2), ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_index::Date;

    #[test]
    fn every_day_keeps_its_wallpaper() {
        let date = Date { year: 2026, month: 12, day: 23 };
        let scenes = [0, -1, -2, -3, -4].map(|days| scene_of(date.plus(days)));
        assert_eq!(scenes, [Scene::Hill, Scene::Greenhouse, Scene::Rooftop, Scene::Crossing, Scene::Hill]);
    }

    #[test]
    fn words_and_texts_of_a_program_are_told_apart() {
        let parts = colored("x = read(\"a in b\") for y");
        let texts: Vec<&str> = parts.iter().filter(|part| part.1 == SCREEN_TEXT).map(|part| part.0).collect();
        assert_eq!(texts, ["\"", "a in b\""]);
        assert!(parts.contains(&("for ", SCREEN_WORD)));
        assert_eq!(parts.iter().map(|part| part.0).collect::<String>(), "x = read(\"a in b\") for y");
    }

    #[test]
    fn explorer_shows_its_own_program_icon() {
        let area = Rect::new(0.0, 0.0, 700.0, 480.0);
        let mut face = Face {
            kind: Kind::Explorer,
            name: "DeskLarch".into(),
            frame: area,
            inside: Inside::Columns(vec![Column {
                entries: vec![("Garden".into(), true, 0), ("Seeds.txt".into(), false, 0)],
                ..Default::default()
            }]),
            ..Face::default()
        };
        let render = |face: &Face| {
            let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
            canvas.begin(1.0);
            canvas.picture_of((700, 480), 1.0, |canvas| window(canvas, face, &DESK_LIGHT)).unwrap()
        };
        face.icon = Some(Arc::new(Picture { width: 1, height: 1, pixels: vec![255, 0, 0, 255] }));
        let ready = render(&face);
        let middle = (21 * 700 + 24) * 4;
        assert_eq!(ready.pixels[middle..middle + 4], [255, 0, 0, 255]);
        let trellis = render(&Face { kind: Kind::Folder, ..face });
        let below_title = 42 * 700 * 4;
        assert!(ready.pixels[below_title..] != trellis.pixels[below_title..]);
    }

    #[test]
    fn every_kind_of_window_can_be_drawn_empty() {
        let _turn = crate::words::speak(trellis_words::Language::Korean);
        let kinds = [
            Kind::Folder,
            Kind::Explorer,
            Kind::Paper,
            Kind::Table,
            Kind::Slides,
            Kind::Photo,
            Kind::Code,
            Kind::Page,
            Kind::Notes,
            Kind::Plain,
        ];
        let area = Rect::new(0.0, 0.0, 320.0, 180.0);
        let face =
            |kind| Face {
                kind, name: "아주 긴 이름".repeat(30), frame: Rect::new(-50.0, 40.0, 900.0, 700.0), ..Face::default()
            };
        let order = Order {
            boards: vec![Board { size: (1600.0, 900.0), area }],
            faces: kinds.map(face).to_vec(),
            scene: Scene::Hill,
            bar: Bar::default(),
            then: Moment { date: Date { year: 2026, month: 12, day: 23 }, minute: 5 },
            scale: 1.5,
            radius: 7.0,
            apart: true,
        };
        let one = paint(&[Order { apart: false, ..order.clone() }, order]).unwrap();
        assert_eq!((one[0].len(), one[1].len()), (1, kinds.len() + 1));
        assert!(one[1].iter().all(|piece| area.inset(-0.01, -0.01).overlap(piece.area) == piece.area));
        // A tiny window has room for nothing, which is no reason to fail.
        let tiny = kinds.map(|kind| Face { frame: Rect::new(10.0, 10.0, 20.0, 12.0), ..face(kind) }).to_vec();
        let boards = vec![Board { size: (1600.0, 900.0), area }];
        let order = Order { faces: tiny, boards, ..Order { apart: false, ..sample_order() } };
        assert_eq!(paint(&[order]).unwrap()[0].len(), 1);
    }

    fn sample_order() -> Order {
        Order {
            boards: Vec::new(),
            faces: Vec::new(),
            scene: Scene::Crossing,
            bar: Bar::default(),
            then: Moment { date: Date { year: 2026, month: 12, day: 23 }, minute: 5 },
            scale: 1.0,
            radius: 0.0,
            apart: false,
        }
    }
}
