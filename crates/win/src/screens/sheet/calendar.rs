//! 달력. The days of a month and the appointments of one of them.

use super::Sheet;
use super::layout::*;
use super::places::{Section, Spot};
use crate::notes::Plan;
use crate::panel::View;
use crate::parts::{self, text};
use crate::state::State;
use crate::words::{self, either};
use tsuta_index::{Commands, Date, Moment, Reader, Reading, What as Meaning};
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;

/// An appointment without a length takes an hour.
const USUAL: u16 = 60;

/// Days off that are the same in every year.
const OFF: [(u8, u8); 8] = [(1, 1), (3, 1), (5, 5), (6, 6), (8, 15), (10, 3), (10, 9), (12, 25)];

fn is_red(date: Date) -> bool {
    date.weekday() == 6 || OFF.contains(&(date.month, date.day))
}

/// What was written, as an appointment.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Written {
    pub date: Date,
    pub begin: Option<u16>,
    pub length: u16,
    pub title: String,
}

/// Reads "내일 3시 회의". A line that names no day belongs to the day that is shown.
pub(super) fn read(words: &str, now: Moment, shown: Date) -> Option<Written> {
    let words = words.trim();
    if words.is_empty() {
        return None;
    }
    let commands = Commands::default();
    let read = |now| {
        let line = Reader { now, folder: &|_| None, commands: &commands }.read(words);
        let also = line.also.into_iter().map(|line| (line.reading, line.parts));
        let mut all = std::iter::once((line.reading, line.parts)).chain(also);
        all.find_map(|(reading, parts)| match reading {
            Reading::When(plan) => Some((plan, parts)),
            _ => None,
        })
    };
    let of = |plan: tsuta_index::Appointment, date| {
        let title = if plan.title.is_empty() { either("일정", "Appointment").to_owned() } else { plan.title };
        let length = if plan.begin.is_some() { plan.length } else { USUAL };
        Written { date, begin: plan.begin, length, title }
    };
    if let Some((plan, parts)) = read(now)
        && parts.iter().any(|part| matches!(part.what, Meaning::Time(..) | Meaning::Day(_)))
    {
        let date = plan.date;
        return Some(of(plan, date));
    }
    let midnight = Moment { date: shown, minute: 0 };
    let read = read(midnight).map(|(plan, _)| of(plan, shown));
    Some(read.unwrap_or_else(|| Written { date: shown, begin: None, length: USUAL, title: words.to_owned() }))
}

impl Sheet {
    pub(super) fn lay_calendar(&mut self, canvas: &mut Canvas, view: &View, column: Rect) {
        let month = self.month(view);
        let title = canvas.width(&words::month(month.month), TITLE);
        self.put(Spot::Today, Rect::new(column.x - 7.0, column.y, title + 14.0, HEAD));
        let year = canvas.width(&month.year.to_string(), ASIDE);
        for (step, place) in [(1, 1.0), (-1, 2.0)] {
            let area = Rect::new(column.right() - year - 6.0 - 26.0 * place, column.y + 2.0, 26.0, 26.0);
            self.put(Spot::Month(step), area);
        }
        for (date, cell) in days(month, column) {
            self.put(Spot::Day(date), cell);
        }
        let whole: f32 = self.plan_rows(canvas, view, column).iter().map(|row| row.h).sum();
        let top = column.y + PLANS + HEAD;
        let high = whole.max(PLAN_ROW).min((column.bottom() - top - FIELD).max(PLAN_ROW));
        let room = Rect::new(column.x - OUT, top, column.w + OUT * 2.0, high);
        self.plans.fit(room, whole);
        let rows = self.plan_rows(canvas, view, column);
        for (plan, row) in view.state.notes.plans_of(self.day(view)).zip(rows) {
            let button = remove_of(row);
            self.put_in(Spot::RemovePlan(plan.id), button, room);
            self.put_in(Spot::Plan(plan.id), Rect { w: row.w - PLAN_BUTTON - 4.0, ..row }, room);
        }
        self.put(Spot::NewPlan, Rect::new(column.x - LINE_OUT, top + high, column.w + LINE_OUT * 2.0, FIELD));
    }

    /// The rows of the appointments, where they are scrolled to.
    fn plan_rows(&self, canvas: &mut Canvas, view: &View, column: Rect) -> Vec<Rect> {
        let mut y = column.y + PLANS + HEAD - self.plans.at;
        let rows = view.state.notes.plans_of(self.day(view)).map(|plan| {
            let high = if self.unfolded == Some(plan.id) {
                let words = canvas.paragraph_height(&plan.title, title_width(column) - PLAN_BUTTON, STRONG);
                (words + PLAN_ROW - 2.0).max(PLAN_ROW + 18.0)
            } else {
                PLAN_ROW
            };
            let row = Rect::new(column.x - OUT, y, column.w + OUT * 2.0, high);
            y += high;
            row
        });
        rows.collect()
    }

    pub(super) fn paint_calendar(&mut self, canvas: &mut Canvas, view: &View, column: Rect, area: Rect) {
        let desk = view.desk;
        let (today, month, shown) = (view.state.now.date, self.month(view), self.day(view));
        let hot = self.is_hot(Section::Calendar);
        if let Some(place) = self.place_of(&Spot::Today) {
            let (hovered, held) = (self.is_hovered(&Spot::Today), self.is_held(&Spot::Today));
            parts::touch(canvas, place.area, SMALL_RADIUS, hovered, held, view);
        }
        self.paint_heading(canvas, view, column, Section::Calendar, &words::month(month.month));
        self.paint_aside(canvas, view, column, &month.year.to_string());
        for (step, icon) in [(-1, Icon::Left), (1, Icon::Right)] {
            let spot = Spot::Month(step);
            if hot && let Some(place) = self.place_of(&spot) {
                parts::touch(canvas, place.area, SMALL_RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
                parts::sign(canvas, icon, place.area.centered(15.0, 15.0), desk.ink_soft);
            }
        }
        if area.y < column.y + PLANS {
            self.paint_month(canvas, view, column, area);
        }
        if area.bottom() <= column.y + PLANS {
            return;
        }
        let label = Rect::new(column.x, column.y + PLANS + 0.5, column.w, HEAD);
        let words = if shown == today { either("오늘 일정", "Today").to_owned() } else { words::day_long(shown) };
        canvas.text(&words, label, LABEL, desk.ink_soft);
        if let Some(written) = read(self.plan.text(), view.state.now, shown).filter(|_| self.writes(&Spot::NewPlan)) {
            // What the line will become, while it is being written.
            let time = written.begin.map_or(words::all_day().to_owned(), words::clock);
            let day = if written.date == shown { String::new() } else { format!("{} ", words::day_short(written.date)) };
            canvas.text(&format!("{day}{time}"), label, text(13.5).aligned(Align::Right), desk.accent);
        } else if self.plans.most > 0.0 {
            let count = view.state.notes.plans_of(shown).count();
            let words = if words::is_korean() { format!("모두 {count}개") } else { format!("{count} in all") };
            canvas.text(&words, label, text(13.5).aligned(Align::Right), desk.ink_soft);
        }
        let list = self.plans;
        let rows = self.plan_rows(canvas, view, column);
        if rows.is_empty() {
            let none = Rect::new(column.x, column.y + PLANS + HEAD, column.w, PLAN_ROW);
            canvas.text(either("잡힌 일정이 없어요", "Nothing planned"), none, text(15.0), desk.ink_faint);
        }
        let now = view.state.now.minute;
        let is_over = |plan: &Plan| shown == today && plan.begin.is_some_and(|begin| begin <= now);
        let next = next_plan(view.state, shown);
        canvas.soft_ends(list.room, list.at, list.most - list.at, |canvas| {
            for (plan, row) in view.state.notes.plans_of(shown).zip(rows) {
                if !row.overlap(list.room).overlap(area).is_empty() {
                    self.paint_plan(canvas, view, column, plan, row, (is_over(plan), next == Some(plan.id)));
                }
            }
        });
        if (hot || self.writes(&Spot::NewPlan))
            && let Some(line) = self.place_of(&Spot::NewPlan).map(|place| place.area)
        {
            let hint = either("3시 회의처럼 적기", "Write, like 3 PM meeting");
            let (writes, hovered) = (self.writes(&Spot::NewPlan), self.is_hovered(&Spot::NewPlan));
            super::paint_field(canvas, view, &mut self.plan, line, hint, (writes, hovered));
        }
    }

    fn paint_month(&self, canvas: &mut Canvas, view: &View, column: Rect, area: Rect) {
        let desk = view.desk;
        let (today, month, shown) = (view.state.now.date, self.month(view), self.day(view));
        let hot = self.is_hot(Section::Calendar);
        let sunday = month.plus(-lead(month));
        for index in 0..7 {
            let ink = if index == 0 { desk.warm } else { desk.ink_soft };
            let cell = across(column, index as usize, column.y + BODY - 0.5, WEEK);
            canvas.text(words::weekday(sunday.plus(index)), cell, SMALL.aligned(Align::Center), ink);
        }
        for (date, cell) in days(month, column) {
            if cell.overlap(area).is_empty() {
                continue;
            }
            let spot = Spot::Day(date);
            let (now, on) = (date == today, date == shown);
            let button = cell.centered(DAY, cell.h);
            if now {
                canvas.round(button, RADIUS, desk.chosen);
            } else if on {
                canvas.round(button, RADIUS, desk.band);
            } else {
                parts::touch(canvas, button, RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
            }
            let ink = match now {
                true => desk.chosen_ink,
                false if is_red(date) => desk.warm,
                false => desk.ink,
            };
            let weight = if now || on { Weight::Bold } else { Weight::Regular };
            canvas.text(&date.day.to_string(), cell.moved(0.0, 0.5), Style { weight, ..WORDS.aligned(Align::Center) }, ink);
            if hot && view.state.notes.plans_of(date).next().is_some() {
                let dot = Point { x: cell.center().x, y: cell.bottom() - 2.6 };
                canvas.circle(dot, 1.5, if now { desk.chosen_ink } else { desk.accent });
            }
        }
    }

    fn paint_plan(&self, canvas: &mut Canvas, view: &View, column: Rect, plan: &Plan, row: Rect, (over, next): (bool, bool)) {
        let desk = view.desk;
        let spot = Spot::Plan(plan.id);
        let here = self.is_in_row(&spot);
        if next {
            canvas.round(row, RADIUS, desk.band.fade(MARKED));
        }
        parts::touch(canvas, row, RADIUS, here, self.is_held(&spot), view);
        let first = Rect::new(column.x, row.y, PLAN_TIME, PLAN_ROW);
        let (time_ink, ink) = if over { (desk.ink_faint, desk.ink_faint) } else { (desk.ink_soft, desk.ink) };
        let time = plan.begin.map_or(words::all_day().to_owned(), words::clock);
        super::paint_digits(canvas, &time, first.moved(0.0, 0.5), WORDS, time_ink);
        let style = Style { weight: if over { Weight::Medium } else { Weight::Semibold }, ..text(15.0) };
        let left = column.x + PLAN_TIME + PLAN_LEFT;
        let title = Rect::new(left, row.y - 1.5, title_width(column) - if here { PLAN_BUTTON - 6.0 } else { 0.0 }, PLAN_ROW);
        if self.unfolded == Some(plan.id) {
            let line = Rect::new(left, row.y + (PLAN_ROW - 25.0) / 2.0, title_width(column) - PLAN_BUTTON, row.h);
            let high = canvas.paragraph(&plan.title, line, STRONG, ink);
            let words = match plan.begin {
                Some(begin) => {
                    let end = words::clock((begin + plan.length) % 1440);
                    if words::is_korean() { format!("{end}까지") } else { format!("until {end}") }
                }
                None => words::day_long(plan.date),
            };
            canvas.text(&words, Rect::new(left, line.y + high, line.w, 20.0), SMALL, desk.ink_soft);
        } else {
            canvas.text(&plan.title, title, style, ink);
        }
        if here {
            let spot = Spot::RemovePlan(plan.id);
            let button = remove_of(row);
            parts::touch(canvas, button, SMALL_RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
            parts::sign(canvas, Icon::Close, button.centered(15.0, 15.0), desk.ink_soft);
        }
    }
}

/// The appointment that comes next, when the day is today.
pub(super) fn next_plan(state: &State, shown: Date) -> Option<u64> {
    let mut plans = state.notes.plans_of(shown).filter(|_| shown == state.now.date);
    plans.find(|plan| plan.begin > Some(state.now.minute)).map(|plan| plan.id)
}

fn remove_of(row: Rect) -> Rect {
    Rect::new(row.right() - PLAN_BUTTON - 4.0, row.y + (PLAN_ROW - PLAN_BUTTON) / 2.0, PLAN_BUTTON, PLAN_BUTTON)
}

fn title_width(column: Rect) -> f32 {
    column.w - PLAN_TIME - PLAN_LEFT
}

/// Days of the week before the first of the month. Weeks begin with Sunday here.
fn lead(month: Date) -> i64 {
    (i64::from(month.weekday()) + 1) % 7
}

fn across(column: Rect, index: usize, y: f32, height: f32) -> Rect {
    let wide = (column.w + 16.0) / 7.0;
    Rect::new(column.x - 8.0 + wide * index as f32, y, wide, height)
}

fn days(month: Date, column: Rect) -> impl Iterator<Item = (Date, Rect)> {
    let lead = lead(month);
    let count = i64::from(month.last_of_month().day);
    let weeks = (lead + count + 6) / 7;
    let height = (WEEKS / weeks as f32).min(WEEK);
    (0..count).map(move |day| {
        let place = (lead + day) as usize;
        let y = column.y + BODY + WEEK + (place / 7) as f32 * height;
        (month.plus(day), across(column, place % 7, y, height))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use trellis_words::Language;

    const NOW: Moment = Moment { date: Date { year: 2026, month: 12, day: 24 }, minute: 864 };

    #[test]
    fn appointments_are_read_from_one_line() {
        let _turn = crate::words::speak(Language::Korean);
        let shown = NOW.date.plus(4);
        let read = |words: &str| read(words, NOW, shown).unwrap();
        let meeting = read("오후 3시 온실 회의");
        assert_eq!((meeting.date, meeting.begin, &*meeting.title), (shown, Some(900), "온실 회의"));
        // An hour that is over today is still an hour of the day that is shown.
        assert_eq!((read("오전 9시 점검").date, read("오전 9시 점검").begin), (shown, Some(540)));
        let tomorrow = read("내일 오전 10시 30분 모종 받기");
        assert_eq!((tomorrow.date, tomorrow.begin, &*tomorrow.title), (NOW.date.plus(1), Some(630), "모종 받기"));
        let whole = read("책장 정리");
        assert_eq!((whole.date, whole.begin, &*whole.title), (shown, None, "책장 정리"));
        assert_eq!(super::read("  ", NOW, shown), None);
    }

    #[test]
    fn months_lie_in_their_weeks() {
        let column = Rect::new(1292.0, 74.0, 260.0, 400.0);
        let month = Date { year: 2026, month: 12, day: 1 };
        let all: Vec<_> = days(month, column).collect();
        assert_eq!(
            (all.len(), all[0].1.y, all[30].1.y),
            (31, column.y + BODY + WEEK, column.y + BODY + WEEK + WEEK.min(WEEKS / 5.0) * 4.0)
        );
        assert!((all[5].1.x - 1284.0).abs() < 0.01, "the sixth is a Sunday");
        // August 2026 begins on a Saturday and needs six weeks.
        let august: Vec<_> = days(Date { month: 8, ..month }, column).collect();
        assert!(august[30].1.bottom() <= column.y + PLANS);
        assert!(is_red(Date { month: 12, day: 25, ..month }) && !is_red(NOW.date));
    }
}
