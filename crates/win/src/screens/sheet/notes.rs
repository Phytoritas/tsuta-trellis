//! 메모. Things to do and things that are done, with a line for a new one.

use super::Sheet;
use super::columns::{Branch, paint_line};
use super::layout::*;
use super::pen::{self, Button, Look};
use super::places::{Deed, Line, Section, Spot, Zone};
use crate::panel::{Cx, View};
use crate::parts;
use crate::state::Command;
use crate::words::either;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::text_field::TextField;

pub(super) fn write_words() -> &'static str {
    either("할 일 적기", "Write a task")
}

/// The line in which the words of a task are changed.
const LINE: f32 = 34.0;

impl Sheet {
    pub(super) fn note_kinds(&self, view: &View) -> Vec<Branch> {
        let notes = &view.state.notes;
        let left = notes.left();
        vec![
            Branch::counted(Icon::Edit, either("할 일", "To do"), left),
            Branch::counted(Icon::Check, either("끝낸 일", "Done"), notes.todos.len() - left),
        ]
    }

    pub(super) fn todos_shown(&self, view: &View) -> Vec<u64> {
        let done = self.branch() == 1;
        view.state.notes.todos.iter().filter(|todo| todo.done == done).map(|todo| todo.id).collect()
    }

    pub(super) fn no_todos(&self) -> (&'static str, &'static str) {
        if self.branch() == 1 {
            let hint = either("할 일을 끝내면 여기로 옮겨 와요", "Tasks move here when you tick them");
            (either("아직 끝낸 일이 없어요", "Nothing done yet"), hint)
        } else {
            let hint = either("위의 줄에 적고 Enter를 누르면 돼요", "Write in the line above and press Enter");
            (either("할 일이 없어요", "Nothing to do"), hint)
        }
    }

    /// Something that was just written is chosen as soon as it is there. It has the largest number.
    pub(super) fn wanted_entry(&mut self, view: &View) -> Option<u64> {
        let before = self.wanted.filter(|_| matches!(self.section, Section::Notes | Section::Plans))?;
        let notes = &view.state.notes;
        let ids = notes.todos.iter().map(|todo| todo.id).chain(notes.plans.iter().map(|plan| plan.id));
        let newest = ids.max().filter(|id| *id > before)?;
        self.wanted = None;
        Some(newest).filter(|id| self.entries.contains(id))
    }

    /// Remembers what is there, so that the next new entry is found.
    pub(super) fn want_new(&mut self, view: &View) {
        let notes = &view.state.notes;
        let ids = notes.todos.iter().map(|todo| todo.id).chain(notes.plans.iter().map(|plan| plan.id));
        self.wanted = Some(ids.max().unwrap_or(0));
    }

    /// Puts the words of the chosen task into their line, unless they are being changed.
    pub(super) fn load_lines(&mut self, view: &View) {
        if self.section != Section::Notes {
            return;
        }
        let Some(id) = self.chosen() else { return };
        if self.loaded != Some(id) {
            let todo = view.state.notes.todos.iter().find(|todo| todo.id == id);
            self.todo = TextField::new(todo.map_or("", |todo| &todo.text));
            self.loaded = Some(id);
        }
    }

    pub(super) fn add_todo(&mut self, cx: &mut Cx) {
        if !self.new_todo.text().trim().is_empty() {
            self.want_new(&cx.view);
            cx.send(Command::AddTodo(self.new_todo.text().to_owned()));
        }
        self.new_todo = TextField::default();
        self.repaint(Zone::List, cx);
    }

    /// Keeps the changed words of a task. An empty line changes nothing.
    pub(super) fn keep_todo(&mut self, cx: &mut Cx) {
        let Some(id) = self.loaded.take().filter(|_| self.section == Section::Notes) else { return };
        let words = self.todo.text().trim();
        let known = cx.view.state.notes.todos.iter().find(|todo| todo.id == id);
        if known.is_some_and(|todo| !words.is_empty() && todo.text != words) {
            cx.send(Command::ChangeTodo(id, words.to_owned()));
        }
    }

    pub(super) fn note_deeds(&self, view: &View) -> Vec<(Deed, Button)> {
        let Some(todo) = view.state.notes.todos.iter().find(|todo| Some(todo.id) == self.chosen()) else { return Vec::new() };
        let first = if self.writing() == Some(Line::Todo) {
            (Deed::Save, Button::main(either("저장", "Save")))
        } else {
            (Deed::Edit, Button::main(either("고치기", "Edit")))
        };
        let done = if todo.done { either("다시 하기", "Not done") } else { either("끝냄", "Done") };
        vec![first, (Deed::Done, Button::new(done)), (Deed::Remove, Button::new(either("삭제", "Remove")))]
    }

    pub(super) fn paint_todo_row(&self, canvas: &mut Canvas, view: &View, id: u64, row: Rect, look: Look) {
        let Some(todo) = view.state.notes.todos.iter().find(|todo| todo.id == id) else { return };
        pen::tick(canvas, view, Point { x: row.x + 17.0, y: row.center().y }, todo.done, look);
        let words = Rect::new(row.x + 38.0, row.y, row.w - 52.0, row.h);
        pen::task(canvas, view, &todo.text, words, todo.done, look);
    }

    pub(super) fn paint_new_todo(&mut self, canvas: &mut Canvas, view: &View) {
        let spot = Spot::Line(Line::NewTodo);
        let Some(line) = self.area_of(&spot) else { return };
        let state = (self.focus.as_ref() == Some(&spot), self.is_hovered(&spot));
        let hint = either("새 할 일을 적고 Enter", "Write a new task and press Enter");
        paint_line(canvas, view, &mut self.new_todo, line, (hint, ""), state);
    }

    /// The words of the chosen task as large as they need to be.
    fn task_height(&self, canvas: &mut Canvas, view: &View, text: &str) -> f32 {
        let details = self.frame.details;
        let style = parts::plain(15.0, view.desk.theme.dark);
        canvas.paragraph_height(text, details.w - 4.0, style).min(details.h - 31.0 - FACT * 2.0 - 24.0).max(24.0)
    }

    pub(super) fn lay_lines(&mut self, canvas: &mut Canvas, view: &View) {
        let details = self.frame.details;
        let line = |y: f32, high: f32| Rect::new(details.x, details.y + y, details.w, high);
        match self.section {
            Section::Notes => {
                let todo = view.state.notes.todos.iter().find(|todo| Some(todo.id) == self.chosen());
                if let Some(todo) = todo.filter(|_| !self.frame.flat) {
                    let writes = self.writing() == Some(Line::Todo);
                    let high = if writes { LINE } else { self.task_height(canvas, view, &todo.text) + 6.0 };
                    self.put(Zone::Details, Spot::Line(Line::Todo), line(-3.0, high));
                }
            }
            Section::Plans if self.editing => {
                self.put(Zone::Details, Spot::Line(Line::Title), line(19.0, LINE));
                self.put(Zone::Details, Spot::Line(Line::When), line(19.0 + LINE + 26.0, LINE));
            }
            _ => {}
        }
    }

    /// A line of the details that can be written in.
    pub(super) fn paint_field(&mut self, canvas: &mut Canvas, view: &View, line: Line, hint: &str) {
        let spot = Spot::Line(line);
        let Some(area) = self.area_of(&spot) else { return };
        let writes = self.focus.as_ref() == Some(&spot);
        let desk = view.desk;
        canvas.round(area, 8.0, if writes { desk.fill_strong } else { desk.fill });
        let inside = area.inset(11.0, 0.0);
        let style = pen::body(view);
        let field = self.line(line);
        if writes {
            return parts::edit(canvas, field, inside, style, hint, view);
        }
        field.area = inside;
        canvas.text(field.text(), inside, style, desk.ink);
    }

    pub(super) fn paint_note(&mut self, canvas: &mut Canvas, view: &View, area: Rect) {
        let notes = &view.state.notes;
        let Some(todo) = notes.todos.iter().find(|todo| Some(todo.id) == self.chosen()) else { return };
        if self.frame.flat {
            let line = Rect::new(area.x + 10.0, area.y, area.w - 20.0, 24.0);
            canvas.text(&todo.text, line, parts::strong(), view.desk.ink);
            return self.paint_deeds(canvas, view);
        }
        let mut below = area.y + LINE + 6.0;
        if self.writing() == Some(Line::Todo) {
            self.paint_field(canvas, view, Line::Todo, write_words());
        } else {
            let high = self.task_height(canvas, view, &todo.text);
            let room = Rect::new(area.x + 2.0, area.y - 1.0, area.w - 4.0, high);
            let style = parts::plain(15.0, view.desk.theme.dark);
            if self.is_hovered(&Spot::Line(Line::Todo)) {
                canvas.round(Rect::new(area.x - 4.0, area.y - 3.0, area.w + 4.0, high + 6.0), 8.0, view.desk.fill);
            }
            canvas.clipped(room, |canvas| canvas.paragraph(&todo.text, room, style, view.desk.ink));
            // The press that begins writing already looks for its place in here.
            self.todo.area = Rect::new(area.x + 11.0, area.y, area.w - 22.0, LINE);
            self.todo.stops = canvas.stops_of(self.todo.text(), pen::body(view));
            below = area.y + high + 10.0;
        }
        let row =
            notes.todos.iter().filter(|other| other.done == todo.done).position(|other| other.id == todo.id).unwrap_or(0) + 1;
        let count = notes.todos.iter().filter(|other| other.done == todo.done).count();
        let state = if todo.done { either("끝냈어요", "Done") } else { either("남아 있어요", "Still to do") };
        let place =
            if crate::words::is_korean() { format!("{count}개 가운데 {row}번째") } else { format!("{row} of {count}") };
        let facts = [(either("상태", "State"), state.to_owned()), (either("차례", "Place"), place)];
        pen::facts(canvas, view, Rect::new(area.x + 2.0, below, area.w - 4.0, area.bottom() - 41.0 - below), &facts);
        self.paint_deeds(canvas, view);
    }
}
