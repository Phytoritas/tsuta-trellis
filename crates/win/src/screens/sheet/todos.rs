//! 메모. Things to do, with a line at the end to write the next one.

use super::Sheet;
use super::layout::*;
use super::places::{Section, Spot};
use crate::panel::View;
use crate::parts;
use crate::words::{self, either};
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::Rect;
use tsuta_ui::icons::Icon;

const REMOVE: f32 = TASK_LINE + 3.0;

/// Breaks a text into lines, between words where that is possible.
fn wrapped(canvas: &mut Canvas, words: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0.0;
    for word in words.split_inclusive(' ') {
        let wide = canvas.rough_width(word.trim_end(), TASK);
        if used > 0.0 && used + wide > width {
            lines.push(std::mem::take(&mut line));
            used = 0.0;
        }
        for letter in word.chars() {
            let advance = canvas.advance(letter, TASK);
            if used + advance > width && !letter.is_whitespace() && used > 0.0 {
                lines.push(std::mem::take(&mut line));
                used = 0.0;
            }
            line.push(letter);
            used += advance;
        }
    }
    lines.push(line);
    lines.iter_mut().for_each(|line| line.truncate(line.trim_end().len()));
    lines
}

impl Sheet {
    pub(super) fn lay_todos(&mut self, canvas: &mut Canvas, view: &View, column: Rect) {
        let width = column.w - TASK_LEFT;
        let todos = &view.state.notes.todos;
        self.lines = todos.iter().map(|todo| wrapped(canvas, &todo.text, width)).collect();
        let whole: f32 = self.lines.iter().map(|lines| height(lines)).sum();
        let top = column.y + BODY;
        let high = whole.min(column.h - BODY - FIELD - 4.0).max(0.0);
        let room = Rect::new(column.x - LINE_OUT, top, column.w + LINE_OUT * 2.0, high);
        self.todos.fit(room, whole);
        let mut y = top - self.todos.at;
        for (index, todo) in todos.iter().enumerate() {
            let row = Rect::new(room.x, y, room.w, height(&self.lines[index]));
            let button = remove_of(row);
            self.put_in(Spot::RemoveTodo(todo.id), button, room);
            self.put_in(Spot::Todo(todo.id), Rect { w: row.w - REMOVE, ..row }, room);
            y += row.h;
        }
        self.put(Spot::NewTodo, Rect::new(column.x - LINE_OUT, top + high + 2.0, column.w + LINE_OUT * 2.0, FIELD));
    }

    pub(super) fn paint_todos(&mut self, canvas: &mut Canvas, view: &View, column: Rect, area: Rect) {
        self.paint_heading(canvas, view, column, Section::Notes, words::notes());
        let desk = view.desk;
        let notes = &view.state.notes;
        if !notes.todos.is_empty() {
            let left = notes.left();
            let words = if left == 0 { either("다 했어요", "All done").to_owned() } else { words::left(left) };
            self.paint_aside(canvas, view, column, &words);
        }
        let list = self.todos;
        if !list.room.overlap(area).is_empty() {
            canvas.soft_ends(list.room, list.at, list.most - list.at, |canvas| {
                let mut y = list.room.y - list.at;
                for (todo, lines) in notes.todos.iter().zip(&self.lines) {
                    let row = Rect::new(list.room.x, y, list.room.w, height(lines));
                    y += row.h;
                    if row.overlap(list.room).overlap(area).is_empty() {
                        continue;
                    }
                    let spot = Spot::Todo(todo.id);
                    let here = self.is_in_row(&spot);
                    parts::touch(canvas, row.inset(0.0, 1.0), RADIUS, here, self.is_held(&spot), view);
                    let tick = Rect::new(column.x, row.y + TASK_PAD + (TASK_LINE - TICK) / 2.0 + 0.5, TICK, TICK);
                    if todo.done {
                        canvas.round(tick, TICK * 0.3, desk.chosen);
                        canvas.icon(Icon::Check, tick.centered(TICK * 0.725, TICK * 0.725), 1.05, desk.chosen_ink);
                    } else {
                        canvas.outline(tick, TICK * 0.3, 1.7, if here { desk.accent } else { desk.ink_faint });
                    }
                    let faint = desk.ink_faint.mix(desk.ink_soft, if desk.theme.dark { 0.55 } else { 0.0 });
                    for (index, line) in lines.iter().enumerate() {
                        let first = index == 0 && here;
                        let place = Rect::new(
                            column.x + TASK_LEFT,
                            row.y + TASK_PAD + TASK_LINE * index as f32,
                            column.w - TASK_LEFT + 6.0 - if first { REMOVE } else { 0.0 },
                            TASK_LINE,
                        );
                        let ink = if todo.done { faint } else { desk.ink };
                        canvas.text(line, place, TASK, ink);
                        if todo.done {
                            let width = canvas.width(line, TASK).min(place.w);
                            canvas.fill(Rect::new(place.x, place.center().y + 0.6, width, 1.0), faint);
                        }
                    }
                    if here {
                        let spot = Spot::RemoveTodo(todo.id);
                        let button = remove_of(row);
                        parts::touch(canvas, button, SMALL_RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
                        parts::sign(canvas, Icon::Close, button.centered(14.0, 14.0), desk.ink_soft);
                    }
                }
            });
        }
        if let Some(line) = self.place_of(&Spot::NewTodo).map(|place| place.area) {
            let hint = either("할 일 적기", "Write a task");
            let writes = self.writes(&Spot::NewTodo);
            let hovered = self.is_hovered(&Spot::NewTodo);
            super::paint_field(canvas, view, &mut self.todo, line, hint, (writes, hovered));
        }
    }
}

/// The button that removes a task, in its first line.
fn remove_of(row: Rect) -> Rect {
    Rect::new(row.right() - REMOVE, row.y + TASK_PAD - 1.0, REMOVE, TASK_LINE + 2.0)
}

fn height(lines: &[String]) -> f32 {
    TASK_PAD * 2.0 + TASK_LINE * lines.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_ui::graphics::Device;

    #[test]
    fn long_tasks_go_on_in_the_next_line() {
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        canvas.begin(1.0);
        assert_eq!(wrapped(&mut canvas, "종이 두께 묻기", 190.0), ["종이 두께 묻기"]);
        let long = wrapped(&mut canvas, "인쇄소에 종이 두께를 묻고 표지에 쓸 사진을 다시 고르기", 190.0);
        assert!(long.len() > 1 && long.iter().all(|line| canvas.width(line, TASK) < 194.0), "{long:?}");
        let joined = wrapped(&mut canvas, &"가".repeat(60), 190.0);
        assert!(joined.len() > 3 && joined.concat() == "가".repeat(60));
        assert_eq!(wrapped(&mut canvas, "", 190.0), [""]);
    }
}
