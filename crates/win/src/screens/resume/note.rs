//! Several lines of the user's own words. The host knows fields of one line, so the field always holds the places of
//! the line with the caret, and this file moves it from line to line.

use crate::panel::{Key, Mods, View};
use std::ops::Range;
use tsuta_ui::canvas::{Canvas, Style};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::text_field::TextField;

/// Longer notes belong into a document.
const MOST: usize = 600;

/// A part of the text, its place and the places of its letters.
type Line = (Range<usize>, Rect, Vec<(usize, f32)>);

#[derive(Default)]
pub struct Note {
    pub field: TextField,
    /// As it was painted last, with the places of the letters.
    lines: Vec<Line>,
    /// The first line that is seen.
    first: usize,
}

impl Note {
    pub fn new(text: &str) -> Note {
        let mut field = TextField::new(text);
        // A new field has everything selected, and the first letter would take the place of all of it.
        field.select(text.len()..text.len());
        Note { field, ..Note::default() }
    }

    fn line_of_caret(&self) -> usize {
        let caret = self.field.caret();
        self.lines.iter().rposition(|(range, ..)| range.start <= caret).unwrap_or(0)
    }

    /// Before the host puts the caret, the field gets the line that lies there.
    pub fn point_to(&mut self, at: Point) {
        let line = self.lines.iter().rposition(|(_, area, _)| at.y >= area.y).unwrap_or(0);
        self.take_line(line);
    }

    fn take_line(&mut self, line: usize) {
        if let Some((_, area, stops)) = self.lines.get(line) {
            (self.field.area, self.field.stops, self.field.scroll) = (*area, stops.clone(), 0.0);
        }
    }

    /// Keys that mean something else than in a single line. Returns whether it was one of them.
    pub fn key(&mut self, key: Key, mods: Mods) -> bool {
        let line = self.line_of_caret();
        let x = self.field.area.x + self.field.caret_x();
        match key {
            Key::Enter if self.field.text().len() < MOST => {
                self.field.settle();
                self.field.commit("\n");
            }
            Key::Up | Key::Down => {
                let next =
                    if key == Key::Up { line.checked_sub(1) } else { Some(line + 1).filter(|next| *next < self.lines.len()) };
                match next {
                    Some(next) => {
                        self.take_line(next);
                        self.field.press(x, mods.shift);
                    }
                    None => self.put(if key == Key::Up { 0 } else { self.field.text().len() }, mods.shift),
                }
            }
            Key::Home | Key::End if !mods.ctrl => {
                let Some((range, ..)) = self.lines.get(line) else { return true };
                let end = self.field.text()[range.clone()].trim_end_matches('\n').len() + range.start;
                self.put(if key == Key::Home { range.start } else { end }, mods.shift);
            }
            _ => return false,
        }
        true
    }

    fn put(&mut self, at: usize, extend: bool) {
        self.field.settle();
        let selection = self.field.selection();
        let anchor = if self.field.caret() == selection.start { selection.end } else { selection.start };
        self.field.select(if extend { anchor..at } else { at..at });
    }

    /// Paints the text and tells the field where its letters are.
    pub fn paint(&mut self, canvas: &mut Canvas, area: Rect, style: Style, height: f32, hint: &str, view: &View) {
        let desk = view.desk;
        let words = self.field.text().to_owned();
        let step = style.size * height;
        let ranges = wrapped(canvas, &words, area.w - 4.0, style);
        let room = ((area.h + 1.0) / step).floor().max(1.0) as usize;
        let caret = self.field.caret();
        let at = ranges.iter().rposition(|range| range.start <= caret).unwrap_or(0);
        self.first = self.first.min(at).max((at + 1).saturating_sub(room)).min(ranges.len().saturating_sub(room));
        let first = self.first;
        self.lines = ranges
            .into_iter()
            .enumerate()
            .map(|(index, range)| {
                let place = Rect::new(area.x, area.y + (index as f32 - first as f32) * step, area.w, step);
                let line = words[range.clone()].trim_end_matches('\n');
                let stops = canvas.stops_of(line, style).into_iter().map(|(at, x)| (at + range.start, x)).collect();
                (range, place, stops)
            })
            .collect();
        self.take_line(at);
        let (selection, composing) = (self.field.selection(), self.field.composing());
        if words.is_empty() {
            canvas.text(hint, Rect { h: step, ..area }, style, desk.note_soft);
        }
        for (range, place, stops) in self.lines.iter().skip(first).take(room) {
            let x_of = |index: usize| stops.iter().rev().find(|(at, _)| *at <= index).map_or(0.0, |(_, x)| *x);
            let part = |wanted: &Range<usize>| {
                let (from, to) = (wanted.start.max(range.start), wanted.end.min(range.end));
                (from < to).then(|| (x_of(from), x_of(to)))
            };
            if let Some((from, to)) = part(&selection) {
                canvas.round(
                    Rect::new(place.x + from, place.y + 2.0, (to - from).max(3.0), step - 4.0),
                    3.0,
                    desk.note_ink.alpha(0.16),
                );
            }
            canvas.text(words[range.clone()].trim_end_matches('\n'), Rect { w: place.w + 6.0, ..*place }, style, desk.note_ink);
            if let Some((from, to)) = composing.as_ref().and_then(part) {
                canvas.fill(Rect::new(place.x + from, place.y + step - 4.0, to - from, 1.4), desk.note_ink);
            }
        }
        let line = Rect::new(canvas.snap(area.x + self.field.caret_x()), self.field.area.y + step * 0.14, 2.0, step * 0.72);
        canvas.round(line, 1.0, desk.note_ink);
    }
}

/// The lines of a text in a width. Every range ends where the next one begins, with the line break in it.
pub fn wrapped(canvas: &mut Canvas, text: &str, width: f32, style: Style) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    // Where a line can end, and how wide it is until there.
    let mut gap: Option<(usize, f32)> = None;
    for (index, letter) in text.char_indices() {
        let after = index + letter.len_utf8();
        if letter == '\n' {
            lines.push(start..after);
            (start, used, gap) = (after, 0.0, None);
            continue;
        }
        let advance = canvas.advance(letter, style);
        if used + advance > width && letter != ' ' && index > start {
            let (at, before) = gap.unwrap_or((index, used));
            lines.push(start..at);
            (start, used, gap) = (at, used - before, None);
        }
        used += advance;
        if letter == ' ' {
            gap = Some((after, used));
        }
    }
    lines.push(start..text.len());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_ui::canvas::Weight;
    use tsuta_ui::graphics::Device;

    const STYLE: Style = Style::new(20.0, Weight::Regular);

    fn texts<'a>(canvas: &mut Canvas, text: &'a str, width: f32) -> Vec<&'a str> {
        wrapped(canvas, text, width, STYLE).into_iter().map(|range| &text[range]).collect()
    }

    #[test]
    fn lines_end_between_words() {
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let word = canvas.width("표지에", STYLE);
        assert_eq!(texts(&mut canvas, "표지에 표지에 표지에", word * 2.4), ["표지에 표지에 ", "표지에"]);
        assert_eq!(texts(&mut canvas, "가\n\n나", 500.0), ["가\n", "\n", "나"]);
        assert_eq!(texts(&mut canvas, "", 500.0), [""]);
        // A word without an end is cut anywhere, and everything is still there.
        let long = "가".repeat(40);
        let cut = texts(&mut canvas, &long, word * 1.5);
        assert!(cut.len() > 5);
        assert_eq!(cut.concat(), long);
        assert_eq!(texts(&mut canvas, "가나다", 1.0).concat(), "가나다");
    }

    #[test]
    fn the_caret_goes_from_line_to_line() {
        let state = crate::demo::state(false);
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let area = Rect::new(10.0, 20.0, 400.0, 90.0);
        let shown = crate::shown::Shown::new(
            None,
            Box::new(super::super::Resume::default()),
            tsuta_ui::layers::Stage::without_window(&canvas.device, 1.0),
            Default::default(),
            1.0,
            Default::default(),
        );
        let view = shown.view(&state);
        let mut note = Note::new("가나다라\n마바사아\n자차");
        let mods = Mods::default();
        note.paint(&mut canvas, area, STYLE, 1.5, "", &view);
        assert!(note.key(Key::Up, mods));
        note.paint(&mut canvas, area, STYLE, 1.5, "", &view);
        assert_eq!(&note.field.text()[..note.field.caret()], "가나다라\n마바");
        assert!(note.key(Key::End, mods));
        assert_eq!(&note.field.text()[..note.field.caret()], "가나다라\n마바사아");
        note.paint(&mut canvas, area, STYLE, 1.5, "", &view);
        note.key(Key::Home, Mods { shift: true, ..mods });
        assert_eq!(note.field.selected(), "마바사아");
        note.key(Key::Enter, mods);
        assert_eq!(note.field.text(), "가나다라\n\n\n자차");
        note.paint(&mut canvas, area, STYLE, 1.5, "", &view);
        note.point_to(Point { x: 12.0, y: 25.0 });
        note.field.press(12.0, false);
        assert_eq!(note.field.caret(), 0);
        note.key(Key::Up, mods);
        assert_eq!(note.field.caret(), 0);
        assert!(!note.key(Key::Left, mods));
    }
}
