//! 작업 이어하기. Desks that were put away, and what was done today. The whole of both has a window of its own.

use super::Sheet;
use super::columns::{Branch, Card, Top, two_lines};
use super::pen::{self, Button, Look};
use super::places::{Deed, Spot, Zone};
use crate::panel::{Cx, View};
use crate::state::{Command, Work};
use crate::when;
use crate::words::{self, either};
use tsuta_index::Moment;
use tsuta_shell::workspace::desks::{DeskWindow, Stand};
use tsuta_ui::canvas::Canvas;
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;

/// What a desk is called until it gets a name in its own window.
pub(super) fn new_name(now: Moment) -> String {
    let time = words::clock(now.minute);
    if words::is_korean() {
        format!("{} {time}의 책상", words::day(now.date))
    } else {
        format!("Desk of {}, {time}", words::day(now.date))
    }
}

pub(super) fn rests() -> &'static str {
    either("쉬는 중", "Off")
}

fn clock_of(hours: f32) -> String {
    words::clock((hours * 60.0).round() as u16)
}

fn put_away(id: u64) -> Moment {
    when::moment((id / 1000) as i64)
}

impl Sheet {
    /// The pieces of work of today, unless another day is being shown elsewhere.
    fn works<'a>(&self, view: &View<'a>) -> &'a [Work] {
        let day = &view.state.day;
        if day.date == Some(view.state.now.date) { &day.view.works } else { &[] }
    }

    pub(super) fn desk_kinds(&self, view: &View) -> Vec<Branch> {
        vec![
            Branch::counted(Icon::Desktops, either("저장한 책상", "Desks"), view.state.desks.len()),
            Branch::counted(Icon::LeafLine, either("오늘의 덩굴", "Today"), self.works(view).len()),
        ]
    }

    /// Desks by their number, pieces of work by their place in the day. The newest comes first.
    pub(super) fn desks_shown(&self, view: &View) -> Vec<u64> {
        if self.branch() == 0 {
            view.state.desks.iter().map(|desk| desk.id).collect()
        } else {
            (0..self.works(view).len() as u64).rev().collect()
        }
    }

    pub(super) fn no_desks(&self, view: &View) -> (&'static str, &'static str) {
        if self.branch() == 0 {
            let hint =
                either("지금 열린 창들을 저장해 두면 나중에 그대로 펼쳐요", "Save the open windows and lay them out again later");
            return (either("저장한 책상이 없어요", "No desks yet"), hint);
        }
        if view.state.day.recording {
            let hint = either("일하는 동안 여기에 차례로 자라요", "What you do grows here in order");
            return (either("오늘은 아직 없어요", "Nothing yet today"), hint);
        }
        let hint = either(
            "켜 두면 어떤 창에서 일했는지 이 PC에만 적어요",
            "When it is on, the windows you used are noted on this PC only",
        );
        (either("기록을 쉬고 있어요", "Nothing is recorded"), hint)
    }

    pub(super) fn lay_desk_head(&mut self, line: Rect) {
        self.put(Zone::List, if self.branch() == 0 { Spot::PutAway } else { Spot::Record }, line);
    }

    pub(super) fn paint_desk_head(&self, canvas: &mut Canvas, view: &View) {
        let desk = view.desk;
        if let Some(line) = self.area_of(&Spot::PutAway) {
            let color = if self.is_hovered(&Spot::PutAway) { desk.ink } else { desk.ink_soft };
            pen::sign(canvas, Icon::Plus, Point { x: line.x + 17.0, y: line.center().y }, 17.0, color);
            let words = Rect::new(line.x + 38.0, line.y, line.w - 52.0, line.h);
            canvas.text(either("지금 책상 저장", "Save the present desk"), words, pen::body(view), color);
        } else if let Some(line) = self.area_of(&Spot::Record) {
            self.paint_switch(
                canvas,
                view,
                line,
                Icon::Clock,
                either("오늘 한 일 기록하기", "Record the day"),
                view.state.day.recording,
            );
        }
    }

    /// A row that switches something.
    pub(super) fn paint_switch(&self, canvas: &mut Canvas, view: &View, row: Rect, icon: Icon, words: &str, on: bool) {
        let middle = row.center().y;
        pen::sign(canvas, icon, Point { x: row.x + 24.0, y: middle }, 17.0, view.desk.ink_soft);
        canvas.text(words, Rect::new(row.x + 49.0, row.y, row.w - 110.0, row.h), pen::body(view), view.desk.ink);
        let switch = Rect::new(row.right() - 14.0 - 32.0, middle - 9.0, 32.0, 18.0);
        canvas.switch(switch, if on { 1.0 } else { 0.0 }, view.desk);
    }

    pub(super) fn paint_desk_row(&self, canvas: &mut Canvas, view: &View, key: u64, row: Rect, look: Look) {
        let state = view.state;
        let center = Point { x: row.x + 24.0, y: row.center().y };
        if self.branch() == 0 {
            let Some(index) = state.desks.iter().position(|desk| desk.id == key) else { return };
            let desk = &state.desks[index];
            let tile = Rect::new(center.x - 17.0, center.y - 11.0, 34.0, 22.0);
            paint_windows(canvas, view, &desk.windows, tile, look);
            let note = desk.note.lines().next().filter(|line| !line.is_empty());
            let below = note.map_or_else(|| words::windows(desk.windows.len()), str::to_owned);
            let then = put_away(desk.id);
            let time = if then.date == state.now.date { words::clock(then.minute) } else { words::day(then.date) };
            two_lines(canvas, view, row, (&desk.name, &below, &time), look);
        } else {
            let Some(work) = self.works(view).get(key as usize) else { return };
            paint_program(canvas, view, &work.app, &work.label, (center, 22.0), look);
            let used = work.used.iter().find(|used| used.minutes > 0).map_or("", |used| &used.name);
            let time = format!("{} ~ {}", clock_of(work.from), clock_of(work.to));
            two_lines(canvas, view, row, (&work.label, used, &time), look);
        }
    }

    pub(super) fn desk_card(&self, view: &View) -> Option<Card> {
        let (state, key) = (view.state, self.chosen()?);
        if self.branch() == 0 {
            let index = state.desks.iter().position(|desk| desk.id == key)?;
            let desk = &state.desks[index];
            let facts = vec![
                (either("저장한 때", "Saved"), words::moment(put_away(desk.id))),
                (either("창", "Windows"), words::windows(desk.windows.len())),
            ];
            return Some(Card { top: Top::Desk(index), title: desk.name.clone(), note: desk.note.trim().to_owned(), facts });
        }
        let work = self.works(view).get(key as usize)?;
        let minutes = ((work.to - work.from) * 60.0).round().max(0.0) as u32;
        let mut facts =
            vec![(either("시작", "From"), clock_of(work.from)), (either("걸린 시간", "Length"), words::length(minutes))];
        let used = work.used.iter().filter(|used| used.minutes > 0).take(5);
        facts.extend(used.enumerate().map(|(index, used)| {
            let name = if index == 0 { either("쓴 것", "Used") } else { "" };
            (name, used.name.clone())
        }));
        let title = if work.sentence.is_empty() { &work.label } else { &work.sentence };
        Some(Card { title: title.clone(), facts, ..Card::default() })
    }

    pub(super) fn desk_deeds(&self, _: &View) -> Vec<(Deed, Button)> {
        let enlarge = either("크게 보기", "Show all");
        match (self.branch(), self.chosen()) {
            (0, Some(_)) => {
                vec![(Deed::LayOut, Button::main(either("다시 열기", "Lay out"))), (Deed::Enlarge, Button::new(enlarge))]
            }
            _ => vec![(Deed::Enlarge, Button::main(enlarge))],
        }
    }

    /// The day may have been left at another one by the window that shows all days.
    pub(super) fn fetch_day(&mut self, cx: &mut Cx) {
        let today = cx.view.state.now.date;
        if cx.view.state.day.date != Some(today) {
            cx.send(Command::ShowDay(today));
        }
    }
}

/// The icon of a program, or a sign for what it shows.
fn paint_program(canvas: &mut Canvas, view: &View, key: &str, title: &str, (center, side): (Point, f32), look: Look) {
    let area = Rect::new(center.x - side / 2.0, center.y - side / 2.0, side, side);
    let title = title.to_lowercase();
    if key.ends_with("tsuta-trellis.exe") || key.ends_with("explorer.exe") {
        canvas.emblem(Emblem::Folder(Tone::Jade), area, 1.0);
    } else if let Some(icon) = view.state.icon(key) {
        canvas.picture(icon, area, 0.0, 1.0);
    } else {
        let is_photo = [".jpg", ".png", ".jpeg", ".webp"].iter().any(|ending| title.ends_with(ending));
        pen::sign(canvas, if is_photo { Icon::Photo } else { Icon::Document }, center, side * 0.9, look.soft);
    }
}

/// The windows of a desk where they stood.
pub(super) fn paint_small(canvas: &mut Canvas, view: &View, index: usize, area: Rect) {
    if let Some(desk) = view.state.desks.get(index) {
        paint_windows(canvas, view, &desk.windows, area, Look::usual(view.desk));
    }
}

fn paint_windows(canvas: &mut Canvas, view: &View, windows: &[DeskWindow], area: Rect, look: Look) {
    let theme = &view.desk.theme;
    let large = area.w > 100.0;
    let radius = if large { 9.0 } else { 4.0 };
    // The monitors lie side by side as they stand.
    let monitors = || windows.iter().map(|window| window.place.monitor.area).filter(|area| area.width() > 0);
    let (Some(left), Some(top)) = (monitors().map(|area| area.left).min(), monitors().map(|area| area.top).min()) else {
        return pen::blank(canvas, view, area, radius, large.then_some(Icon::Desktops));
    };
    let right = monitors().map(|area| area.right).max().unwrap_or(left + 1);
    let bottom = monitors().map(|area| area.bottom).max().unwrap_or(top + 1);
    let grow = (area.w / (right - left).max(1) as f32).min(area.h / (bottom - top).max(1) as f32);
    let ground = if look.chosen { look.ink.alpha(0.18) } else { theme.open.fade(0.8) };
    canvas.round(area, radius, ground);
    let (wide, high) = ((right - left) as f32 * grow, (bottom - top) as f32 * grow);
    let corner = Point { x: area.x + (area.w - wide) / 2.0, y: area.y + (area.h - high) / 2.0 };
    let pane = if theme.dark { Color::rgb(0x23352F) } else { Color::rgb(0xFFFFFF) };
    canvas.clipped_round(area, radius, |canvas| {
        for window in windows.iter().rev().filter(|window| window.place.stand != Stand::Minimized) {
            let place = &window.place;
            let frame = if place.stand == Stand::Maximized { place.monitor.work } else { place.frame };
            let at = |x: i32, y: i32| Point { x: corner.x + (x - left) as f32 * grow, y: corner.y + (y - top) as f32 * grow };
            let (from, to) = (at(frame.left, frame.top), at(frame.right, frame.bottom));
            let frame = Rect::new(from.x, from.y, to.x - from.x, to.y - from.y);
            if !large {
                canvas.round(frame, 1.5, if look.chosen { look.ink.alpha(0.55) } else { pane.fade(0.8) });
                canvas.outline(frame, 1.5, 0.5, look.ink.alpha(0.3));
                continue;
            }
            canvas.shadow(frame, 4.0, 4.0, theme.shadow.alpha(0.28));
            canvas.round(frame, 4.0, pane);
            canvas.outline(frame, 4.0, 0.5, look.ink.alpha(0.2));
            let icon = Rect::new(frame.x + 5.0, frame.y + 4.0, 11.0, 11.0);
            paint_program(canvas, view, &window.program().key, &window.title, (icon.center(), 11.0), look);
            let title = Rect::new(icon.right() + 4.0, frame.y + 2.0, frame.w - 24.0, 15.0);
            let mut style = tsuta_ui::canvas::Style { size: 9.0, ..pen::small(view) };
            let mut name = window.title.as_str();
            // A short filename can fit on a miniature title bar without its extension.
            if !words::is_korean()
                && canvas.width(name, style) > title.w
                && let Some((stem, extension)) = name.rsplit_once('.')
                && !stem.is_empty()
                && extension.len() <= 5
            {
                let smaller = tsuta_ui::canvas::Style { size: 8.0, ..style };
                if canvas.width(stem, smaller) <= title.w {
                    name = stem;
                    style = smaller;
                }
            }
            canvas.text(name, title, style, look.ink);
        }
    });
}
