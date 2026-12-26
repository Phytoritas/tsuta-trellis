//! 지금 한눈에. Three columns without boxes, each with two parts. A heading leads to its part.

use super::layout::*;
use super::pen::{self, Look};
use super::places::{Section, Spot, Zone};
use super::{Sheet, plans};
use crate::panel::View;
use crate::parts;
use crate::words::{self, either};
use tsuta_ui::canvas::{Canvas, Style};
use tsuta_ui::desk::{ROW_HEIGHT, TALL_ROW_HEIGHT};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::PCWSTR;

/// Clips and tasks that are shown.
const CLIPS: usize = 4;
const TODOS: usize = 5;
/// From the headings of the first line to their rows, and to the days.
const CLIPS_TOP: f32 = 37.0;
const DAYS_TOP: f32 = 38.0;
/// A small button at the end of a row.
const SMALL: f32 = 26.0;
/// The time in front of an appointment.
const WHEN: f32 = 72.0;

/// Free and whole bytes of the drive with Windows.
pub struct Drive(pub Option<(u64, u64)>);

/// Asks the disk, so it belongs on a worker.
pub fn drive() -> Drive {
    let root = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned()) + "\\";
    let name: Vec<u16> = root.encode_utf16().chain([0]).collect();
    let (mut free, mut whole) = (0, 0);
    let known = unsafe { GetDiskFreeSpaceExW(PCWSTR(name.as_ptr()), Some(&mut free), Some(&mut whole), None) };
    Drive(known.ok().filter(|()| whole > 0).map(|()| (free, whole)))
}

/// 412 GB 남음, or 1.8 TB 남음.
fn free_words(free: u64) -> String {
    let gigas = free as f64 / f64::from(1 << 30);
    let size = if gigas < 1000.0 { format!("{gigas:.0} GB") } else { format!("{:.1} TB", gigas / 1024.0) };
    if words::is_korean() { format!("{size} 남음") } else { format!("{size} free") }
}

impl Sheet {
    fn head(&self, column: usize, below: bool) -> Rect {
        let area = self.frame.glance[column];
        Rect::new(area.x, if below { self.frame.second() } else { area.y + FIRST }, area.w, HEAD)
    }

    pub(super) fn month_days(&self) -> Rect {
        let column = self.frame.glance[2];
        Rect::new(column.x, column.y + DAYS_TOP, column.w, 0.0)
    }

    pub(super) fn lay_glance(&mut self, canvas: &mut Canvas, view: &View) {
        self.lay_player(canvas, view);
        let state = view.state;
        for (section, column, below, zone) in [
            (Section::Clips, 1, false, Zone::Clips),
            (Section::Notes, 1, true, Zone::Notes),
            (Section::Plans, 2, true, Zone::Plans),
        ] {
            let wide = canvas.width(section.name(), parts::strong());
            let head = self.head(column, below);
            self.put(zone, Spot::Head(section), Rect::new(head.x - 7.0, head.y + 1.0, wide + 32.0, HEAD - 3.0));
        }

        let column = self.frame.glance[1];
        let row = |y: f32, high: f32| Rect::new(column.x - 8.0, y, column.w + 16.0, high);
        for (index, clip) in state.clips.iter().take(CLIPS).enumerate() {
            let row = row(column.y + CLIPS_TOP + TALL_ROW_HEIGHT * index as f32, TALL_ROW_HEIGHT);
            self.put(Zone::Clips, Spot::RemoveClip(clip.id), small_button(row, 0));
            self.put(Zone::Clips, Spot::PinClip(clip.id), small_button(row, 1));
            self.put(Zone::Clips, Spot::Clip(clip.id), Rect { w: row.w - SMALL * 2.0 - 6.0, ..row });
        }
        let top = self.frame.second() + UNDER;
        let rows = self.frame.rows_below(ROW_HEIGHT).min(TODOS);
        let todos: Vec<u64> = state.notes.todos.iter().filter(|todo| !todo.done).map(|todo| todo.id).take(rows).collect();
        for (index, id) in todos.iter().enumerate() {
            let row = row(top + ROW_HEIGHT * index as f32, ROW_HEIGHT);
            self.put(Zone::Notes, Spot::RemoveTodo(*id), small_button(row, 0));
            self.put(Zone::Notes, Spot::Todo(*id), Rect { w: row.w - SMALL - 6.0, ..row });
        }
        if todos.len() < rows {
            self.put(Zone::Notes, Spot::WriteTodo, row(top + ROW_HEIGHT * todos.len() as f32, ROW_HEIGHT));
        }

        self.lay_month(canvas, view, Zone::Month, self.head(2, false), self.month_days(), WEEK);
        let column = self.frame.glance[2];
        for (index, plan) in plans::coming(state, self.frame.rows_below(ROW_HEIGHT).min(5)).into_iter().enumerate() {
            let row = Rect::new(column.x - BAND, top + ROW_HEIGHT * index as f32, column.w + BAND * 2.0, ROW_HEIGHT);
            self.put(Zone::Plans, Spot::Plan(plan.id), row);
        }
    }

    pub(super) fn paint_glance(&self, zone: Zone, canvas: &mut Canvas, view: &View, area: Rect) {
        match zone {
            Zone::Song => self.paint_player(canvas, view, area),
            Zone::Voices => self.paint_voices(canvas, view, area),
            Zone::Clips => self.paint_clips(canvas, view, area),
            Zone::Notes => self.paint_todos(canvas, view, area),
            Zone::Month => self.paint_month(canvas, view, self.head(2, false), self.month_days(), WEEK, self.is_hot(Zone::Month)),
            Zone::Plans => self.paint_agenda(canvas, view, area),
            _ => self.paint_last_line(canvas, view),
        }
    }

    /// A heading that leads somewhere shows an arrow while it is used.
    fn paint_head(&self, canvas: &mut Canvas, view: &View, section: Section, area: Rect, note: &str) {
        pen::heading(canvas, view, area, section.name(), note);
        if self.is_hovered(&Spot::Head(section)) {
            let x = area.x + canvas.width(section.name(), parts::strong()) + 12.0;
            pen::sign(canvas, Icon::Right, Point { x, y: area.center().y }, 12.0, view.desk.ink_soft);
        }
    }

    fn paint_small_button(&self, canvas: &mut Canvas, view: &View, spot: Spot, icon: Icon, marked: bool) {
        let Some(area) = self.area_of(&spot) else { return };
        let desk = view.desk;
        let (hovered, held) = self.state_of(&spot);
        parts::touch(canvas, area.inset(1.0, 1.0), 7.0, hovered, held, view);
        let color = if marked { desk.accent } else { desk.ink_soft };
        pen::sign(canvas, icon, area.center(), 15.0, color);
    }

    fn paint_clips(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let clips = &view.state.clips;
        self.paint_head(canvas, view, Section::Clips, self.head(1, false), "");
        let column = self.frame.glance[1];
        if clips.is_empty() {
            let (words, hint) = self.no_clips();
            let room = Rect::new(column.x - 10.0, column.y + CLIPS_TOP + 4.0, column.w + 20.0, 80.0);
            return pen::nothing(canvas, view, room, words, hint);
        }
        for (index, clip) in clips.iter().take(CLIPS).enumerate() {
            let row = Rect::new(column.x, column.y + CLIPS_TOP + TALL_ROW_HEIGHT * index as f32, column.w, TALL_ROW_HEIGHT);
            if row.overlap(area).is_empty() {
                continue;
            }
            let (middle, look) = (row.center().y, Look::usual(view.desk));
            let here = self.is_in_row(&Spot::Clip(clip.id));
            let copied = self.copied.is_some_and(|(id, _)| id == clip.id);
            self.paint_clip_sign(canvas, view, clip, Point { x: row.x + 15.0, y: middle }, look);
            let taken = match (here, clip.pinned || copied) {
                (true, _) => SMALL * 2.0,
                (false, true) => 24.0,
                _ => 0.0,
            };
            let words = Rect::new(row.x + 41.0, middle - 18.0, row.w - 41.0 - taken, 19.0);
            pen::label(canvas, &clip.title, words, pen::body(view), look.ink);
            pen::label(canvas, super::clips::from(clip), words.moved(0.0, 17.0), pen::small(view), look.soft);
            if here {
                self.paint_small_button(canvas, view, Spot::RemoveClip(clip.id), Icon::Close, false);
                self.paint_small_button(
                    canvas,
                    view,
                    Spot::PinClip(clip.id),
                    if copied { Icon::Check } else { Icon::Pin },
                    clip.pinned || copied,
                );
            } else if taken > 0.0 {
                let icon = if copied { Icon::Check } else { Icon::Pin };
                pen::sign(canvas, icon, Point { x: row.right() - 8.0, y: middle }, 15.0, view.desk.accent);
            }
        }
    }

    fn paint_todos(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let notes = &view.state.notes;
        let left = notes.left();
        let note = match (left, notes.todos.is_empty()) {
            (_, true) => String::new(),
            (0, _) => either("다 했어요", "All done").to_owned(),
            (left, _) => words::left(left),
        };
        self.paint_head(canvas, view, Section::Notes, self.head(1, true), &note);
        let look = Look::usual(view.desk);
        for todo in notes.todos.iter().filter(|todo| !todo.done) {
            let Some(place) = self.area_of(&Spot::Todo(todo.id)) else { continue };
            let row = self.whole_row(place).inset(8.0, 0.0);
            if row.overlap(area).is_empty() {
                continue;
            }
            let here = self.is_in_row(&Spot::Todo(todo.id));
            pen::tick(canvas, view, Point { x: row.x + 8.5, y: row.center().y }, false, look);
            let words = Rect::new(row.x + 28.0, row.y, row.w - 28.0 - if here { SMALL } else { 0.0 }, row.h);
            pen::label(canvas, &todo.text, words, pen::body(view), look.ink);
            if here {
                self.paint_small_button(canvas, view, Spot::RemoveTodo(todo.id), Icon::Close, false);
            }
        }
        if let Some(place) = self.area_of(&Spot::WriteTodo) {
            let row = place.inset(8.0, 0.0);
            pen::sign(canvas, Icon::Plus, Point { x: row.x + 8.5, y: row.center().y }, 16.0, look.soft);
            let words = Rect::new(row.x + 28.0, row.y, row.w - 28.0, row.h);
            canvas.text(super::notes::write_words(), words, pen::body(view), look.soft);
        }
    }

    fn paint_agenda(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let desk = view.desk;
        let now = view.state.now;
        self.paint_head(canvas, view, Section::Plans, self.head(2, true), "");
        let shown = plans::coming(view.state, self.frame.rows_below(ROW_HEIGHT).min(5));
        let next = shown.iter().position(|plan| !plans::started(plan, now));
        if shown.is_empty() {
            let column = self.frame.glance[2];
            let room = Rect::new(column.x, self.frame.second() + UNDER, column.w, ROW_HEIGHT);
            canvas.text(self.no_plans().0, room, pen::body(view), desk.ink_soft);
        }
        for (index, plan) in shown.iter().enumerate() {
            let Some(place) = self.area_of(&Spot::Plan(plan.id)).filter(|place| !place.overlap(area).is_empty()) else {
                continue;
            };
            let row = place.inset(BAND, 0.0);
            let (is_next, over) = (next == Some(index), plans::is_over(plan, view.state));
            if is_next {
                canvas.round(place.inset(0.0, INSET), 8.0, desk.theme.open);
            } else if index > 0 && next != Some(index - 1) {
                pen::hairline(canvas, view, row.x, row.y, row.w);
            }
            let (ink, soft) = if over { (desk.ink_faint, desk.ink_faint) } else { (desk.ink, desk.ink_soft) };
            pen::digits(canvas, &plans::when(plan, now.date), Rect { w: WHEN - 4.0, ..row }, pen::fact(view), soft);
            let style = if is_next { parts::strong() } else { Style { size: 13.0, ..pen::body(view) } };
            let mut title = Rect::new(row.x + WHEN, row.y, row.w - WHEN, row.h);
            if view.state.calendars.connected() {
                canvas.circle(Point { x: title.x + 3., y: title.center().y }, 3., view.state.calendars.mark(plan.id, desk));
                title.x += 12.;
                title.w -= 12.;
            }
            pen::label(canvas, &plan.title, title, style, ink);
        }
    }

    fn paint_last_line(&self, canvas: &mut Canvas, view: &View) {
        let desk = view.desk;
        let line = Rect { w: self.frame.glance[2].right() - self.frame.foot.x, ..self.frame.foot };
        canvas.text(&plans::until_next(view.state), line, pen::fact(view), desk.ink_soft);
        let Some((free, whole)) = self.drive else { return };
        let wide = pen::ending(canvas, &free_words(free), line, pen::fact(view), desk.ink_soft);
        let track = Rect::new(line.right() - wide - 10.0 - 56.0, line.center().y - 1.5, 56.0, 3.0);
        canvas.round(track, 1.5, desk.theme.ink.alpha(0.13));
        let used = 1.0 - free as f32 / whole as f32;
        let color = if used > 0.95 { desk.warm } else { desk.theme.accent.fade(0.8) };
        canvas.round(Rect { w: track.w * used, ..track }, 1.5, color);
    }
}

/// Counted from the right end of a row.
fn small_button(row: Rect, place: usize) -> Rect {
    Rect::new(row.right() - 3.0 - SMALL * (place + 1) as f32, row.center().y - SMALL / 2.0, SMALL, SMALL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use trellis_words::Language;

    #[test]
    fn free_space_reads_like_in_the_picture() {
        let _turn = crate::words::speak(Language::Korean);
        assert_eq!((free_words(412 << 30), free_words(1_843 << 30)), ("412 GB 남음".into(), "1.8 TB 남음".into()));
        let Drive(known) = drive();
        assert!(known.is_none_or(|(free, whole)| free <= whole));
    }
}
