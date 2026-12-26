//! What takes the room in a folder. The panel lists the largest parts, the large view shows a map of tiles.

use super::*;
use crate::canvas::{Align, Keep};
use crate::format;
use crate::weighing::{Kind, Part};
use trellis_files::api::FolderTotals;
use trellis_words::words;

const WHITE: Color = Color::rgb(0xFFFFFF);
/// Half of the space between two tiles.
const GAP: f32 = 2.0;
/// One line of the list.
const LINE: f32 = 35.0;

/// Size and number of files, also while they are being counted.
pub(super) fn sum(totals: &FolderTotals) -> String {
    let more = if totals.complete { "" } else { words().counting };
    (words().map_total)(&format::size(totals.bytes), totals.files, more)
}

fn name(part: &Part) -> String {
    match part.kind {
        Kind::Folder | Kind::File => part.name.to_string_lossy().into_owned(),
        Kind::Files => (words().map_files)(part.count),
        Kind::Rest => (words().map_rest)(&format::count(part.count)),
    }
}

fn percent(bytes: u64, all: u64) -> String {
    let part = bytes as f64 * 100.0 / all.max(1) as f64;
    if part < 9.95 { format!("{part:.1}%") } else { format!("{part:.0}%") }
}

impl App {
    /// The largest parts of the chosen folder. Returns where the list ends.
    pub(super) fn paint_weights(&mut self, canvas: &mut Canvas, area: Rect) -> f32 {
        let theme = self.theme;
        let Some(weighing) = &self.subject.weighing else {
            return area.y;
        };
        let room = ((area.h - 14.0) / LINE).max(1.0) as usize;
        let (since, complete, all) = (weighing.since, weighing.complete, weighing.total().bytes);
        let parts: Vec<Part> = weighing.parts.iter().take(room).cloned().collect();
        let height = if parts.is_empty() { (area.w * 0.62).min(area.h) } else { parts.len() as f32 * LINE + 14.0 };
        let card = Rect { h: height, ..area };
        canvas.round(card, 12.0, theme.sheet);
        canvas.outline(card, 12.0, 1.0, theme.rim.fade(0.5));
        self.react(card, Target::PreviewPicture);
        if parts.is_empty() {
            if complete {
                canvas.text(words().map_empty, card, SMALL.aligned(Align::Center), theme.ink_soft);
            } else {
                self.spinner(canvas, card.center(), 11.0, since);
            }
            return card.bottom();
        }
        let most = parts[0].bytes.max(1) as f32;
        for (index, part) in parts.iter().enumerate() {
            let row = Rect::new(card.x + 5.0, card.y + 7.0 + LINE * index as f32, card.w - 10.0, LINE);
            if part.leads() {
                self.react(row, Target::Part(index));
                if self.hot(row) {
                    canvas.round(row.inset(0.0, 1.0), 7.0, theme.hover);
                }
            }
            let sign = Rect::new(row.x + 7.0, row.y + 4.0, 16.0, 16.0);
            match part.kind {
                Kind::Folder => self.paint_folder(canvas, &self.subject.path.join(&part.name), None, sign, theme.folder, 1.0),
                Kind::File => {
                    let (icon, light, dark) = format::Kind::of(&part.name).symbol();
                    canvas.icon(icon, sign, 1.2, if theme.dark { dark } else { light });
                }
                _ => canvas.icon(Icon::Page, sign, 1.2, theme.ink_faint),
            }
            let line = Rect::new(sign.right() + 7.0, row.y + 3.0, row.right() - sign.right() - 16.0, 18.0);
            let size = format::size(part.bytes);
            let width = canvas.width(&size, SMALL) + 1.0;
            canvas.text(&size, line, SMALL.aligned(Align::Right), theme.ink_soft);
            let text = name(part);
            let keep = if matches!(part.kind, Kind::File | Kind::Folder) { Keep::Ends } else { Keep::Start };
            canvas.text(&text, Rect { w: line.w - width - 10.0, ..line }, SMALL.keeping(keep), theme.ink);
            self.hint(row, &format!("{text}\n{size}, {}", percent(part.bytes, all)));
            let bar = Rect::new(line.x, row.y + 25.0, line.w, 4.0);
            canvas.round(bar, 2.0, theme.line);
            canvas.round(Rect { w: (bar.w * part.bytes as f32 / most).max(4.0), ..bar }, 2.0, theme.accent.alpha(0.75));
        }
        card.bottom()
    }

    /// One tile for each part of the chosen folder, as large as its share.
    pub(super) fn paint_map(&mut self, canvas: &mut Canvas, room: Rect) {
        const BIG: Style = Style::new(18.0, Weight::Bold);
        const USUAL: Style = Style::new(13.5, Weight::Bold);
        let theme = self.theme;
        let Some(weighing) = &mut self.subject.weighing else {
            return;
        };
        let room = canvas.snapped(room);
        weighing.lay_out(room);
        let (since, complete, all) = (weighing.since, weighing.complete, weighing.total().bytes);
        let parts = weighing.parts.clone();
        let Some(most) = parts.first().map(|part| part.bytes.max(1) as f32) else {
            if complete {
                let card = room.centered(360.0f32.min(room.w), 120.0f32.min(room.h));
                canvas.round(card, 14.0, theme.popup);
                self.react(card, Target::Blank);
                canvas.text(words().map_empty, card, BODY.aligned(Align::Center), theme.ink_soft);
            } else {
                self.spinner(canvas, room.center(), 14.0, since);
            }
            return;
        };
        for (index, part) in parts.iter().enumerate() {
            let tile = canvas.snapped(part.tile()).inset(GAP, GAP);
            if tile.is_empty() {
                continue;
            }
            let (deep, bright) = match part.kind {
                Kind::Folder => (0x17493C, 0x2C8C66),
                Kind::File => (0x1A4157, 0x2A7096),
                Kind::Files | Kind::Rest => (0x2C4145, 0x40595D),
            };
            let color = Color::rgb(deep).mix(Color::rgb(bright), (part.bytes as f32 / most).sqrt());
            let radius = 9.0f32.min(tile.w.min(tile.h) / 3.0);
            let (from, to) = (Point { x: tile.x, y: tile.y }, Point { x: tile.x, y: tile.bottom() });
            // White letters need a dark ground, also when the window behind it is bright.
            let (upper, lower) = if theme.dark { (0.88, 0.8) } else { (0.97, 0.94) };
            canvas.blend(tile, radius, from, to, &[(0.0, color.mix(WHITE, 0.1).alpha(upper)), (1.0, color.alpha(lower))]);
            canvas.blend_outline(tile, radius, 1.0, from, to, &[(0.0, WHITE.alpha(0.34)), (1.0, WHITE.alpha(0.08))]);
            self.react(tile, if part.leads() { Target::Part(index) } else { Target::Blank });
            let (text, size) = (name(part), format::size(part.bytes));
            let share = percent(part.bytes, all);
            if self.hot(tile) {
                canvas.round(tile, radius, WHITE.alpha(if part.leads() { 0.1 } else { 0.04 }));
                canvas.outline(tile, radius, 1.5, WHITE.alpha(if part.leads() { 0.7 } else { 0.3 }));
                let files = match part.kind {
                    Kind::Folder => (words().map_count)(part.count),
                    _ => String::new(),
                };
                self.hint(tile, &format!("{text}\n{size}, {share}{files}"));
            }
            let style = if tile.w > 230.0 && tile.h > 110.0 { BIG } else { USUAL };
            // In a narrow tile the beginning of a name says more than its ending.
            let both = matches!(part.kind, Kind::File | Kind::Folder) && tile.w > 130.0;
            let style = style.keeping(if both { Keep::Ends } else { Keep::Start });
            let inner = tile.inset(if style.size > 15.0 { 14.0 } else { 9.0 }, 0.0);
            if inner.w < 34.0 || tile.h < 22.0 {
                continue;
            }
            let (line, note) = (style.line_height(), SMALL.line_height());
            let two = tile.h > line + note + 12.0;
            let top = if two { tile.y + if style.size > 15.0 { 11.0 } else { 7.0 } } else { tile.center().y - line / 2.0 };
            canvas.text(&text, Rect::new(inner.x, top, inner.w, line), style, WHITE);
            if two {
                let words = format!("{size} · {share}");
                let words = if canvas.width(&words, SMALL) > inner.w { &size } else { &words };
                canvas.text(words, Rect::new(inner.x, top + line + 1.0, inner.w, note), SMALL, WHITE.alpha(0.78));
            }
        }
        // Wide tiles would show the steps between two shades.
        canvas.grain(room, 0.02);
    }
}
