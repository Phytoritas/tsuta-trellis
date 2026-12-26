//! 일정. The days of a month and the appointments of a day, of this week or of all days to come.

use super::Sheet;
use super::columns::{Branch, Card, paint_line, two_lines};
use super::layout::*;
use super::pen::{self, Button, Look};
use super::places::{Deed, Line, Scroll, Section, Spot, Zone};
use crate::notes::Plan;
use crate::panel::{Cx, View};
use crate::parts;
use crate::state::{Command, State};
use crate::words::{self, either};
use tsuta_index::{Commands, Date, Moment, Reader, Reading, What as Meaning};
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::text_field::TextField;

pub(super) fn destinations(state: &State) -> crate::menu::Menu {
    use crate::calendars::{Destination, caption};
    use crate::menu::{Item, Menu};
    let mut items =
        vec![Item::new(words::this_pc(), Some(Icon::Home), Command::WriteTo(None)).ticked(state.destination().is_none())];
    for (s, c) in state.calendars.choices() {
        let target = Some(Destination::new(s, &c.id));
        let ticked = state.settings.calendar == target;
        items.push(Item::new(caption(s, c), Some(Icon::Calendar), Command::WriteTo(target)).ticked(ticked));
    }
    Menu { items }
}

/// An appointment without a length takes an hour.
const USUAL: u16 = 60;
/// The rows of the first column. The last one is there when another day was chosen in the month.
const TODAY: usize = 0;
const COMING: usize = 2;
const PICKED: usize = 3;

/// Days off that are the same in every year.
const OFF: [(u8, u8); 8] = [(1, 1), (3, 1), (5, 5), (6, 6), (8, 15), (10, 3), (10, 9), (12, 25)];

pub(in crate::screens) fn is_red(date: Date) -> bool {
    date.weekday() == 6 || OFF.contains(&(date.month, date.day))
}

/// What was written, as an appointment.
#[derive(Clone, Debug, PartialEq)]
struct Written {
    date: Date,
    begin: Option<u16>,
    length: u16,
    title: String,
    /// A day or a time was named.
    timed: bool,
}

/// Reads "내일 3시 회의". A line that names no day belongs to the day that is shown.
fn read(words: &str, now: Moment, shown: Date) -> Option<Written> {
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
    let of = |plan: tsuta_index::Appointment, date, timed| {
        let title = if plan.title.is_empty() { either("일정", "Appointment").to_owned() } else { plan.title };
        let length = if plan.begin.is_some() { plan.length } else { USUAL };
        Written { date, begin: plan.begin, length, title, timed }
    };
    if let Some((plan, parts)) = read(now)
        && parts.iter().any(|part| matches!(part.what, Meaning::Time(..) | Meaning::Day(_)))
    {
        let date = plan.date;
        return Some(of(plan, date, true));
    }
    let midnight = Moment { date: shown, minute: 0 };
    let read = read(midnight).map(|(plan, _)| {
        let timed = plan.begin.is_some();
        of(plan, shown, timed)
    });
    let usual = || Written { date: shown, begin: None, length: USUAL, title: words.to_owned(), timed: false };
    Some(read.unwrap_or_else(usual))
}

/// Reads only a day and a time, as they stand beside an appointment that is changed.
fn read_when(words: &str, now: Moment, shown: Date) -> Option<(Date, Option<u16>)> {
    let short = words.replace(words::all_day(), " ");
    let all_day = short.len() != words.len();
    if short.trim().is_empty() {
        return Some((shown, None));
    }
    if all_day {
        // A day alone is no appointment for the reader, so a time stands beside it.
        let written = read(&format!("{} {}", short.trim(), words::clock_words(540)), now, shown)?;
        return written.timed.then_some((written.date, None));
    }
    let written = read(&short, now, shown).filter(|written| written.timed)?;
    Some((written.date, written.begin))
}

pub(super) fn is_over(plan: &Plan, state: &State) -> bool {
    let local_day = !state.calendars.connected() && state.now.date == plan.date;
    started(plan, state.now) && (local_day || !state.calendars.in_progress(plan, state.now))
}

pub(super) fn started(plan: &Plan, now: Moment) -> bool {
    plan.date < now.date || plan.date == now.date && plan.begin.is_some_and(|begin| begin < now.minute)
}

/// The appointment that comes next, today or later.
pub(super) fn next_plan(state: &State) -> Option<&Plan> {
    state.plans().find(|plan| !started(plan, state.now))
}

/// So many appointments from today on. When there are more, those of this morning give way to the ones to come.
pub(super) fn coming(state: &State, count: usize) -> Vec<&Plan> {
    let plans: Vec<&Plan> = state.plans().filter(|plan| state.calendars.last_day(plan) >= state.now.date).collect();
    let next = plans.iter().position(|plan| !started(plan, state.now)).unwrap_or(plans.len());
    let first = next.saturating_sub(count.saturating_sub(plans.len() - next).max(1));
    plans.into_iter().skip(first).take(count).collect()
}

/// 오후 3:00, 내일, or 28일 월.
pub(super) fn when(plan: &Plan, today: Date) -> String {
    match plan.date.days() - today.days() {
        days if days < 0 => either("진행 중", "Ongoing").into(),
        0 => plan.begin.map_or(words::all_day().to_owned(), words::clock),
        1 => either("내일", "Tomorrow").to_owned(),
        _ if plan.date.month != today.month => words::day(plan.date),
        _ if words::is_korean() => format!("{}일 {}", plan.date.day, words::weekday(plan.date)),
        _ => format!("{} {}", words::weekday(plan.date), plan.date.day),
    }
}

/// 다음 일정까지 36분 남았어요.
pub(super) fn until_next(state: &State) -> String {
    let next = state
        .plans()
        .filter(|plan| plan.date == state.now.date)
        .filter_map(|plan| plan.begin)
        .find(|begin| *begin > state.now.minute);
    match next {
        Some(begin) => {
            let time = words::length(u32::from(begin - state.now.minute));
            if words::is_korean() {
                format!("다음 일정까지 {time} 남았어요")
            } else {
                format!("{time} until the next appointment")
            }
        }
        None => either("오늘 남은 일정은 없어요", "Nothing more planned today").to_owned(),
    }
}

/// 36분 뒤, 4일 뒤.
fn distance(plan: &Plan, state: &State) -> String {
    let now = state.now;
    let after = |time: String| if words::is_korean() { format!("{time} 뒤") } else { format!("in {time}") };
    match (plan.date.days() - now.date.days(), plan.begin) {
        _ if is_over(plan, state) => either("지났어요", "Over").to_owned(),
        _ if started(plan, now) => either("진행 중", "Ongoing").to_owned(),
        (0, Some(begin)) if begin == now.minute => words::now().to_owned(),
        (0, Some(begin)) => after(words::length(u32::from(begin - now.minute))),
        (0, None) => words::today().to_owned(),
        (1, _) => either("내일", "Tomorrow").to_owned(),
        (days, _) => after(if words::is_korean() { format!("{days}일") } else { format!("{days} days") }),
    }
}

/// 오후 3:00부터 1시간.
fn span(plan: &Plan, state: &State) -> String {
    let tsuta_agenda::Time::Hours { begin, length, .. } = state.calendars.time(plan) else { return words::all_day().to_owned() };
    let (from, length) = (words::clock(begin), words::length(length));
    if words::is_korean() { format!("{from}부터 {length}") } else { format!("{from}, {length}") }
}

/// Days of the week before a day. Weeks begin with Sunday here.
pub(in crate::screens) fn lead(date: Date) -> i64 {
    (i64::from(date.weekday()) + 1) % 7
}

/// One of seven places next to each other. The middle of the first and the last one stand at the sides of the area
/// like the letters of a heading.
pub(in crate::screens) fn across(area: Rect, index: usize, y: f32, high: f32) -> Rect {
    let step = (area.w - 18.0) / 6.0;
    let wide = step.min(30.0);
    Rect::new(area.x + 9.0 + step * index as f32 - wide / 2.0, y, wide, high)
}

/// From the names of the days to their figures.
pub(in crate::screens) const NAMES: f32 = 21.0;

pub(in crate::screens) fn days(month: Date, area: Rect, week: f32) -> impl Iterator<Item = (Date, Rect)> {
    let lead = lead(month);
    (0..i64::from(month.last_of_month().day)).map(move |day| {
        let place = (lead + day) as usize;
        (month.plus(day), across(area, place % 7, area.y + NAMES + (place / 7) as f32 * week, week))
    })
}

impl Sheet {
    fn month(&self, view: &View) -> Date {
        self.shown_month.unwrap_or(view.state.now.date).first_of_month()
    }

    /// The day new appointments belong to.
    fn day(&self, view: &View) -> Date {
        let picked = self.picked.filter(|_| self.branch[Section::Plans.index()] == PICKED);
        picked.unwrap_or(view.state.now.date)
    }

    /// Whether a row of the first column shows a day.
    fn shows(&self, branch: usize, date: Date, today: Date) -> bool {
        let sunday = today.plus(-lead(today));
        match branch {
            TODAY => date == today,
            1 => (sunday.days()..sunday.days() + 7).contains(&date.days()),
            COMING => date >= today,
            _ => Some(date) == self.picked,
        }
    }

    fn includes(&self, state: &State, branch: usize, plan: &Plan) -> bool {
        let today = state.now.date;
        if self.shows(branch, plan.date, today) {
            return true;
        }
        let first = match branch {
            TODAY | COMING => today,
            1 => today.plus(-lead(today)),
            _ => self.picked.unwrap_or(today),
        };
        state.calendars.includes(plan, first)
    }

    pub(super) fn plan_kinds(&self, view: &View) -> Vec<Branch> {
        let plans: Vec<_> = view.state.plans().collect();
        let count = |branch| plans.iter().filter(|plan| self.includes(view.state, branch, plan)).count();
        let mut kinds = vec![
            Branch::counted(Icon::Clock, words::today(), count(TODAY)),
            Branch::counted(Icon::Columns, either("이번 주", "This week"), count(1)),
            Branch::counted(Icon::Calendar, either("다가올 일정", "Coming up"), count(COMING)),
        ];
        if let Some(date) = self.picked {
            kinds.push(Branch::counted(Icon::Star, &words::day_short(date), count(PICKED)));
        }
        kinds
    }

    pub(super) fn plans_shown(&self, view: &View) -> Vec<u64> {
        view.state.plans().filter(|plan| self.includes(view.state, self.branch(), plan)).map(|plan| plan.id).collect()
    }

    /// The first shown appointment that is not over.
    pub(super) fn next_shown(&self, view: &View) -> Option<u64> {
        let mut shown = self.entries.iter().filter_map(|&id| view.state.plan(id));
        shown.find(|plan| !started(plan, view.state.now)).map(|plan| plan.id)
    }

    pub(super) fn no_plans(&self) -> (&'static str, &'static str) {
        let hint = either("내일 3시 회의처럼 적으면 돼요", "Write it like tomorrow 3 PM meeting");
        (either("잡힌 일정이 없어요", "Nothing planned"), hint)
    }

    fn plan<'a>(&self, view: &View<'a>) -> Option<&'a Plan> {
        view.state.plan(self.chosen()?)
    }

    pub(super) fn plan_card(&self, view: &View) -> Option<Card> {
        let plan = self.plan(view)?;
        let book = &view.state.calendars;
        let last = book.last_day(plan);
        let day = if last == plan.date {
            words::day_long(plan.date)
        } else {
            format!("{} – {}", words::day(plan.date), words::day(last))
        };
        let mut facts = vec![
            (either("날짜", "Day"), day),
            (either("시간", "Time"), span(plan, view.state)),
            (either("남은 때", "Until then"), distance(plan, view.state)),
        ];
        if book.connected() {
            facts.push((either("캘린더", "Calendar"), book.label(plan.id)));
        }
        let note = match book.explanation(plan.id) {
            Some(message) if plan.memo.is_empty() => message.into(),
            Some(message) => format!("{message}\n{}", plan.memo),
            None => plan.memo.clone(),
        };
        Some(Card { title: plan.title.clone(), note, facts, ..Card::default() })
    }

    pub(super) fn plan_deeds(&self, view: &View) -> Vec<(Deed, Button)> {
        if !self.chosen().is_some_and(|id| view.state.calendars.editable(id)) {
            return Vec::new();
        }
        if self.editing {
            return vec![
                (Deed::Save, Button::main(either("저장", "Save"))),
                (Deed::Cancel, Button::new(either("그만두기", "Cancel"))),
            ];
        }
        vec![(Deed::Edit, Button::main(either("고치기", "Edit"))), (Deed::Remove, Button::new(either("삭제", "Remove")))]
    }

    /// The day stands in front, so that a week reads like a calendar.
    pub(super) fn paint_plan_row(&self, canvas: &mut Canvas, view: &View, id: u64, row: Rect, look: Look) {
        let Some(plan) = view.state.plan(id) else { return };
        let over = is_over(plan, view.state);
        let date = if matches!(self.branch(), TODAY | PICKED) { self.day(view) } else { plan.date };
        let look = if over && !look.chosen { Look { ink: view.desk.ink_faint, soft: view.desk.ink_faint, ..look } } else { look };
        let tile = Rect::new(row.x + 9.0, row.center().y - 15.0, 30.0, 30.0);
        canvas.round(tile, 6.6, if look.chosen { look.ink.alpha(0.16) } else { view.desk.fill });
        let red = !look.chosen && !over && is_red(date);
        let ink = if red { pen::red(view) } else { look.ink };
        let day = Style { size: 14.0, ..parts::strong() }.aligned(Align::Center);
        canvas.text(&date.day.to_string(), Rect { y: tile.y + 1.5, h: 17.0, ..tile }, day, ink);
        let week = Style::new(9.5, Weight::Semibold).aligned(Align::Center);
        canvas.text(words::weekday(date), Rect { y: tile.y + 16.5, h: 11.0, ..tile }, week, if red { ink } else { look.soft });
        if view.state.calendars.connected() {
            let dot = Point { x: tile.right() - 1., y: tile.y + 1. };
            let mark = view.state.calendars.mark(id, view.desk);
            canvas.circle(dot, 4.7, if look.chosen { look.ink } else { view.desk.fill_strong });
            canvas.circle(dot, 3.5, mark);
        }
        let time = if date > plan.date && plan.begin.is_some() {
            either("전날부터", "From the previous day").into()
        } else {
            span(plan, view.state)
        };
        two_lines(canvas, view, row, (&plan.title, &time, &distance(plan, view.state)), look);
    }

    pub(super) fn lay_new_plan(&mut self, view: &View, mut line: Rect) {
        if view.state.calendars.choices().next().is_some() {
            let w = (line.w * 0.39).min(if words::is_korean() { 126. } else { 152. });
            let place = Rect { x: line.right() - w, w, ..line };
            line.w -= w + 3.;
            self.put(Zone::List, Spot::Destination, place);
        }
        self.put(Zone::List, Spot::Line(Line::NewPlan), line);
    }

    pub(super) fn paint_new_plan(&mut self, canvas: &mut Canvas, view: &View) {
        if let Some(place) = self.area_of(&Spot::Destination) {
            let state = view.state;
            let desk = view.desk;
            let (name, mark) = state.destination().map_or((words::this_pc(), desk.ink_faint), |(s, c)| {
                (crate::calendars::name(s, c), crate::calendars::colour(desk, c.colour))
            });
            canvas.round(place.inset(0., 2.), 7., desk.fill);
            canvas.circle(Point { x: place.x + 11., y: place.center().y }, 3.4, mark);
            let room = Rect { x: place.x + 20., w: (place.w - 43.).max(0.), ..place };
            pen::label(canvas, name, room, pen::small(view), desk.ink);
            pen::sign(canvas, Icon::Down, Point { x: place.right() - 13., y: place.center().y }, 13., desk.ink_soft);
        }
        let spot = Spot::Line(Line::NewPlan);
        let Some(line) = self.area_of(&spot) else { return };
        let writes = self.focus.as_ref() == Some(&spot);
        // What the line will become, while it is being written.
        let written = read(self.new_plan.text(), view.state.now, self.day(view)).filter(|_| writes);
        let note = written.map_or(String::new(), |written| {
            let time = written.begin.map_or(words::all_day().to_owned(), words::clock);
            if written.date == view.state.now.date { time } else { format!("{} {time}", words::day_short(written.date)) }
        });
        let hint = if self.area_of(&Spot::Destination).is_some() {
            either("내일 3시 회의처럼 입력", "Tomorrow 3 PM meeting")
        } else {
            either("내일 3시 회의처럼 적고 Enter", "Write it like tomorrow 3 PM meeting")
        };
        let note = if line.w < 232. { String::new() } else { note };
        let state = (writes, self.is_hovered(&spot));
        paint_line(canvas, view, &mut self.new_plan, line, (hint, &note), state);
    }

    pub(super) fn paint_plan_lines(&mut self, canvas: &mut Canvas, view: &View, area: Rect) {
        let desk = view.desk;
        for (line, words, hint) in [
            (Line::Title, either("제목", "Title"), either("무엇을 하나요", "What is it")),
            (Line::When, either("때", "When"), either("12월 28일 오후 4시", "Dec 28 4 PM")),
            (Line::Memo, either("메모", "Memo"), either("기억할 내용", "What to remember")),
        ] {
            self.paint_field(canvas, view, line, words, hint);
        }
        if !self.frame.flat
            && let Some(place) = self.area_of(&Spot::Line(Line::When))
        {
            let below = Rect::new(area.x + 2.0, place.bottom() + 7.0, area.w - 4.0, 40.0);
            let shown = self.plan(view).map_or(view.state.now.date, |plan| plan.date);
            match read_when(self.when.text(), view.state.now, shown) {
                Some((date, begin)) if !self.misread => {
                    let time = begin.map_or(words::all_day().to_owned(), words::clock);
                    canvas.text(
                        &format!("{} {time}", words::day_long(date)),
                        Rect { h: 18.0, ..below },
                        pen::small(view),
                        desk.accent,
                    );
                }
                _ => {
                    let hint = either("12월 28일 오후 4시처럼 적어 주세요", "Write it like Dec 28 4 PM");
                    canvas.paragraph(hint, below, pen::small(view), if self.misread { desk.warm } else { desk.ink_soft });
                }
            }
        }
        self.paint_deeds(canvas, view);
    }

    // What happens to appointments.

    /// Lets a row of the first column be open that shows this day.
    fn show_day(&mut self, date: Date, today: Date) {
        let index = Section::Plans.index();
        if self.shows(self.branch[index], date, today) {
            return;
        }
        self.branch[index] = if date == today { TODAY } else { PICKED };
        if date != today {
            self.picked = Some(date);
        }
    }

    pub(super) fn add_plan(&mut self, cx: &mut Cx) {
        let now = cx.view.state.now;
        if let Some(written) = read(self.new_plan.text(), now, self.day(&cx.view)) {
            self.show_day(written.date, now.date);
            self.want_new(&cx.view);
            let Written { date, begin, length, title, .. } = written;
            cx.send(Command::AddAppointment { date, begin, length, title, memo: String::new() });
        }
        self.new_plan = TextField::default();
        self.repaint_columns(cx);
    }

    pub(super) fn change_plan(&mut self, id: u64, cx: &mut Cx) {
        let Some(plan) = cx.view.state.plan(id) else { return };
        if !cx.state.calendars.editable(id) {
            return;
        }
        self.original_event = cx.state.calendars.event(id).cloned();
        (self.editing, self.misread) = (true, false);
        self.loaded = Some(id);
        self.memo = TextField::new(&plan.memo);
        self.title = TextField::new(&plan.title);
        let time = plan.begin.map_or(words::all_day().to_owned(), words::clock_words);
        self.when = TextField::new(&format!("{} {time}", words::day(plan.date)));
        self.write_in(Line::Title, cx);
        self.repaint(Zone::Details, cx);
    }

    /// Keep the appointment ID and the exact day when only the title or memo changed.
    pub(super) fn keep_plan(&mut self, id: u64, cx: &mut Cx) {
        let state = cx.view.state;
        let Some(plan) = state.plan(id) else { return };
        if self.original_event.as_ref() != state.calendars.event(id) || !state.calendars.editable(id) {
            cx.send(Command::Say(words::calendar_trouble(tsuta_agenda::Trouble::Gone).into()));
            return self.go_to_choice(cx);
        }
        let time = plan.begin.map_or(words::all_day().to_owned(), words::clock_words);
        let when = if self.when.text() == format!("{} {time}", words::day(plan.date)) {
            Some((plan.date, plan.begin))
        } else {
            read_when(self.when.text(), state.now, plan.date)
        };
        let Some((date, begin)) = when else {
            self.misread = true;
            return self.write_in(Line::When, cx);
        };
        if begin.is_some_and(|minute| minute % 5 != 0)
            && self.original_event.as_ref().is_some_and(|event| event.id.service == tsuta_agenda::Service::Kakao)
        {
            cx.send(Command::Say(words::five_minutes().into()));
            return self.write_in(Line::When, cx);
        }
        let title = if self.title.text() == plan.title || self.title.text().trim().is_empty() {
            plan.title.clone()
        } else {
            self.title.text().trim().to_owned()
        };
        let changed = Plan { date, begin, title, memo: self.memo.text().to_owned(), ..*plan };
        if changed != *plan {
            self.show_day(date, state.now.date);
            cx.send(Command::ChangePlan(changed));
        }
        self.go_to_choice(cx);
    }

    /// Opens an appointment that was pressed at a glance.
    pub(super) fn open_plan(&mut self, id: u64, cx: &mut Cx) {
        let state = cx.view.state;
        let Some(plan) = state.plan(id) else { return };
        let index = Section::Plans.index();
        self.branch[index] = if state.calendars.includes(plan, state.now.date) { TODAY } else { COMING };
        self.entry[index] = Some(id);
        self.open(Section::Plans, cx);
    }

    /// Shows a day of the month. At a glance this leads to the appointments.
    pub(super) fn pick_day(&mut self, date: Date, cx: &mut Cx) {
        let today = cx.view.state.now.date;
        let index = Section::Plans.index();
        self.picked = (date != today).then_some(date);
        self.branch[index] = if date == today { TODAY } else { PICKED };
        self.entry[index] = None;
        if self.section != Section::Plans {
            return self.open(Section::Plans, cx);
        }
        (self.row, self.list, self.editing) = (0, Scroll::default(), false);
        self.vine.forget();
        self.arrange(cx, false);
        self.show_choice(cx, false);
        self.repaint_columns(cx);
    }

    pub(super) fn pick_today(&mut self, cx: &mut Cx) {
        (self.shown_month, self.picked) = (None, None);
        self.turn_month(0, cx);
    }

    pub(super) fn turn_month(&mut self, months: i64, cx: &mut Cx) {
        let month = self.month(&cx.view).plus_months(months);
        self.shown_month = Some(month);
        cx.send(Command::Calendar(crate::calendars::Action::Month(month)));
        self.lay(cx.canvas, &cx.view);
        self.repaint(if self.section == Section::Glance { Zone::Month } else { Zone::Branches }, cx);
    }

    // The month.

    /// The heading and the days below the rows of the first column, when there is room for them.
    fn small_month(&self) -> Option<(Rect, Rect)> {
        let column = self.frame.branches;
        // The place stays the same when a row for another day comes.
        let top = column.y + BRANCH * (PICKED + 1) as f32 + 10.0;
        let head = Rect::new(column.x + 9.0, top, column.w - 18.0, HEAD);
        let days = Rect { y: head.bottom() + 2.0, h: NAMES + WEEK_SMALL * 6.0, ..head };
        (days.bottom() <= column.bottom() - BRANCH).then_some((head, days))
    }

    pub(super) fn lay_small_month(&mut self, canvas: &mut Canvas, view: &View) {
        let column = self.frame.branches;
        let button = Rect { y: column.bottom() - BRANCH, h: BRANCH, ..column };
        if button.y >= column.y + self.branches.len() as f32 * BRANCH {
            self.put(Zone::Branches, Spot::Calendars, button);
        }
        if let Some((head, days)) = self.small_month() {
            self.lay_month(canvas, view, Zone::Branches, head, days, WEEK_SMALL);
        }
    }

    pub(super) fn paint_small_month(&self, canvas: &mut Canvas, view: &View) {
        if let Some(button) = self.area_of(&Spot::Calendars) {
            let ink = view.desk.ink_soft;
            pen::sign(canvas, Icon::Link, Point { x: button.x + 18., y: button.center().y }, 17., ink);
            canvas.text(words::calendars(), Rect { x: button.x + 36., w: button.w - 40., ..button }, pen::body(view), ink);
        }
        if let Some((head, days)) = self.small_month() {
            self.paint_month(canvas, view, head, days, WEEK_SMALL, true);
        }
    }

    /// Whether the month is the large one at a glance, which names the year.
    fn names_year(week: f32) -> bool {
        week == WEEK
    }

    pub(super) fn lay_month(&mut self, canvas: &mut Canvas, view: &View, zone: Zone, head: Rect, area: Rect, week: f32) {
        let month = self.month(view);
        let year = canvas.width(&month.year.to_string(), pen::small(view)) + 6.0;
        let right = head.right() - if Sheet::names_year(week) { year } else { -7.0 };
        for (step, place) in [(1, 1.0), (-1, 2.0)] {
            self.put(zone, Spot::Month(step), Rect::new(right - 24.0 * place, head.y + 1.0, 24.0, 24.0));
        }
        for (date, cell) in days(month, area, week) {
            self.put(zone, Spot::Day(date), cell);
        }
    }

    pub(super) fn paint_month(&self, canvas: &mut Canvas, view: &View, head: Rect, area: Rect, week: f32, hot: bool) {
        let desk = view.desk;
        let (today, month) = (view.state.now.date, self.month(view));
        let name = words::month(month.month);
        if Sheet::names_year(week) {
            pen::heading(canvas, view, head, &name, &month.year.to_string());
        } else {
            // The year is worth a word only when it is another one.
            let year = if month.year == today.year { String::new() } else { format!(" {}", month.year) };
            canvas.text(&format!("{name}{year}"), head, parts::strong(), desk.ink);
        }
        for (step, icon) in [(-1, Icon::Left), (1, Icon::Right)] {
            let spot = Spot::Month(step);
            if hot && let Some(place) = self.area_of(&spot) {
                pen::sign(canvas, icon, place.center(), 14.0, if self.is_hovered(&spot) { desk.ink } else { desk.ink_soft });
            }
        }
        let middle = |style: Style| style.aligned(Align::Center);
        // Figures of a very small month must not touch each other.
        let size = if across(area, 0, 0.0, 0.0).w < 21.0 { 11.5 } else { 12.5 };
        let sunday = month.plus(-lead(month));
        for index in 0..7 {
            let ink = if index == 0 { pen::red(view) } else { desk.ink_soft };
            let name = words::weekday(sunday.plus(index));
            // Three letters are too much for a small month.
            let short =
                if Sheet::names_year(week) { name.len() } else { name.char_indices().nth(1).map_or(name.len(), |next| next.0) };
            pen::label(canvas, &name[..short], across(area, index as usize, area.y, 20.0), middle(pen::small(view)), ink);
        }
        let mut marked = [None; 32];
        if hot {
            let last = month.last_of_month();
            for plan in view.state.plans().take_while(|p| p.date <= last) {
                let end = view.state.calendars.last_day(plan).min(last);
                if end >= month {
                    marked[plan.date.max(month).day as usize..=end.day as usize].fill(Some(plan.id));
                }
            }
        }
        for (date, cell) in days(month, area, week) {
            let place = cell.centered(cell.w.min(28.0), week - 1.0);
            let (now, picked) = (date == today, Some(date) == self.picked);
            if now {
                canvas.round(place, 7.0, desk.chosen);
            } else if picked {
                canvas.round(place, 7.0, desk.theme.open);
            }
            let ink = match now {
                true => desk.chosen_ink,
                false if is_red(date) => pen::red(view),
                false => desk.ink,
            };
            let style = if now || picked { Style { size, ..parts::strong() } } else { Style { size, ..pen::fact(view) } };
            pen::label(canvas, &date.day.to_string(), cell, middle(style), ink);
            if let Some(id) = marked[date.day as usize] {
                let dot = Point { x: cell.center().x, y: cell.bottom() - 2.4 };
                let mark = if view.state.calendars.connected() { view.state.calendars.mark(id, desk) } else { desk.accent };
                canvas.circle(dot, 1.4, if now { desk.chosen_ink } else { mark });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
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
    fn a_changed_time_is_read_as_it_was_written() {
        for language in [Language::Korean, Language::English] {
            let _turn = crate::words::speak(language);
            for (date, begin) in
                [(NOW.date, Some(900)), (NOW.date.plus(4), Some(960)), (NOW.date, Some(540)), (NOW.date.plus(1), None)]
            {
                let time = begin.map_or(words::all_day().to_owned(), words::clock_words);
                let written = format!("{} {time}", words::day(date));
                assert_eq!(read_when(&written, NOW, NOW.date), Some((date, begin)), "{written}");
            }
        }
        let _turn = crate::words::speak(Language::Korean);
        assert_eq!(read_when("언젠가", NOW, NOW.date), None);
        assert_eq!(read_when("오후 5시", NOW, NOW.date.plus(4)), Some((NOW.date.plus(4), Some(1020))));
    }

    #[test]
    fn months_lie_in_their_weeks() {
        let area = Rect::new(818.0, 38.0, 238.0, 0.0);
        let month = Date { year: 2026, month: 12, day: 1 };
        let all: Vec<_> = days(month, area, WEEK).collect();
        assert_eq!((all.len(), all[0].1.y, all[30].1.y), (31, 59.0, 59.0 + WEEK * 4.0));
        assert!((all[5].1.center().x - 827.0).abs() < 0.01, "the sixth is a Sunday");
        // August 2026 begins on a Saturday and needs six weeks.
        let august: Vec<_> = days(Date { month: 8, ..month }, area, WEEK).collect();
        assert!(august[30].1.bottom() <= SECOND);
        assert!(is_red(Date { month: 12, day: 25, ..month }) && !is_red(NOW.date));
    }

    #[test]
    fn the_next_appointment_is_always_among_the_shown_ones() {
        let _turn = crate::words::speak(Language::Korean);
        let mut state = demo::state(false);
        state.now = NOW;
        assert_eq!(coming(&state, 5).first().map(|plan| &*plan.title), Some("온습도계 점검"));
        for minute in 1..10 {
            state.notes.add_plan(NOW.date, Some(minute * 10), 10, "아침");
        }
        let shown = coming(&state, 5);
        assert_eq!((shown.len(), shown[1].id), (5, next_plan(&state).unwrap().id));
    }
}
