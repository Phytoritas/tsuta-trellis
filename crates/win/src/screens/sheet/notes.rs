//! 메모. Tasks, completed tasks and short memos.

use super::Sheet;
use super::columns::{Branch, paint_line};
use super::layout::*;
use super::pen::{self, Button, Look};
use super::places::{Deed, Line, Section, Spot, Zone};
use crate::panel::{Cx, View};
use crate::parts;
use crate::state::Command;
use crate::words::{self, either};
use tsuta_index::Date;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::text_field::TextField;

pub(super) fn write_words() -> &'static str {
    either("할 일 적기", "Write a task")
}

/// The line in which the words of a task are changed.
const LINE: f32 = 34.0;

fn read_date(text: &str) -> Option<Date> {
    let mut parts = text.trim().split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Date::new(year, month, day)
}

fn read_minute(text: &str) -> Option<u16> {
    let (hour, minute) = text.trim().split_once(':')?;
    let (hour, minute) = (hour.parse::<u16>().ok()?, minute.parse::<u16>().ok()?);
    if hour >= 24 || minute >= 60 {
        return None;
    }
    Some(hour * 60 + minute)
}

fn date_text(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

fn due(todo: &crate::notes::Todo) -> String {
    let date = todo.date.map(words::day).unwrap_or_default();
    let time = todo.minute.map(words::clock).unwrap_or_default();
    format!("{date} {time}").trim().to_owned()
}

impl Sheet {
    pub(super) fn memos(&self) -> bool {
        self.section == Section::Notes && self.branch() == 2
    }

    pub(super) fn note_kinds(&self, view: &View) -> Vec<Branch> {
        let notes = &view.state.notes;
        let left = notes.left();
        vec![
            Branch::counted(Icon::Edit, either("할 일", "To do"), left),
            Branch::counted(Icon::Check, either("끝낸 일", "Done"), notes.todos.len() - left),
            Branch::counted(Icon::TextLines, either("짧은 메모", "Memos"), notes.memos.len()),
        ]
    }

    pub(super) fn todos_shown(&self, view: &View) -> Vec<u64> {
        if self.memos() {
            return view.state.notes.memos.iter().map(|memo| memo.id).collect();
        }
        let done = self.branch() == 1;
        view.state.notes.todos.iter().filter(|todo| todo.done == done).map(|todo| todo.id).collect()
    }

    pub(super) fn no_todos(&self) -> (&'static str, &'static str) {
        if self.memos() {
            (either("아직 메모가 없어요", "No memos yet"), either("위에서 새 메모를 써 보세요", "Write a new memo above"))
        } else if self.branch() == 1 {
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
        let ids = notes
            .todos
            .iter()
            .map(|todo| todo.id)
            .chain(notes.plans.iter().map(|plan| plan.id))
            .chain(notes.memos.iter().map(|memo| memo.id));
        let newest = ids.max().filter(|id| *id > before)?;
        self.wanted = None;
        Some(newest).filter(|id| self.entries.contains(id))
    }

    /// Remembers what is there, so that the next new entry is found.
    pub(super) fn want_new(&mut self, view: &View) {
        let notes = &view.state.notes;
        let ids = notes
            .todos
            .iter()
            .map(|todo| todo.id)
            .chain(notes.plans.iter().map(|plan| plan.id))
            .chain(notes.memos.iter().map(|memo| memo.id));
        self.wanted = Some(ids.max().unwrap_or(0));
    }

    /// Puts the words of the chosen task into their line, unless they are being changed.
    pub(super) fn load_lines(&mut self, view: &View) {
        if self.section != Section::Notes || self.memos() {
            return;
        }
        let Some(id) = self.chosen() else { return };
        if self.loaded != Some(id) {
            let Some(todo) = view.state.notes.todos.iter().find(|todo| todo.id == id) else { return };
            self.todo = TextField::new(&todo.text);
            self.date = TextField::new(&todo.date.map(date_text).unwrap_or_default());
            self.minute =
                TextField::new(&todo.minute.map(|minute| format!("{:02}:{:02}", minute / 60, minute % 60)).unwrap_or_default());
            self.loaded = Some(id);
        }
    }

    pub(super) fn add_todo(&mut self, cx: &mut Cx) {
        if !self.new_todo.text().trim().is_empty() {
            self.want_new(&cx.view);
            cx.send(Command::AddTask { text: self.new_todo.text().to_owned(), date: None, minute: None });
        }
        self.new_todo = TextField::default();
        self.repaint(Zone::List, cx);
    }

    fn task_time(&self) -> Result<(Option<Date>, Option<u16>), Line> {
        let date = (!self.date.text().trim().is_empty()).then(|| read_date(self.date.text()).ok_or(Line::Date)).transpose()?;
        let minute =
            (!self.minute.text().trim().is_empty()).then(|| read_minute(self.minute.text()).ok_or(Line::Minute)).transpose()?;
        Ok((date, minute))
    }

    /// Save the three parts of a task together. An incomplete date or time leaves the old task intact.
    pub(super) fn keep_todo(&mut self, cx: &mut Cx) {
        if !self.editing || self.section != Section::Notes || self.memos() {
            return;
        }
        let Ok((date, minute)) = self.task_time() else { return };
        self.change_task(cx, date, minute);
        self.drop_lines();
    }

    /// Before what is being written makes place for something else.
    pub(super) fn keep_note(&mut self, cx: &mut Cx) {
        if self.editing && self.section == Section::Notes && self.memos() {
            self.keep_memo(cx);
            self.drop_lines();
        }
        self.keep_todo(cx);
    }

    /// Returns false when nothing was written.
    fn keep_memo(&mut self, cx: &mut Cx) -> bool {
        let title = self.title.text().trim().to_owned();
        let text = self.memo.text().to_owned();
        if title.is_empty() && text.trim().is_empty() {
            return false;
        }
        if self.creating_memo {
            cx.send(Command::AddMemo { title, text });
        } else if let Some(id) = self.loaded
            && cx.view.state.notes.memos.iter().any(|memo| memo.id == id && (&memo.title, &memo.text) != (&title, &text))
        {
            cx.send(Command::ChangeMemo { id, title, text });
        }
        true
    }

    fn change_task(&self, cx: &mut Cx, date: Option<Date>, minute: Option<u16>) {
        let Some(id) = self.loaded else { return };
        let text = self.todo.text().trim();
        if let Some(todo) = cx.view.state.notes.todos.iter().find(|todo| todo.id == id)
            && !text.is_empty()
            && (todo.text.as_str(), todo.date, todo.minute) != (text, date, minute)
        {
            cx.send(Command::ChangeTask { id, text: text.into(), date, minute });
        }
    }

    pub(super) fn edit_memo(&mut self, id: Option<u64>, cx: &mut Cx) {
        let memo = cx.state.notes.memos.iter().find(|memo| Some(memo.id) == id);
        if id.is_some() && memo.is_none() {
            return;
        }
        self.title = TextField::new(memo.map_or("", |memo| &memo.title));
        self.memo = TextField::new(memo.map_or("", |memo| &memo.text));
        self.creating_memo = id.is_none();
        self.loaded = id;
        self.editing = true;
        self.misread = false;
        self.write_in(Line::Title, cx);
    }

    pub(super) fn save_note(&mut self, cx: &mut Cx) {
        if self.memos() {
            if self.creating_memo {
                self.want_new(&cx.view);
            }
            if !self.keep_memo(cx) {
                self.misread = true;
                return self.write_in(Line::Title, cx);
            }
        } else {
            let time = if self.todo.text().trim().is_empty() { Err(Line::Todo) } else { self.task_time() };
            match time {
                Ok((date, minute)) => self.change_task(cx, date, minute),
                Err(line) => {
                    self.misread = true;
                    return self.write_in(line, cx);
                }
            }
        }
        self.go_to_choice(cx);
    }

    pub(super) fn note_deeds(&self, view: &View) -> Vec<(Deed, Button)> {
        if self.editing {
            return vec![
                (Deed::Save, Button::main(either("저장", "Save"))),
                (Deed::Cancel, Button::new(either("그만두기", "Cancel"))),
            ];
        }
        let Some(id) = self.chosen() else { return Vec::new() };
        let mut deeds = vec![(Deed::Edit, Button::main(either("고치기", "Edit")))];
        if let Some(todo) = view.state.notes.todos.iter().find(|todo| todo.id == id) {
            let done = if todo.done { either("다시 하기", "Not done") } else { either("끝냄", "Done") };
            deeds.push((Deed::Done, Button::new(done)));
        }
        deeds.push((Deed::Remove, Button::new(either("삭제", "Remove"))));
        deeds
    }

    pub(super) fn paint_todo_row(&self, canvas: &mut Canvas, view: &View, id: u64, row: Rect, look: Look) {
        if self.memos() {
            let Some(memo) = view.state.notes.memos.iter().find(|memo| memo.id == id) else { return };
            pen::sign(canvas, Icon::TextLines, Point { x: row.x + 22.0, y: row.center().y }, 18.0, look.accent);
            let stamp = words::day(crate::when::moment(memo.changed).date);
            let (title, below) =
                if memo.title.is_empty() { (memo.text.as_str(), "") } else { (memo.title.as_str(), memo.text.as_str()) };
            return super::columns::two_lines(canvas, view, row, (title, below, &stamp), look);
        }
        let Some(todo) = view.state.notes.todos.iter().find(|todo| todo.id == id) else { return };
        pen::tick(canvas, view, Point { x: row.x + 17.0, y: row.center().y }, todo.done, look);
        let words = Rect::new(row.x + 38.0, row.y, row.w - 52.0, row.h);
        let date = due(todo);
        let wide = pen::ending(canvas, &date, words, pen::small(view), look.soft);
        let w = if wide > 0.0 { words.w - wide - 10.0 } else { words.w };
        pen::task(canvas, view, &todo.text, Rect { w, ..words }, todo.done, look);
    }

    pub(super) fn paint_new_todo(&mut self, canvas: &mut Canvas, view: &View) {
        if let Some(line) = self.area_of(&Spot::WriteMemo) {
            let (hover, held) = self.state_of(&Spot::WriteMemo);
            parts::touch(canvas, line, 8.0, hover, held, view);
            pen::sign(canvas, Icon::Plus, Point { x: line.x + 17.0, y: line.center().y }, 17.0, view.desk.accent);
            let words = Rect::new(line.x + 38.0, line.y, line.w - 52.0, line.h);
            canvas.text(either("새 메모 쓰기", "Write a new memo"), words, pen::body(view), view.desk.accent);
            return;
        }
        let spot = Spot::Line(Line::NewTodo);
        let Some(line) = self.area_of(&spot) else { return };
        let state = (self.focus.as_ref() == Some(&spot), self.is_hovered(&spot));
        let hint = either("새 할 일을 적고 Enter", "Write a new task and press Enter");
        paint_line(canvas, view, &mut self.new_todo, line, (hint, ""), state);
    }

    pub(super) fn fields(&self) -> &'static [Line] {
        if self.section == Section::Plans {
            &[Line::Title, Line::When, Line::Memo]
        } else if self.memos() {
            &[Line::Title, Line::Memo]
        } else {
            &[Line::Todo, Line::Date, Line::Minute]
        }
    }

    pub(super) fn lay_lines(&mut self, _: &mut Canvas, _: &View) {
        if !matches!(self.section, Section::Notes | Section::Plans) {
            return;
        }
        let details = self.frame.details;
        if !self.editing {
            if self.section == Section::Notes && !self.memos() && self.chosen().is_some() {
                self.put(Zone::Details, Spot::Line(Line::Todo), Rect { h: LINE, ..details });
            }
            return;
        }
        let fields = self.fields();
        for (index, line) in fields.iter().copied().enumerate() {
            let area = if self.frame.flat {
                let pitch = (details.w + 8.0) / fields.len() as f32;
                Rect::new(details.x + pitch * index as f32, details.y + 16.0, pitch - 8.0, LINE)
            } else {
                let top = match line {
                    Line::Date | Line::Minute | Line::When => 79.0,
                    Line::Memo if self.section == Section::Plans => 164.0,
                    Line::Memo => 79.0,
                    _ => 19.0,
                };
                let (x, w) = match line {
                    Line::Date => (details.x, details.w * 0.56 - 4.0),
                    Line::Minute => (details.x + details.w * 0.56 + 4.0, details.w * 0.44 - 4.0),
                    _ => (details.x, details.w),
                };
                Rect::new(x, details.y + top, w, LINE)
            };
            self.put(Zone::Details, Spot::Line(line), area);
        }
    }

    /// All editors share the same insets, hit testing and composition style.
    pub(super) fn paint_field(&mut self, canvas: &mut Canvas, view: &View, line: Line, label: &str, hint: &str) {
        let spot = Spot::Line(line);
        let Some(area) = self.area_of(&spot) else { return };
        let writes = self.focus.as_ref() == Some(&spot);
        let desk = view.desk;
        let color = if self.misread && writes { desk.warm } else { desk.ink_soft };
        canvas.text(label, Rect::new(area.x + 2.0, area.y - 20.0, area.w - 4.0, 18.0), pen::fact(view), color);
        canvas.round(area, 8.0, if writes { desk.fill_strong } else { desk.fill });
        let inside = area.inset(11.0, 0.0);
        let style = pen::body(view);
        let field = self.line(line);
        if writes {
            return parts::edit(canvas, field, inside, style, hint, view);
        }
        field.area = inside;
        field.stops = canvas.stops_of(field.text(), style);
        field.scroll = 0.0;
        if field.text().is_empty() {
            canvas.text(hint, inside, style, desk.ink_faint);
        } else {
            canvas.text(field.text(), inside, style, desk.ink);
        }
    }

    pub(super) fn paint_note(&mut self, canvas: &mut Canvas, view: &View, area: Rect) {
        let notes = &view.state.notes;
        let memo = notes.memos.iter().find(|memo| Some(memo.id) == self.chosen());
        let todo = notes.todos.iter().find(|todo| Some(todo.id) == self.chosen());
        let desk = view.desk;
        let mut facts = Vec::new();
        let mut below = area.y;
        if self.editing {
            if self.memos() {
                self.paint_field(canvas, view, Line::Title, either("제목", "Title"), either("제목을 적어 주세요", "Memo title"));
                self.paint_field(
                    canvas,
                    view,
                    Line::Memo,
                    either("내용", "Text"),
                    either("기억할 내용을 적어 주세요", "What to remember"),
                );
            } else {
                self.paint_field(canvas, view, Line::Todo, either("할 일", "Task"), write_words());
                self.paint_field(canvas, view, Line::Date, either("날짜", "Date"), "YYYY-MM-DD");
                self.paint_field(canvas, view, Line::Minute, either("시간", "Time"), "HH:MM");
            }
            below += 124.0;
            if self.misread && !self.frame.flat {
                let hint = match self.writing() {
                    Some(Line::Date) => either("2026-12-28처럼 날짜를 적어 주세요", "Use a date like 2026-12-28"),
                    Some(Line::Minute) => either("14:30처럼 시간을 적어 주세요", "Use a time like 14:30"),
                    _ => either("내용을 적어 주세요", "Write something first"),
                };
                canvas.text(hint, Rect::new(area.x + 2.0, below, area.w - 4.0, 22.0), pen::small(view), desk.warm);
                below += 28.0;
            }
        }
        if let Some(memo) = memo.filter(|_| !self.creating_memo) {
            facts.push((either("수정한 때", "Updated"), words::moment(crate::when::moment(memo.changed))));
            if !self.editing {
                let line = Rect::new(area.x + 2.0, area.y, area.w - 4.0, 24.0);
                if !memo.title.is_empty() {
                    canvas.text(&memo.title, line, pen::title(), desk.ink);
                    below += 29.0;
                }
                if !memo.text.is_empty() {
                    let h = if self.frame.flat { area.bottom() - below - 39.0 } else { area.bottom() - below - FACT - 54.0 };
                    below += pen::excerpt(canvas, &memo.text, Rect { y: below, h, ..line }, pen::body(view), desk.ink) + 8.0;
                }
            }
        } else if let Some(todo) = todo {
            let state = if todo.done { either("끝냈어요", "Done") } else { either("남아 있어요", "Still to do") };
            if !self.frame.flat {
                if !self.editing {
                    facts.push((either("할 때", "Due"), due(todo)));
                }
                facts.push((either("상태", "State"), state.to_owned()));
            }
            if let Some(created) = todo.created {
                facts.push((either("적은 때", "Created"), words::moment(crate::when::moment(created))));
            }
            if !self.editing {
                let h = if self.frame.flat { 24.0 } else { area.h - FACT * 3.0 - 52.0 };
                let room = Rect::new(area.x + 2.0, area.y, area.w - 4.0, h);
                if self.is_hovered(&Spot::Line(Line::Todo)) {
                    canvas.round(Rect { h: LINE, ..area }, 8.0, desk.fill);
                }
                below += pen::excerpt(canvas, &todo.text, room, parts::plain(15.0, desk.theme.dark), desk.ink);
                below += if self.frame.flat { 4.0 } else { 8.0 };
            }
        }
        let room = Rect::new(area.x + 2.0, below, area.w - 4.0, area.bottom() - 39.0 - below);
        pen::facts(canvas, view, room, &facts);
        self.paint_deeds(canvas, view);
    }
}
