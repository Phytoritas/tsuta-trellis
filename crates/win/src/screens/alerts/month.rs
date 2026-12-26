//! The days of a month below the notifications, and what is planned on the chosen one.
use super::*;
use crate::notes::Plan;
use crate::screens::sheet::{pen, plans as calendar};
use tsuta_index::Date;

const HEAD: f32 = 34.;
const WEEK: f32 = 25.;
const LINE: f32 = 23.;
/// So many appointments of a day. The calendar itself has all of them.
const MOST: usize = 3;
const SIDE: f32 = 14.;

#[derive(Default)]
pub(super) struct Month {
    pub area: Rect,
    shown: Option<Date>,
    picked: Option<Date>,
}

impl Month {
    fn first(&self, s: &State) -> Date {
        self.shown.unwrap_or(s.now.date).first_of_month()
    }

    fn day(&self, s: &State) -> Date {
        self.picked.unwrap_or(s.now.date)
    }

    fn plans<'a>(&self, s: &'a State) -> Vec<&'a Plan> {
        let day = self.day(s);
        s.plans().filter(|p| p.date <= day && s.calendars.last_day(p) >= day).take(MOST).collect()
    }

    /// Appointments stay private while others can see the screen.
    pub fn height(&self, s: &State) -> f32 {
        if s.tidying.sharing {
            return 0.;
        }
        HEAD + self.weeks(s) + 7. + LINE * self.plans(s).len().max(1) as f32 + 9.
    }

    fn hidden(&self, s: &State) -> bool {
        self.area.is_empty() || s.tidying.sharing
    }

    fn weeks(&self, s: &State) -> f32 {
        let month = self.first(s);
        let cells = calendar::lead(month) + i64::from(month.last_of_month().day);
        calendar::NAMES + ((cells + 6) / 7) as f32 * WEEK
    }

    fn head(&self) -> Rect {
        Rect::new(self.area.x + SIDE, self.area.y + 4., self.area.w - 2. * SIDE, HEAD - 4.)
    }

    fn grid(&self) -> Rect {
        let head = self.head();
        Rect::new(head.x, head.bottom(), head.w, 0.)
    }

    fn lines(&self, s: &State) -> Rect {
        let y = self.grid().y + self.weeks(s) + 7.;
        Rect::new(self.area.x + 8., y, self.area.w - 16., LINE * self.plans(s).len().max(1) as f32)
    }

    /// Everything but the days, in the order of the keys.
    pub fn controls(&self, s: &State) -> Vec<(Act, Rect)> {
        if self.hidden(s) {
            return Vec::new();
        }
        let head = self.head();
        let arrow = |place: f32| Rect::new(head.right() + 6. - 26. * place, head.y + 2., 26., 26.);
        let mut all = vec![(Act::Turn(-1), arrow(2.)), (Act::Turn(1), arrow(1.)), (Act::Plans, self.lines(s))];
        if self.shown.is_some() || self.picked.is_some() {
            let w = if words::is_korean() { 44. } else { 52. };
            all.insert(0, (Act::Today, Rect::new(arrow(2.).x - w - 4., head.y + 3., w, 24.)));
        }
        all
    }

    pub fn hit(&self, s: &State, at: Point) -> Option<Act> {
        if self.hidden(s) || !self.area.contains(at) {
            return None;
        }
        let control = self.controls(s).into_iter().find(|(_, r)| r.contains(at));
        let day = || calendar::days(self.first(s), self.grid(), WEEK).find(|(_, r)| r.contains(at));
        control.map(|(a, _)| a).or_else(|| day().map(|(date, _)| Act::Day(date)))
    }

    pub fn forget(&mut self) {
        (self.shown, self.picked) = (None, None);
    }

    pub fn turn(&mut self, months: i64, s: &State) -> Date {
        let month = self.first(s).plus_months(months);
        self.shown = (month != s.now.date.first_of_month()).then_some(month);
        month
    }

    pub fn pick(&mut self, date: Date, s: &State) {
        self.picked = (date != s.now.date).then_some(date);
    }

    pub fn draw(&self, c: &mut Canvas, v: &View, over: impl Fn(Act) -> (bool, bool, bool)) {
        if self.hidden(v.state) {
            return;
        }
        let (s, d) = (v.state, v.desk);
        let (today, month, head) = (s.now.date, self.first(s), self.head());
        c.fill(Rect::new(head.x, self.area.y, head.w, 1.), d.line);
        let year = if month.year == today.year { String::new() } else { format!(" {}", month.year) };
        c.text(&format!("{}{year}", words::month(month.month)), head, parts::strong(), d.ink);
        for (act, r) in self.controls(s) {
            let (hover, down, focus) = over(act);
            parts::touch(c, r, 7., hover, down, v);
            if focus {
                c.outline(r, 7., 1.5, d.accent)
            }
            match act {
                Act::Turn(step) => {
                    let icon = if step < 0 { Icon::Left } else { Icon::Right };
                    parts::sign(c, icon, r.centered(14., 14.), if hover { d.ink } else { d.ink_soft });
                }
                Act::Today => {
                    c.text(act.label(s), r, parts::small(s.dark).aligned(Align::Center), d.accent);
                }
                _ => {}
            }
        }
        let grid = self.grid();
        let sunday = month.plus(-calendar::lead(month));
        for index in 0..7 {
            let ink = if index == 0 { pen::red(v) } else { d.ink_soft };
            let name = words::weekday(sunday.plus(index));
            let cell = calendar::across(grid, index as usize, grid.y, 20.);
            c.text(name, cell, parts::small(s.dark).aligned(Align::Center), ink);
        }
        let last = month.last_of_month();
        let mut marks = [None; 32];
        for plan in s.plans().take_while(|p| p.date <= last) {
            let end = s.calendars.last_day(plan).min(last);
            if end >= month {
                marks[plan.date.max(month).day as usize..=end.day as usize].fill(Some(plan.id));
            }
        }
        for (date, cell) in calendar::days(month, grid, WEEK) {
            let (now, picked) = (date == today, date == self.day(s));
            let place = cell.centered(28., WEEK - 1.);
            if now {
                c.round(place, 7., d.chosen);
            } else if picked {
                c.round(place, 7., d.theme.open);
            }
            let (hover, down, _) = over(Act::Day(date));
            parts::touch(c, place, 7., hover, down, v);
            let ink = match now {
                true => d.chosen_ink,
                false if calendar::is_red(date) => pen::red(v),
                false => d.ink,
            };
            let style = if now || picked { parts::bold(12.5) } else { parts::fact(s.dark) };
            c.text(&date.day.to_string(), cell, style.aligned(Align::Center), ink);
            if let Some(id) = marks[date.day as usize] {
                let mark = if s.calendars.connected() { s.calendars.mark(id, d) } else { d.accent };
                let dot = Point { x: cell.center().x, y: cell.bottom() - 2.4 };
                c.circle(dot, 1.4, if now { d.chosen_ink } else { mark });
            }
        }
        let lines = self.lines(s);
        let mut row = Rect::new(lines.x + 6., lines.y, lines.w - 12., LINE);
        for plan in self.plans(s) {
            let time = self.time(plan, s);
            c.text(&time, Rect { w: 84., ..row }, parts::fact(s.dark), d.ink_soft);
            let title = Rect { x: row.x + 88., w: row.w - 88., ..row };
            c.text(&plan.title, title, parts::strong(), d.ink);
            row.y += LINE;
        }
        if self.plans(s).is_empty() {
            c.text(self.nothing(s), row, parts::fact(s.dark), d.ink_soft);
        }
    }

    fn time(&self, plan: &Plan, s: &State) -> String {
        match plan.begin.filter(|_| plan.date == self.day(s)) {
            Some(begin) => words::clock(begin),
            None if plan.begin.is_none() => words::all_day().to_owned(),
            None => either("전날부터", "Ongoing").to_owned(),
        }
    }

    fn nothing(&self, s: &State) -> &'static str {
        if self.day(s) == s.now.date {
            either("오늘은 잡힌 일정이 없어요", "Nothing planned today")
        } else {
            either("잡힌 일정이 없어요", "Nothing planned")
        }
    }

    pub fn names(&self, s: &State) -> Vec<Named> {
        if self.hidden(s) {
            return Vec::new();
        }
        let plans = self.plans(s);
        let said: Vec<_> = plans.iter().map(|plan| format!("{} {}", self.time(plan, s), plan.title)).collect();
        let name = |act: Act| match act {
            Act::Plans if said.is_empty() => self.nothing(s).to_owned(),
            Act::Plans => said.join(" · "),
            _ => act.label(s).to_owned(),
        };
        let controls = self.controls(s).into_iter().map(|(act, area)| Named { area, name: name(act), role: Role::Button });
        let days = calendar::days(self.first(s), self.grid(), WEEK).map(|(date, area)| Named {
            area,
            name: words::day_long(date),
            role: Role::Button,
        });
        controls.chain(days).collect()
    }
}
