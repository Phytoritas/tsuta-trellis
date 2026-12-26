//! The line itself, and under it what its words were read as.

use super::*;
use std::ops::Range;
use trellis_words::Language;
use tsuta_index::{Part, Topic, What as Meaning};
use tsuta_ui::outline::Corner;

const LETTERS: Style = Style::new(L.letters, Weight::Semibold);

/// Beside the text of a chip.
const SIGN_GAP: f32 = 8.5;
const CUT_GAP: f32 = 7.0;
/// Around the small button in it.
const CUT_EDGE: f32 = (L.chip - L.chip_cut) / 2.0;

/// A shorter piece of a text says nothing, so only the sign stays.
const LEAST: f32 = 26.0;

struct Chip {
    icon: Icon,
    label: String,
    area: Rect,
}

impl Find {
    /// The parts that still belong to what is written.
    fn parts(&self) -> Vec<&Part> {
        let Some(answer) = &self.answer else { return Vec::new() };
        let text = self.field.text();
        let stands = |part: &&Part| {
            let words = text.get(part.span.clone());
            words.is_some() && words == self.answered.get(part.span.clone())
        };
        let parts = self.whole_command.as_ref().map_or(answer.line.parts.as_slice(), std::slice::from_ref);
        parts.iter().filter(stands).collect()
    }

    pub(super) fn labels(&self) -> Vec<String> {
        self.parts().iter().map(|part| part.label(Language::current())).collect()
    }

    fn sign_of(&self, part: &Part) -> Icon {
        match &part.what {
            Meaning::Time(..) | Meaning::Day(_) => Icon::Calendar,
            Meaning::Clock(..) | Meaning::Length(_) => Icon::Clock,
            Meaning::Folder(_) => Icon::FolderLine,
            Meaning::Name(_) => Icon::Search,
            Meaning::Kind(topic) => topic_icon(*topic),
            Meaning::Sum | Meaning::Units => Icon::Calculator,
            Meaning::Title(_) => Icon::Edit,
            Meaning::Note => Icon::Clipboard,
            Meaning::Command => {
                if matches!(self.list.rows.first(), Some(Row::End(_))) {
                    return Icon::Close;
                }
                let first = self.answer.as_ref().and_then(|answer| answer.line.commands.first());
                first.and_then(|called| deeds::deed(called.id)).map_or(Icon::Edit, |deed| deed.icon)
            }
        }
    }

    pub(super) fn paint_line(&mut self, canvas: &mut Canvas, places: &Places, view: &View) {
        let (desk, pane) = (view.desk, places.pane);
        let ground = desk.theme.open;
        let line = Rect::new(pane.x, pane.y + L.line.0, pane.w, L.line.1);
        let sign = Rect::new(pane.x + L.left - 1.5, line.y, L.line_icon, line.h).centered(L.line_icon, L.line_icon);
        parts::sign(canvas, Icon::Search, sign, desk.ink);
        if !self.showing {
            return self.write_line(canvas, view);
        }
        let spans: Vec<_> = self.parts().iter().map(|part| part.span.clone()).collect();
        self.field.stops = stops(canvas, self.field.text(), &spans);
        self.field.follow_caret();
        let mut available = pane;
        if self.building {
            let status = either("첫 파일 목록을 만들고 있어요", "Building the first file list");
            let style = parts::small(desk.theme.dark);
            let width = canvas.width(status, style).ceil() + 2.0;
            let area = Rect::new(pane.right() - L.left - width, pane.y + L.chips, width, L.chip);
            available.w = area.x - L.chip_apart + L.side_right - pane.x;
            canvas.text(status, area, style, desk.ink_soft);
        }
        let chips = self.chips(canvas, available, desk.theme.dark);
        let end = self.field.stops.last().map_or(0.0, |(_, x)| *x);
        if end <= self.field.area.w {
            let left = self.field.area.x;
            let length = self.field.text().trim_end().len();
            let words = spans.iter().map(|span| {
                let (from, to) = (self.field.x_of(span.start), self.field.x_of(span.end));
                let more = if span.end >= length { L.word_end } else { 0.0 };
                canvas.snapped(Rect::new(left + from - L.word_side, line.y, to - from + 2.0 * L.word_side + more, line.h))
            });
            let words: Vec<Rect> = words.collect();
            words.iter().for_each(|word| canvas.round(*word, L.word_radius, ground));
            stems(canvas, &words, &chips, ground);
        }
        self.write_line(canvas, view);
        self.cuts = chips.iter().map(|chip| cut_of(chip.area)).collect();
        for (index, chip) in chips.iter().enumerate() {
            let (area, cut) = (chip.area, cut_of(chip.area));
            canvas.round(area, L.chip_radius, ground);
            let sign = Rect::new(area.x + L.chip_pad, area.y, L.chip_icon, area.h);
            let side = if chip.icon == Icon::FolderLine { L.chip_folder } else { L.chip_icon };
            parts::sign(canvas, chip.icon, sign.centered(side, side), desk.ink);
            let left = sign.right() + SIGN_GAP;
            let words = Rect::new(left, area.y, cut.x - CUT_GAP + 1.0 - left, area.h);
            if words.w >= LEAST {
                canvas.text(&chip.label, words, flat(parts::body(desk.theme.dark)), desk.ink);
            }
            let over = self.over == Some(Spot::Cut(index));
            if over {
                canvas.round(cut, L.chip_radius - CUT_EDGE + 1.0, desk.fill_strong);
            }
            let ink = if over { desk.ink } else { desk.ink_soft };
            parts::sign(canvas, Icon::Close, cut.centered(L.chip_close, L.chip_close), ink);
            self.paint_focus(canvas, Spot::Cut(index), cut, L.chip_radius - CUT_EDGE + 1.0, view);
        }
        if chips.is_empty() && !self.building {
            let line = Rect { y: pane.y + L.chips - 12.0, h: L.chip, ..self.field.area };
            canvas.text(&advice(view.state, self.field.text()), line, parts::body(desk.theme.dark), desk.ink_soft);
        }
    }

    fn write_line(&self, canvas: &mut Canvas, view: &View) {
        let (desk, field, area) = (view.desk, &self.field, self.field.area);
        let left = area.x - field.scroll;
        let line = area.inset(0.0, 7.0);
        let (from, to) = (field.x_of(field.selection().start), field.x_of(field.selection().end));
        canvas.clipped(area.inset(-L.word_side, 0.0), |canvas| {
            if to > from {
                canvas.round(Rect::new(left + from, line.y - 3.0, to - from, line.h + 6.0), 4.0, desk.accent.fade(0.3));
            }
            if field.text().is_empty() {
                let hint = either("찾을 것이나 할 일을 적으세요", "Type what to find or to do");
                canvas.text(hint, Rect { x: left, ..area }, Style::new(L.letters, Weight::Medium), desk.ink_faint);
            }
            for (index, word) in words_of(field.text()) {
                let from = field.x_of(index);
                let width = field.x_of(index + word.len()) - from + 8.0;
                if from + width > field.scroll && from < field.scroll + area.w {
                    canvas.text(word, Rect::new(left + from, area.y, width, area.h), LETTERS, desk.ink);
                }
            }
            if let Some(range) = field.composing() {
                let (from, to) = (field.x_of(range.start), field.x_of(range.end));
                canvas.fill(Rect::new(left + from, line.bottom(), to - from, 1.5), desk.accent);
            }
            // Behind a word it stands a little apart, within the mark of the word.
            let caret = field.caret();
            let behind = match caret {
                0 => -3.0,
                _ if caret == field.text().len() && !field.text().ends_with(' ') => 5.0,
                _ => -0.8,
            };
            let width = 1.0f32.max(canvas.snap(1.6));
            let caret = Rect::new(canvas.snap(left + field.caret_x() + behind), line.y, width, line.h);
            canvas.round(caret, width / 2.0, desk.accent);
        });
    }

    fn chips(&self, canvas: &mut Canvas, pane: Rect, dark: bool) -> Vec<Chip> {
        const AROUND: f32 = L.chip_pad + L.chip_icon + SIGN_GAP + CUT_GAP + L.chip_cut + CUT_EDGE;
        let (gap, style) = (L.chip_apart, flat(parts::body(dark)));
        let known = self.parts();
        let widths: Vec<f32> = self.labels().iter().map(|label| AROUND + canvas.width(label, style).ceil() + 1.0).collect();
        let room = pane.w - L.chip_left - L.side_right - gap * known.len().saturating_sub(1) as f32;
        let (most, end) = (widest(&widths, room), pane.right() - L.side_right);
        let most = if most < AROUND + LEAST {
            // Sign and button alone, and only as many as there is room for.
            (AROUND - CUT_GAP).min(room / known.len() as f32).max(L.chip_pad + L.chip_icon + L.chip_cut)
        } else {
            most
        };
        let mut x = pane.x + L.chip_left;
        let place = |(part, width): (&&Part, f32)| {
            let area = canvas.snapped(Rect::new(x, pane.y + L.chips, width.min(most), L.chip));
            x = area.right() + gap;
            Chip { icon: self.sign_of(part), label: part.label(Language::current()), area }
        };
        known.iter().zip(widths).map(place).take_while(|chip| chip.area.right() <= end + 1.0).collect()
    }

    /// A ring around what the tab key reached.
    pub(super) fn paint_focus(&self, canvas: &Canvas, spot: Spot, area: Rect, radius: f32, view: &View) {
        if self.focus == Some(spot) {
            canvas.outline(area.inset(-2.0, -2.0), radius + 2.0, 2.0, view.desk.accent);
        }
    }
}

fn topic_icon(topic: Topic) -> Icon {
    match topic {
        Topic::Pictures => Icon::Photo,
        Topic::Movies => Icon::Movie,
        Topic::Music => Icon::Note,
        Topic::Documents | Topic::WordFiles | Topic::HangulFiles | Topic::Pdfs => Icon::Document,
        Topic::Tables => Icon::Sheet,
        Topic::Slides => Icon::Computer,
        Topic::Code => Icon::TextLines,
        Topic::Archives => Icon::Zip,
        Topic::Folders => Icon::FolderLine,
        Topic::Apps => Icon::Windows,
        Topic::Fonts => Icon::Letter,
    }
}

/// What can be written, or how far the program is with reading the folders.
fn advice(state: &State, text: &str) -> String {
    if !text.trim().is_empty() {
        return String::new();
    }
    if state.find.reading {
        let known = rows::grouped(state.find.known);
        return if words::is_korean() {
            format!("파일을 모으고 있어요, 지금까지 {known}개를 찾을 수 있어요")
        } else {
            format!("Files are being gathered, {known} can be found so far")
        };
    }
    either(
        "파일 이름이나 날짜, 간단한 계산, 할 일을 적을 수 있어요",
        "File names, dates, simple sums and things to do can be written here",
    )
    .to_owned()
}

/// The words with their places in the text.
fn words_of(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut begin = 0;
    text.split(' ').filter_map(move |word| {
        let at = begin;
        begin += word.len() + 1;
        (!word.is_empty()).then_some((at, word))
    })
}

/// The places of the letters. Words that were read as different things stand further apart.
fn stops(canvas: &mut Canvas, text: &str, spans: &[Range<usize>]) -> Vec<(usize, f32)> {
    let mut stops = canvas.stops_of(text, LETTERS);
    let mut more = 0.0;
    for ((_, x), (at, letter)) in stops.iter_mut().skip(1).zip(text.char_indices()) {
        if letter == ' ' && !spans.iter().any(|span| span.contains(&at)) {
            more += L.words_apart;
        }
        *x += more;
    }
    stops
}

/// The width at which the longest chips have to end, so that all of them have room.
fn widest(widths: &[f32], room: f32) -> f32 {
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room;
    for (index, width) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - index) as f32;
        if *width > share {
            return share;
        }
        left -= width;
    }
    f32::INFINITY
}

/// The small button at the end of a chip.
fn cut_of(chip: Rect) -> Rect {
    Rect::new(chip.right() - CUT_EDGE - L.chip_cut, chip.y + CUT_EDGE, L.chip_cut, L.chip_cut)
}

/// Joins every word with its chip. Stems that have to go sideways get a lane of their own, so that they never cross.
/// They begin and end exactly at the edges, because the green is see-through and would be stronger where it lies twice.
fn stems(canvas: &Canvas, words: &[Rect], chips: &[Chip], color: Color) {
    let (Some(first), Some(chip)) = (words.first(), chips.first()) else { return };
    let ways: Vec<(f32, f32)> = words
        .iter()
        .zip(chips)
        .map(|(word, chip)| {
            // Straight down wherever the word stands above its chip.
            let (chip, inset) = (chip.area, 14.0f32.min(chip.area.w / 2.0));
            let from = word.center().x;
            let straight = from.clamp(chip.x + inset, chip.right() - inset);
            let above = (word.x + 10.0..=word.right() - 10.0).contains(&straight);
            if above { (straight, straight) } else { (from, chip.x + (chip.w / 2.0).min(30.0)) }
        })
        .collect();
    let (above, below) = (first.bottom(), chip.area.y);
    let turns = ways.iter().filter(|(from, to)| from != to).count();
    // One or two lanes divide the way down into thirds. More of them take all of it and get thinner.
    let third = (below - above) / 3.0;
    let (first, gap) = match turns {
        0..=2 => (third, third),
        _ => (L.stem_crowded, (below - above - 2.0 * L.stem_crowded) / (turns - 1) as f32),
    };
    let width = L.stem.min(gap * 0.66);
    let mut lane = 0;
    for (from, to) in ways {
        // Both sides lie on whole pixels.
        let sharp = |x: f32| canvas.snap(x - width / 2.0) + width / 2.0;
        if from == to {
            canvas.fill(Rect::new(sharp(from) - width / 2.0, above, width, below - above), color);
            continue;
        }
        // The outer ones to the right run higher, to the left lower.
        let middle = above + first + if to > from { turns - 1 - lane } else { lane } as f32 * gap;
        lane += 1;
        if let Some(shape) = canvas.shape_of(&stem((sharp(from), above), (sharp(to), below), sharp(middle), width / 2.0)) {
            canvas.fill_shape(&shape, color);
        }
    }
}

fn stem((from, above): (f32, f32), (to, below): (f32, f32), middle: f32, half: f32) -> [Corner; 8] {
    let corner = |x: f32, y: f32, radius: f32| Corner { at: Point { x, y }, radius };
    // Seen along the way the outer corners are rounder than the inner ones. A short way has less room for them.
    let room = (middle - above).min(below - middle) - half;
    let inner = (L.stem_turn - half).min(room).min((to - from).abs() / 2.0 - 2.0 * half).max(0.0);
    let turn = |outer: bool| if outer { inner + 2.0 * half } else { inner };
    let right = to > from;
    let side = if right { half } else { -half };
    [
        corner(from - half, above, 0.0),
        corner(from + half, above, 0.0),
        corner(from + half, middle - side, turn(!right)),
        corner(to + half, middle - side, turn(right)),
        corner(to + half, below, 0.0),
        corner(to - half, below, 0.0),
        corner(to - half, middle + side, turn(!right)),
        corner(from - half, middle + side, turn(right)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_chips_give_way_first() {
        assert_eq!(widest(&[100.0, 200.0], 400.0), f32::INFINITY);
        assert_eq!(widest(&[100.0, 400.0, 300.0], 500.0), 200.0);
    }

    #[test]
    fn a_stem_begins_and_ends_at_the_edges() {
        for (from, to) in [(100.0, 180.0), (180.0, 100.0), (100.0, 104.0)] {
            let corners = stem((from, 50.0), (to, 76.0), 58.0, 2.75);
            let ends: Vec<(f32, f32)> = corners.iter().map(|corner| (corner.at.x, corner.at.y)).collect();
            assert_eq!((ends[0], ends[1]), ((from - 2.75, 50.0), (from + 2.75, 50.0)));
            assert_eq!((ends[4], ends[5]), ((to + 2.75, 76.0), (to - 2.75, 76.0)));
            assert!(corners.iter().all(|corner| corner.radius >= 0.0 && (50.0..=76.0).contains(&corner.at.y)));
        }
    }

    #[test]
    fn words_keep_their_places() {
        let words: Vec<_> = words_of(" 지난주  온실").collect();
        assert_eq!(words, [(1, "지난주"), (12, "온실")]);
    }
}
