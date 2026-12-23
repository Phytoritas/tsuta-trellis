//! One line of editable text with selection, undo and Korean composition.

use crate::geometry::Rect;
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub struct TextField {
    text: String,
    caret: usize,
    /// The other end of the selection.
    anchor: usize,
    /// The syllable the input method is still working on.
    composing: Option<Range<usize>>,
    past: Vec<(String, usize, usize)>,
    /// Where the text was drawn last, with the horizontal position of every character.
    pub area: Rect,
    pub stops: Vec<(usize, f32)>,
    pub scroll: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Letter,
    Word,
    Line,
}

impl TextField {
    /// Starts with everything selected.
    pub fn new(text: &str) -> TextField {
        TextField { text: text.to_owned(), caret: text.len(), ..Default::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn composing(&self) -> Option<Range<usize>> {
        self.composing.clone()
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection()]
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = self.boundary(range.start);
        self.caret = self.boundary(range.end);
    }

    pub fn select_all(&mut self) {
        self.settle();
        self.select(0..self.text.len());
    }

    /// Replaces the selection. Line breaks and other control characters are left out.
    pub fn insert(&mut self, text: &str) {
        self.settle();
        let clean: String = text.chars().filter(|letter| !letter.is_control()).collect();
        if clean.is_empty() && self.selection().is_empty() {
            return;
        }
        self.remember();
        self.replace(self.selection(), &clean);
    }

    /// Shows what the input method has so far. An empty text ends the composition.
    pub fn compose(&mut self, text: &str) {
        let range = match self.composing.take() {
            Some(range) => range,
            None if text.is_empty() => return,
            None => {
                self.remember();
                self.selection()
            }
        };
        let start = range.start;
        self.replace(range, text);
        if !text.is_empty() {
            self.composing = Some(start..start + text.len());
        }
    }

    /// Puts the finished syllable in place of the unfinished one.
    pub fn commit(&mut self, text: &str) {
        let range = match self.composing.take() {
            Some(range) => range,
            None => {
                self.remember();
                self.selection()
            }
        };
        self.replace(range, text);
    }

    /// Keeps an unfinished syllable as it is.
    pub fn settle(&mut self) {
        self.composing = None;
    }

    pub fn move_back(&mut self, step: Step, extend: bool) {
        self.settle();
        let selection = self.selection();
        self.caret = match step {
            Step::Letter if !extend && !selection.is_empty() => selection.start,
            _ => self.before(self.caret, step),
        };
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub fn move_on(&mut self, step: Step, extend: bool) {
        self.settle();
        let selection = self.selection();
        self.caret = match step {
            Step::Letter if !extend && !selection.is_empty() => selection.end,
            _ => self.after(self.caret, step),
        };
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub fn delete_back(&mut self, step: Step) {
        self.settle();
        let mut range = self.selection();
        if range.is_empty() {
            range.start = self.before(self.caret, step);
        }
        self.delete(range);
    }

    pub fn delete_on(&mut self, step: Step) {
        self.settle();
        let mut range = self.selection();
        if range.is_empty() {
            range.end = self.after(self.caret, step);
        }
        self.delete(range);
    }

    pub fn undo(&mut self) {
        self.settle();
        if let Some((text, caret, anchor)) = self.past.pop() {
            self.text = text;
            self.caret = caret;
            self.anchor = anchor;
        }
    }

    /// Puts the caret at a horizontal position of the window.
    pub fn press(&mut self, x: f32, extend: bool) {
        self.settle();
        self.caret = self.index_at(x);
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub fn select_word_at(&mut self, x: f32) {
        self.settle();
        let index = self.index_at(x);
        let is_word = |letter: char| letter.is_alphanumeric();
        let start = self.text[..index].rfind(|letter| !is_word(letter)).map_or(0, |at| self.after(at, Step::Letter));
        let end = self.text[index..].find(|letter| !is_word(letter)).map_or(self.text.len(), |at| index + at);
        self.select(start..end.max(start));
    }

    /// Horizontal position of the caret inside the text.
    pub fn caret_x(&self) -> f32 {
        self.x_of(self.caret)
    }

    pub fn x_of(&self, index: usize) -> f32 {
        self.stops.iter().rev().find(|(at, _)| *at <= index).map_or(0.0, |(_, x)| *x)
    }

    /// Moves the visible part so that the caret stays inside.
    pub fn follow_caret(&mut self) {
        let end = self.stops.last().map_or(0.0, |(_, x)| *x);
        let caret = self.caret_x();
        self.scroll = self.scroll.min((end - self.area.w + 2.0).max(0.0));
        if caret < self.scroll {
            self.scroll = caret;
        } else if caret > self.scroll + self.area.w - 2.0 {
            self.scroll = caret - self.area.w + 2.0;
        }
    }

    fn index_at(&self, x: f32) -> usize {
        let inside = x - self.area.x + self.scroll;
        let nearest = self.stops.iter().min_by(|a, b| (a.1 - inside).abs().total_cmp(&(b.1 - inside).abs()));
        self.boundary(nearest.map_or(self.text.len(), |(index, _)| *index))
    }

    fn boundary(&self, index: usize) -> usize {
        let mut index = index.min(self.text.len());
        while !self.text.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    fn before(&self, index: usize, step: Step) -> usize {
        let left = &self.text[..index];
        match step {
            Step::Line => 0,
            Step::Letter => left.char_indices().rev().find(|(_, letter)| !joins(*letter)).map_or(0, |(at, _)| at),
            Step::Word => {
                let word = left.trim_end_matches(|letter: char| !letter.is_alphanumeric());
                word.trim_end_matches(char::is_alphanumeric).len()
            }
        }
    }

    fn after(&self, index: usize, step: Step) -> usize {
        let right = &self.text[index..];
        match step {
            Step::Line => self.text.len(),
            Step::Letter => {
                let next = right.char_indices().skip(1).find(|(_, letter)| !joins(*letter));
                next.map_or(self.text.len(), |(at, _)| index + at)
            }
            Step::Word => {
                let rest = right.trim_start_matches(char::is_alphanumeric);
                let rest = rest.trim_start_matches(|letter: char| !letter.is_alphanumeric());
                self.text.len() - rest.len()
            }
        }
    }

    fn delete(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.remember();
            self.replace(range, "");
        }
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        self.text.replace_range(range.clone(), text);
        self.caret = range.start + text.len();
        self.anchor = self.caret;
    }

    fn remember(&mut self) {
        self.past.push((self.text.clone(), self.caret, self.anchor));
        if self.past.len() > 200 {
            self.past.remove(0);
        }
    }
}

/// Characters that belong to the one before them.
fn joins(letter: char) -> bool {
    matches!(letter,
        '\u{0300}'..='\u{036F}' | '\u{1160}'..='\u{11FF}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}'
        | '\u{1F3FB}'..='\u{1F3FF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_typing_replaces_the_unfinished_syllable() {
        let mut field = TextField::new("");
        for step in ["ㄱ", "고", "과"] {
            field.compose(step);
        }
        assert_eq!(field.text(), "과");
        assert_eq!(field.composing(), Some(0..3));
        field.compose("괏");
        field.commit("과");
        field.compose("시");
        field.compose("실");
        field.commit("실");
        field.insert("_03");
        assert_eq!(field.text(), "과실_03");
        assert_eq!(field.caret(), field.text().len());
    }

    #[test]
    fn cancelled_composition_leaves_nothing() {
        let mut field = TextField::new("가");
        field.move_on(Step::Line, false);
        field.compose("ㄴ");
        field.compose("");
        assert_eq!(field.text(), "가");
        assert_eq!(field.composing(), None);
    }

    #[test]
    fn moves_and_deletes_by_letter_and_word() {
        let mut field = TextField::new("당도 측정 원본");
        field.move_on(Step::Line, false);
        field.move_back(Step::Word, false);
        assert_eq!(&field.text()[field.caret()..], "원본");
        field.delete_back(Step::Word);
        assert_eq!(field.text(), "당도 원본");
        field.undo();
        assert_eq!(field.text(), "당도 측정 원본");
        field.select_all();
        field.insert("새 이름\n");
        assert_eq!(field.text(), "새 이름");
        field.delete_back(Step::Letter);
        assert_eq!(field.text(), "새 이");
        field.move_back(Step::Letter, true);
        assert_eq!(field.selected(), "이");
    }
}
