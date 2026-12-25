//! The line itself, and under it what its words were read as.

use super::*;
use trellis_words::Language;
use tsuta_index::{Part, Topic, What as Meaning};
use tsuta_ui::outline::Corner;

const LETTERS: Style = Style::new(L.letters, Weight::Semibold).tracked(-0.035);
/// Upper and lower end of the marks behind the words.
const WORDS: (f32, f32) = (L.line / 2.0 + 1.0 - L.word / 2.0, L.line / 2.0 + 1.0 + L.word / 2.0);

/// Beside the text of a chip.
const SIGN_GAP: f32 = 9.0;
const CUT_GAP: f32 = 7.0;
/// Around the small button in it.
const CUT_EDGE: f32 = (L.chip - L.chip_cut) / 2.0;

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
        answer.line.parts.iter().filter(stands).collect()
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
                let first = self.answer.as_ref().and_then(|answer| answer.line.commands.first());
                first.and_then(|called| deeds::deed(called.id)).map_or(Icon::Edit, |deed| deed.icon)
            }
        }
    }

    pub(super) fn paint_line(&mut self, canvas: &mut Canvas, places: &Places, view: &View) {
        let (desk, pane) = (view.desk, places.pane);
        parts::sign(
            canvas,
            Icon::Search,
            Rect::new(pane.x + (L.line_left - L.line_icon) * 0.61, pane.y, L.line_icon, L.line)
                .centered(L.line_icon, L.line_icon),
            desk.ink,
        );
        self.field.area =
            Rect::new(pane.x + L.line_left, pane.y + L.line * 0.2, pane.w - L.line_left - L.line_right, L.line * 0.6);
        self.field.stops = stops(canvas, self.field.text());
        self.field.follow_caret();
        let spans: Vec<_> = self.parts().iter().map(|part| part.span.clone()).collect();
        let chips = self.chips(canvas, places);
        let end = self.field.stops.last().map_or(0.0, |(_, x)| *x);
        if end <= self.field.area.w {
            let left = self.field.area.x;
            let words = spans.iter().map(|span| {
                let (from, to) = (self.field.x_of(span.start), self.field.x_of(span.end));
                Rect::new(left + from - L.word_side, pane.y + WORDS.0, to - from + 2.0 * L.word_side, L.word)
            });
            let words: Vec<Rect> = words.collect();
            words.iter().for_each(|word| canvas.round(*word, L.word_radius, desk.band.fade(L.word_ground)));
            stems(canvas, &words, &chips, desk.band);
        }
        self.write_line(canvas, view);
        self.cuts = chips.iter().map(|chip| cut_of(chip.area)).collect();
        for (index, chip) in chips.iter().enumerate() {
            let (area, cut) = (chip.area, cut_of(chip.area));
            canvas.round(area, L.chip_radius, desk.band.fade(L.chip_ground));
            let sign = Rect::new(area.x + L.chip_pad, area.y, L.chip_icon, area.h).centered(L.chip_icon, L.chip_icon);
            parts::sign(canvas, chip.icon, sign, desk.ink);
            let left = sign.right() + SIGN_GAP;
            canvas.text(&chip.label, Rect::new(left, area.y, cut.x - CUT_GAP + 1.0 - left, area.h), bold(L.chip_text), desk.ink);
            let over = self.over == Some(Spot::Cut(index));
            if over {
                canvas.round(cut, L.chip_radius - 2.0, desk.fill_strong);
            }
            parts::sign(
                canvas,
                Icon::Close,
                cut.centered(L.chip_cut * 0.43, L.chip_cut * 0.43),
                if over { desk.ink } else { desk.ink_soft },
            );
            self.paint_focus(canvas, Spot::Cut(index), cut, L.chip_radius - 2.0, view);
        }
        if chips.is_empty() {
            let line = Rect::new(self.field.area.x + 2.0, pane.y + L.chips, self.field.area.w - 2.0, L.chip);
            canvas.text(&advice(view.state, self.field.text()), line, parts::text(L.chip_text), desk.ink_soft);
        }
    }

    fn write_line(&self, canvas: &mut Canvas, view: &View) {
        let (desk, field, area) = (view.desk, &self.field, self.field.area);
        let left = area.x - field.scroll;
        let line = Rect::new(area.x, area.center().y - L.letters * 0.53, area.w, L.letters * 1.06);
        let (from, to) = (field.x_of(field.selection().start), field.x_of(field.selection().end));
        canvas.clipped(area.inset(-L.word_side, 0.0), |canvas| {
            if to > from {
                canvas.round(Rect::new(left + from, line.y - 4.0, to - from, line.h + 8.0), 4.0, desk.accent.fade(0.3));
            }
            if field.text().is_empty() {
                let hint = either("찾을 것이나 할 일을 적으세요", "Type what to find or to do");
                canvas.text(hint, Rect { x: left, ..area }, set(L.letters, Weight::Medium, -0.035), desk.ink_faint);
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
                canvas.fill(Rect::new(left + from, line.bottom() + 1.0, to - from, 2.0), desk.accent);
            }
            let behind = match field.caret() {
                0 if field.text().is_empty() => -L.letters / 7.0,
                0 => -L.letters / 12.0,
                _ => L.letters / 8.0,
            };
            let width = (L.letters / 12.0).max(1.5);
            let caret = Rect::new(canvas.snap(left + field.caret_x() + behind), line.y, width, line.h);
            canvas.round(caret, width / 2.0, desk.accent);
        });
    }

    fn chips(&self, canvas: &mut Canvas, places: &Places) -> Vec<Chip> {
        const AROUND: f32 = L.chip_pad + L.chip_icon + SIGN_GAP + CUT_GAP + L.chip_cut + CUT_EDGE;
        let (pane, gap) = (places.pane, 10.0);
        let known = self.parts();
        let widths: Vec<f32> =
            self.labels().iter().map(|label| AROUND + canvas.width(label, bold(L.chip_text)).ceil() + 1.0).collect();
        let room = pane.w - L.chip_left - L.side_right - gap * known.len().saturating_sub(1) as f32;
        let most = widest(&widths, room);
        let mut x = pane.x + L.chip_left;
        let place = |(part, width): (&&Part, f32)| {
            let area = Rect::new(x, pane.y + L.chips, width.min(most), L.chip);
            x = area.right() + gap;
            Chip { icon: self.sign_of(part), label: part.label(Language::current()), area }
        };
        known.iter().zip(widths).map(place).collect()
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

fn stops(canvas: &mut Canvas, text: &str) -> Vec<(usize, f32)> {
    let mut stops = canvas.stops_of(text, LETTERS);
    let mut spaces = 0.0;
    let letters = text.chars();
    for ((_, x), letter) in stops.iter_mut().skip(1).zip(letters) {
        spaces += f32::from(letter == ' ');
        *x += spaces * L.words_apart;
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
fn stems(canvas: &Canvas, words: &[Rect], chips: &[Chip], color: Color) {
    let ways: Vec<(f32, f32)> = words
        .iter()
        .zip(chips)
        .map(|(word, chip)| {
            let (from, chip) = (word.center().x, chip.area);
            let straight = (chip.x + 18.0..=chip.right() - 18.0).contains(&from);
            (from, if straight { from } else { chip.x + (chip.w / 2.0).min(34.0) })
        })
        .collect();
    // A third of the way down lies above the lanes, and a third below.
    let third = (L.chips - WORDS.1) / 3.0;
    let turns = ways.iter().filter(|(from, to)| from != to).count();
    let gap = if turns > 1 { (third / (turns - 1) as f32).min(13.0) } else { 0.0 };
    let half = if turns > 3 { L.stem_crowded } else { L.stem } / 2.0;
    let mut lane = 0;
    for ((from, to), word) in ways.into_iter().zip(words) {
        let (above, below) = (word.bottom(), word.bottom() + L.chips - WORDS.1);
        let mut middle = above + third;
        if from != to {
            // The outer ones to the right run higher, to the left lower.
            middle += if to > from { turns - 1 - lane } else { lane } as f32 * gap;
            lane += 1;
        }
        if let Some(shape) = canvas.shape_of(&stem((from, above), (to, below), middle, half)) {
            canvas.fill_shape(&shape, color);
        }
    }
}

fn stem((from, above): (f32, f32), (to, below): (f32, f32), middle: f32, half: f32) -> Vec<Corner> {
    let corner = |x: f32, y: f32, radius: f32| Corner { at: Point { x, y }, radius };
    let wide = half + L.stem_flare;
    // The ends reach a little into what they join.
    let (above, below) = (above - 1.0, below + 1.0);
    let mut corners =
        vec![corner(from - wide, above - 2.0, 0.0), corner(from + wide, above - 2.0, 0.0), corner(from + wide, above, 0.0)];
    corners.push(corner(from + half, above, L.stem_flare));
    let turn = |right: bool, near: bool| {
        // Seen along the way the outer corners are rounder than the inner ones.
        let (side, way) = (if right { half } else { -half }, if to > from { 1.0 } else { -1.0 });
        let outer = (side * way > 0.0) != near;
        let x = if near { from } else { to };
        corner(x + side, middle - side * way, if outer { L.stem_turn + half } else { (L.stem_turn - half).max(0.0) })
    };
    if from != to {
        corners.extend([turn(true, true), turn(true, false)]);
    }
    corners.push(corner(to + half, below, L.stem_flare));
    corners.extend([corner(to + wide, below, 0.0), corner(to + wide, below + 2.0, 0.0)]);
    corners.extend([corner(to - wide, below + 2.0, 0.0), corner(to - wide, below, 0.0)]);
    corners.push(corner(to - half, below, L.stem_flare));
    if from != to {
        corners.extend([turn(false, false), turn(false, true)]);
    }
    corners.extend([corner(from - half, above, L.stem_flare), corner(from - wide, above, 0.0)]);
    corners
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
    fn words_keep_their_places() {
        let words: Vec<_> = words_of(" 지난주  온실").collect();
        assert_eq!(words, [(1, "지난주"), (12, "온실")]);
    }
}
