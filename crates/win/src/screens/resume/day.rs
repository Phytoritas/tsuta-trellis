//! 오늘의 덩굴. The day from left to right, with a lane for every piece of work and a vine that goes from one to the next.
//! A handle moves through the day, and below it stands what was open then.

use super::desks::icon_of;
use super::faces::{self, Face, Kind};
use super::layout::*;
use super::mini::scene_of;
use super::phrases as say;
use super::pictures::{Shape, Sight, Size, Subject};
use super::{Common, Grid, Half, Look, Place, Spot, centred};
use crate::panel::*;
use crate::parts::sign;
use crate::scenery::Scene;
use crate::screens::Screen;
use crate::state::{Command, DayView, Part, State, Used, What, Work};
use crate::{when, words};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tsuta_index::{Date, Moment};
use tsuta_shell::windows::{Start, Target};
use tsuta_shell::workspace::desks::Desk;
use tsuta_ui::canvas::{Align, Canvas, Shade};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::outline::Stem;

/// Shorter breaks are bridged by the vine, longer ones by dots. In hours.
const SHORT: f32 = 0.11;
/// The layer of the label, wide enough for every time.
const LABEL: f32 = 190.0;
/// So many things are opened at once, more would be in the way.
const MOST: usize = 6;

pub fn pane(grid: Grid) -> Rect {
    grid.area(PANE)
}

/// Places that were found by [Half::arrange].
#[derive(Default)]
struct Plan {
    first: f32,
    hour: f32,
    /// From lane to lane, and the height of one.
    step: f32,
    tall: f32,
    works: Vec<Rect>,
    /// Photos below every piece of work, as numbers of what was used.
    leaves: Vec<Vec<(usize, Rect)>>,
    off: bool,
}

impl Plan {
    fn x(&self, hour: f32) -> f32 {
        TRACK.x + (hour - self.first) * self.hour
    }

    fn y(&self, lane: usize) -> f32 {
        TRACK.y + lane as f32 * self.step
    }
}

#[derive(Default)]
pub struct Day {
    /// The place of the handle in minutes since midnight.
    at: Option<u16>,
    date: Option<Date>,
    view: Arc<DayView>,
    /// Asks before a day is forgotten.
    asks: bool,
    push: f32,
    plan: Plan,
    /// Where in the handle the pointer holds it.
    hold: f32,
    line: Option<Layer>,
    label: Option<(Layer, u16)>,
    /// The time in large letters, with the minute it shows.
    clock: Option<(Layer, u16)>,
    /// Whether the day is recorded, and the days there are, as they were painted.
    known: (bool, usize),
    /// The picture, the piece of work it shows and its version.
    snap: Option<(Layer, usize, usize)>,
    old: Vec<(Layer, Instant)>,
}

fn at_pane(area: Rect) -> Rect {
    area.moved(PANE.x, PANE.y)
}

fn minutes(hour: f32) -> u16 {
    (hour * 60.0).round().clamp(0.0, 1439.0) as u16
}

/// Whether days are recorded, and how many there are.
fn known(state: &State) -> (bool, usize) {
    (state.day.recording, state.day.days.len())
}

fn length(work: &Work) -> f32 {
    (work.to - work.from).max(0.0)
}

fn is_photo(used: &Used) -> bool {
    let ending = used.path.as_deref().and_then(|path| path.extension());
    ending.is_some_and(|ending| faces::kind_of_file(&ending.to_string_lossy().to_lowercase()) == Kind::Photo)
}

impl Day {
    /// The piece of work at the handle.
    fn work(&self) -> Option<usize> {
        let at = f32::from(self.at?) / 60.0;
        // Half a minute is lost by rounding.
        self.view.works.iter().rposition(|work| (work.from - 0.009..=work.to + 0.009).contains(&at))
    }

    fn ends(&self) -> Option<(u16, u16)> {
        let last = self.view.works.iter().map(|work| work.to).fold(0.0, f32::max);
        Some((minutes(self.view.works.first()?.from), minutes(last)))
    }

    /// Takes over the day of the state. Returns whether it is another one than before.
    fn take(&mut self, common: &mut Common, state: &State) -> bool {
        let same_day = self.date == state.day.date;
        if same_day && self.view == state.day.view {
            return false;
        }
        common.pictures.forget(|subject| matches!(subject, Subject::Work(_) | Subject::Leaves));
        (self.date, self.view) = (state.day.date, state.day.view.clone());
        if !same_day {
            (self.at, self.asks, self.push) = (None, false, 0.0);
        }
        // It begins where somebody left off.
        self.at = self.ends().map(|(from, to)| self.at.unwrap_or(to).clamp(from, to));
        true
    }

    fn go(&mut self, minute: i32, common: &mut Common, cx: &mut Cx) {
        let Some((from, to)) = self.ends() else { return };
        let minute = minute.clamp(from.into(), to.into()) as u16;
        if self.at == Some(minute) {
            return;
        }
        let grid = common.grid;
        let (before, covered) = (self.work(), self.covered());
        self.at = Some(minute);
        let now = self.work();
        self.show_handle(common, cx);
        // Nothing else moved, so the other places stay.
        let places = common.places.iter_mut().filter(|place| place.spot == Spot::Handle);
        places.zip(self.handle(grid)).for_each(|(place, new)| *place = new);
        if covered != self.covered() {
            let hours = Rect::new(TRACK.x - 40.0, HOURS, TRACK.w + 80.0, HOUR_TEXT * 1.45);
            cx.orders.repaint_area(grid.area(at_pane(hours)));
        }
        if before == now {
            return;
        }
        self.push = 0.0;
        for work in [before, now].into_iter().flatten() {
            if let Some(area) = self.plan.works.get(work) {
                cx.orders.repaint_area(grid.area(at_pane(area.inset(-2.0, -2.0))));
            }
        }
        cx.orders.repaint_area(grid.area(at_pane(THEN.inset(-12.0, -12.0))));
        self.ask(common, cx.state);
        self.show_snap(common, cx);
    }

    /// Where the handle can be taken, at its grip, its label and its line.
    fn handle(&self, grid: Grid) -> Vec<Place> {
        let (Some(at), Some((from, to))) = (self.at, self.ends()) else { return Vec::new() };
        let x = self.plan.x(f32::from(at) / 60.0);
        let role = Role::Slider(f32::from(at.saturating_sub(from)) / f32::from((to - from).max(1)));
        let name = format!("{}, {}", say::handle(), words::clock_words(at));
        let label = Rect::new(x - 58.0, HANDLE.0 - HANDLE_LABEL + 1.0, 116.0, HANDLE_LABEL);
        let line = Rect::new(x - 5.0, HANDLE.0, 10.0, HANDLE.1);
        let place = |(area, name): (Rect, String)| {
            let (area, radius) = (grid.area(at_pane(area)), grid.long(HANDLE_RADIUS));
            Place { spot: Spot::Handle, area, radius, name, role: role.clone() }
        };
        [(grip_at(x).inset(-1.0, -1.0), name), (label, String::new()), (line, String::new())].map(place).into()
    }

    /// The hour whose number would stand behind the handle.
    fn covered(&self) -> Option<i32> {
        let at = f32::from(self.at?) / 60.0;
        let near = at.round();
        ((near - at).abs() * self.plan.hour < HOUR_TEXT * 2.5).then_some(near as i32)
    }

    fn ask(&mut self, common: &mut Common, state: &State) {
        let view = self.view.clone();
        common.pictures.know(Subject::Leaves, || {
            let mut faces: Vec<Face> = Vec::new();
            for used in view.works.iter().flat_map(|work| &work.used).filter(|used| is_photo(used)) {
                if !faces.iter().any(|known| known.path == used.path) {
                    faces.push(Face::of_used(used));
                }
            }
            Sight::new(faces, Vec::new(), Vec::new(), Scene::Hill, state.now)
        });
        let Some(index) = self.work() else { return };
        let (Some(work), Some(date)) = (view.works.get(index), self.date) else { return };
        let subject = Subject::Work(index);
        common.pictures.keep_large(subject);
        common.pictures.want(subject, Size::Snap, || {
            let mut faces: Vec<Face> = work.used.iter().map(Face::of_used).collect();
            faces.iter_mut().for_each(|face| face.icon = state.icon(&face.app).cloned());
            let then = Moment { date, minute: minutes((work.from + work.to) / 2.0) };
            let scene = match (date == state.now.date, state.dark) {
                (false, _) => scene_of(date),
                (true, true) => Scene::Crossing,
                (true, false) => Scene::Hill,
            };
            let boards = vec![faces::Board { size: (1600.0, 900.0), area: Rect::new(0.0, 0.0, 1600.0, 900.0) }];
            // Photos were mostly seen within something else.
            let shown = faces.iter().take_while(|face| face.kind != Kind::Photo).count().max(1).min(faces.len());
            let drawn = faces::scattered(&mut faces[..shown], 2);
            Sight::new(faces, drawn, boards, scene, then)
        });
    }

    // Layers.

    fn show_handle(&mut self, common: &Common, cx: &mut Cx) {
        let grid = common.grid;
        let is_away = self.work().is_none();
        let (Some(line), Some((label, painted)), Some((clock, written))) = (&self.line, &mut self.label, &mut self.clock) else {
            return;
        };
        let Some(at) = self.at.filter(|_| !self.plan.off) else {
            return [line, label, clock].into_iter().for_each(|layer| layer.fade_to(0.0, Motion::AT_ONCE));
        };
        let place = grid.point(PANE.x + self.plan.x(f32::from(at) / 60.0), PANE.y + HANDLE.0);
        let scale = cx.scale;
        let snap = |value: f32| (value * scale).round() / scale;
        let (left, width) = (snap(place.x), grid.long(LABEL));
        line.move_to(Point { x: left - grid.long(20.0), y: snap(place.y) }, Motion::AT_ONCE);
        line.fade_to(1.0, Motion::AT_ONCE);
        label.move_to(Point { x: snap(left - width / 2.0), y: snap(place.y - grid.long(HANDLE_LABEL - 1.0)) }, Motion::AT_ONCE);
        label.fade_to(1.0, Motion::AT_ONCE);
        if *painted != at {
            *painted = at;
            let (words, desk) = (words::clock_words(at), cx.desk);
            let on = if desk.theme.dark { desk.on_mark } else { desk.chosen_ink };
            cx.stage.paint_again(label, cx.canvas, |canvas| {
                let style = grid.bold(HANDLE_TEXT);
                let wide = canvas.width(&words, style) + grid.long(HANDLE_SIDE * 2.0);
                let area = Rect::new((width - wide) / 2.0, 0.0, wide, grid.long(HANDLE_LABEL));
                canvas.round(area, grid.long(HANDLE_RADIUS), desk.ink);
                canvas.text(&words, area, centred(style), on);
            });
        }
        let corner = grid.point(PANE.x + if is_away { DAY_EDGE } else { TEXTS }, PANE.y + THEN.y + 3.0);
        clock.move_to(Point { x: snap(corner.x), y: snap(corner.y) }, Motion::AT_ONCE);
        clock.fade_to(1.0, Motion::AT_ONCE);
        if *written != at {
            *written = at;
            let (words, ink) = (words::clock_words(at), cx.desk.ink);
            cx.stage.paint_again(clock, cx.canvas, |canvas| {
                let area = Rect::new(0.0, 0.0, grid.long(THEN_WORDS), grid.long(THEN_TIME_HEIGHT));
                canvas.text(&words, area, grid.heading(THEN_TIME_TEXT).tracked(-0.05), ink);
            });
        }
    }

    fn show_snap(&mut self, common: &mut Common, cx: &mut Cx) {
        let work = self.work();
        let drawn = work.and_then(|work| Some((work, common.pictures.ready(Subject::Work(work), Size::Snap)?)));
        let shown = self.snap.as_ref().map(|(_, work, version)| (*work, *version));
        if shown.is_some() && shown == drawn.map(|(work, drawn)| (work, drawn.version)) {
            return;
        }
        if drawn.is_none() && shown.map(|shown| shown.0) == work {
            return;
        }
        if let Some((before, ..)) = self.snap.take() {
            // A new one comes over the old one. Without a new one the old one goes.
            let time = if drawn.is_some() { 140 } else { 90 };
            if drawn.is_none() {
                before.fade_to(0.0, Motion::new(time, Curve::EVEN));
            }
            let until = cx.now + Duration::from_millis(time + 20);
            self.old.push((before, until));
            cx.orders.wake_at(until);
        }
        let Some((work, drawn)) = drawn else { return };
        let grid = common.grid;
        let group = cx.stage.group();
        for piece in &drawn.pieces {
            let layer = cx.stage.photo(&piece.picture, piece.area.w, piece.area.h);
            layer.move_to(Point { x: piece.area.x, y: piece.area.y }, Motion::AT_ONCE);
            group.add(&layer);
        }
        group.move_to(grid.point(PANE.x + THEN.x, PANE.y + THEN.y), Motion::AT_ONCE);
        group.fade_to(0.0, Motion::AT_ONCE);
        group.fade_to(1.0, Motion::new(130, Curve::EVEN));
        common.add_over(&group);
        self.snap = Some((group, work, drawn.version));
    }

    // What the buttons do.

    fn used(&self) -> &[Used] {
        self.work().map_or(&[], |work| &self.view.works[work].used)
    }

    /// Those in the list, as numbers of what was used.
    fn rows(&self) -> Vec<usize> {
        self.used().iter().enumerate().filter(|(_, used)| used.minutes > 0).map(|(index, _)| index).collect()
    }

    fn paths(&self) -> Vec<PathBuf> {
        let used = self.used();
        self.rows().into_iter().filter_map(|index| used[index].path.clone()).take(MOST).collect()
    }

    /// A desk that was put away during this piece of work, which knows more than the day does.
    fn put_away<'a>(&self, state: &'a State) -> Option<&'a Desk> {
        let (work, date) = (self.view.works.get(self.work()?)?, self.date?);
        let fits = |desk: &&Desk| {
            let then = when::moment((desk.id / 1000) as i64);
            let hour = f32::from(then.minute) / 60.0;
            then.date == date && (work.from..=work.to + 0.1).contains(&hour)
        };
        state.desks.iter().find(fits)
    }

    fn open_files(&self, cx: &mut Cx) {
        // The one that was used most comes last and stays in front.
        for path in self.paths().into_iter().rev() {
            cx.send(Command::OpenFile(path));
        }
        cx.orders.close();
    }

    fn go_back(&self, cx: &mut Cx) {
        if let Some(desk) = self.put_away(cx.state) {
            cx.send(Command::LayOut(desk.id, (0..desk.windows.len()).collect()));
            return cx.orders.close();
        }
        let used = self.used();
        for index in self.rows().into_iter().take(MOST).rev() {
            open(&used[index], cx);
        }
        cx.orders.close();
    }

    fn other_day(&self, state: &State, later: bool) -> Option<Date> {
        let shown = self.date.unwrap_or(state.now.date);
        // Today can always be seen, even before its first line is written.
        let days = state.day.days.iter().copied().chain([state.now.date]);
        if later { days.filter(|day| *day > shown).min() } else { days.filter(|day| *day < shown).max() }
    }

    fn show_day(&mut self, date: Option<Date>, cx: &mut Cx) {
        if let Some(date) = date {
            self.asks = false;
            cx.send(Command::ShowDay(date));
        }
    }

    fn is_off(&self, state: &State) -> bool {
        !state.day.recording && self.view.works.is_empty() && state.day.days.is_empty()
    }

    // Painting.

    fn paint_head(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk, state) = (common.grid, view.desk, view.state);
        let line = |x: f32, y: f32, w: f32, h: f32| grid.area(at_pane(Rect::new(x, y, w, h)));
        let today = state.now.date;
        let small = grid.bold(SMALL.text);
        let ask = grid.medium(DAY_KEEPS_TEXT);
        let asking = canvas.width(say::forget_ask(), ask) + 4.0;
        let top = grid.point(0.0, PANE.y + DAY_HEAD + SMALL.height + 8.0).y;
        let left = common.places.iter().filter(|place| place.area.y < top).map(|place| place.area.x);
        let left = left.fold(line(RIGHT, 0.0, 0.0, 0.0).x, f32::min) - if self.asks { asking + grid.long(HEAD_GAP) } else { 0.0 };
        let mut used: Vec<usize> = self.view.works.iter().map(|work| work.lane).collect();
        used.sort_unstable();
        used.dedup();
        let title = say::title_of_day(self.date.unwrap_or(today), today, used.len());
        let place = line(DAY_EDGE, DAY_HEAD, RIGHT, DAY_TITLE_HEIGHT);
        canvas.text(
            &title,
            Rect { w: place.w.min(left - place.x - grid.long(20.0)), ..place },
            grid.heading(DAY_TITLE_TEXT),
            desk.ink,
        );
        let words = if self.view.works.is_empty() {
            let is_today = self.date.is_none_or(|date| date == today);
            if is_today { say::begins() } else { say::nothing_then() }.to_owned()
        } else {
            let minutes: f32 = self.view.works.iter().map(|work| length(work) * 60.0).sum();
            let moves = self.view.works.windows(2).filter(|pair| pair[0].lane != pair[1].lane).count();
            say::length_of_day(minutes.round() as u32, moves)
        };
        canvas.text(
            &words,
            line(DAY_EDGE, DAY_HEAD + DAY_TITLE_HEIGHT + 3.0, 700.0, DAY_LENGTH_TEXT * 1.45),
            grid.text(DAY_LENGTH_TEXT),
            desk.ink_soft,
        );

        common.button(canvas, Spot::Desks, say::desks(), Look::new(small).with(Icon::Desktops, SMALL_ICON), view);
        if let Some(day) = self.other_day(state, false) {
            common.button(canvas, Spot::Before, &say::day(day, today), Look::new(small).with(Icon::Left, ARROW_ICON), view);
        }
        if let Some(day) = self.other_day(state, true) {
            let look = Look { behind: true, ..Look::new(small).with(Icon::Right, ARROW_ICON) };
            common.button(canvas, Spot::After, &say::day(day, today), look, view);
        }
        if let Some(place) = common.place(Spot::Record) {
            let part = if state.day.recording { 1.0 } else { 0.0 };
            canvas.switch(place.area.centered(grid.long(SWITCH.0), grid.long(SWITCH.1)), part, desk);
        }
        if self.asks {
            if let Some(place) = common.place(Spot::ForgetYes) {
                let area = Rect::new(place.area.x - asking - grid.long(HEAD_GAP), place.area.y, asking, place.area.h);
                canvas.text(say::forget_ask(), area, ask, desk.ink);
            }
            common.button(canvas, Spot::ForgetYes, say::forget_yes(), Look::main(small), view);
            common.button(canvas, Spot::ForgetNo, say::forget_no(), Look::new(small), view);
        } else if let Some(place) = common.place(Spot::Forget) {
            let hovered = common.hovered == Some(Spot::Forget) || common.focus == Some(Spot::Forget);
            let ink = if hovered { desk.ink } else { desk.ink_soft };
            let area = Rect { w: place.area.w + 2.0, ..place.area };
            canvas.text(self.keeps(state, hovered), area, grid.text(DAY_KEEPS_TEXT).aligned(Align::Right), ink);
        }
    }

    /// The words beside the switch. Under the pointer they become what a press does.
    fn keeps(&self, state: &State, hovered: bool) -> &'static str {
        let other = self.date.is_some_and(|date| date != state.now.date);
        match () {
            _ if (hovered || other) && !self.view.works.is_empty() => say::forget(),
            _ if state.day.recording => say::stays(),
            _ => say::paused(),
        }
    }

    fn paint_lanes(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let plan = &self.plan;
        let area = |area: Rect| grid.area(at_pane(area));
        for (lane, name) in self.view.lanes.iter().enumerate() {
            let y = plan.y(lane);
            canvas.round(area(Rect::new(TRACK.x, y, TRACK.w, plan.tall)), grid.long(WORK_RADIUS), desk.fill.fade(TRACK_GROUND));
            let sum: f32 = self.view.works.iter().filter(|work| work.lane == lane).map(length).sum();
            let time = words::length((sum * 60.0).round() as u32);
            let (first, second) = (LANE_TEXT * 1.45, LANE_LENGTH_TEXT * 1.45);
            let (room, name_style, style) = (NAMES - NAMES_GAP, grid.bold(LANE_TEXT).tracked(-0.03), grid.text(LANE_LENGTH_TEXT));
            if plan.step > first + second + 6.0 {
                let y = y + (plan.tall - first - second) / 2.0;
                canvas.text(name, area(Rect::new(DAY_EDGE, y, room, first)), name_style, desk.ink);
                canvas.text(&time, area(Rect::new(DAY_EDGE, y + first, room, second)), style, desk.ink_soft);
            } else {
                // Close lanes have one line for both.
                let width = grid.width(canvas, &time, style) + 4.0;
                let line = Rect::new(DAY_EDGE, y, room, plan.tall);
                canvas.text(name, area(Rect { w: room - width - 8.0, ..line }), name_style, desk.ink);
                canvas.text(&time, area(Rect { x: line.right() - width, w: width, ..line }), style, desk.ink_soft);
            }
        }
        let covered = self.covered();
        for hour in self.hours().into_iter().filter(|hour| covered != Some(*hour)) {
            let place = area(Rect::new(plan.x(hour as f32) - 40.0, HOURS, 80.0, HOUR_TEXT * 1.45));
            canvas.text(&words::hour(hour as u16), place, centred(grid.text(HOUR_TEXT)), desk.ink_soft);
        }

        // The vine below, the pieces of work above it.
        for index in 1..self.view.works.len() {
            self.paint_vine(common, canvas, view, index - 1);
        }
        let chosen = self.work();
        for (index, place) in plan.works.iter().enumerate() {
            self.paint_work(common, canvas, view, index, *place, chosen == Some(index));
        }
        let sight = common.pictures.sight(Subject::Leaves);
        for (work, leaves) in self.view.works.iter().zip(&plan.leaves) {
            for (used, place) in leaves {
                let path = work.used[*used].path.as_ref();
                let face = sight.and_then(|sight| sight.faces.iter().position(|face| face.path.as_ref() == path));
                let photo = face.and_then(|face| sight?.icon(face, view.state));
                let place = area(*place);
                match photo {
                    Some(photo) => canvas.picture(photo, place, grid.long(LEAF_RADIUS), 1.0),
                    None => canvas.round(place, grid.long(LEAF_RADIUS), desk.fill_strong),
                }
            }
        }
    }

    /// The way from a piece of work to the next one, dotted while nobody was there.
    fn paint_vine(&self, common: &Common, canvas: &mut Canvas, view: &View, index: usize) {
        let (grid, desk, plan) = (common.grid, view.desk, &self.plan);
        let area = |area: Rect| grid.area(at_pane(area));
        let (one, other) = (plan.works[index], plan.works[index + 1]);
        let (from, to) = (one.right(), other.x);
        let level = (one.y - other.y).abs() < 0.5;
        if self.view.works[index + 1].from - self.view.works[index].to < SHORT {
            if level {
                canvas.fill(area(Rect::new(from - 6.0, one.y, to - from + 12.0, plan.tall)), desk.band);
            } else if to > from {
                let reach = 4.0_f32.min(one.w / 2.0).min(other.w / 2.0);
                let end = |x: f32, y: f32| area(Rect::new(x, y, 10.0, plan.tall));
                canvas.stem(end(from - reach - 10.0, one.y), &[end(to + reach, other.y)], vine(grid), desk.band);
            }
            return;
        }
        let middle = plan.tall / 2.0;
        let (mut start, mut end) = (from + STEM_GAP * 0.8, to - STEM_GAP * 0.7);
        if end < start {
            (start, end) = ((from + to) / 2.0, (from + to) / 2.0);
        }
        let point = |x: f32, y: f32| grid.point(PANE.x + x, PANE.y + y + middle);
        let radius = DOTS_RADIUS.min((end - start) / 2.0);
        let (thick, step) = (grid.long(DOTS), grid.long(DOTS_STEP));
        canvas.dotted_stem(point(start, one.y), point(end, other.y), grid.long(radius), thick, step, desk.accent);
        let (style, high) = (grid.medium(AWAY_TEXT), AWAY_TEXT * 1.45);
        let width = grid.width(canvas, say::away(), style);
        let (x, y) = ((start + end) / 2.0, (one.y + other.y) / 2.0 + middle);
        let place = if level {
            Rect::new(x - width / 2.0, y - high - 8.0, width + 4.0, high)
        } else {
            Rect::new(x + 11.5, y - high / 2.0 - 1.0, width + 4.0, high)
        };
        // Nothing is written over a piece of work, nor where it would not fit.
        let is_free = place.right() < TRACK.right() && !plan.works.iter().any(|work| !work.overlap(place).is_empty());
        if is_free && (!level || end - start > width + 16.0) {
            canvas.text(say::away(), area(place), style, desk.ink_soft);
        }
    }

    fn paint_work(&self, common: &Common, canvas: &mut Canvas, view: &View, index: usize, place: Rect, on: bool) {
        let (grid, desk, work) = (common.grid, view.desk, &self.view.works[index]);
        let area = grid.area(at_pane(place));
        let (ground, ink) = match (on, desk.theme.dark) {
            (true, true) => (desk.accent, desk.on_mark),
            (true, false) => (desk.chosen, desk.chosen_ink),
            _ => (desk.band, desk.ink),
        };
        let hovered = common.hovered == Some(Spot::Work(index)) && !on;
        let radius = grid.long(WORK_RADIUS).min(area.w / 2.0).min(area.h / 2.0);
        canvas.round(area, radius, if hovered { ground.mix(desk.accent, 0.16) } else { ground });
        if place.w < WORK_ICON_ALONE {
            return;
        }
        let side = WORK_ICON.min(place.h - 8.0);
        let left = if place.w > WORK_WORDS { WORK_SIDE } else { (place.w - side) / 2.0 };
        let icon = grid.area(at_pane(Rect::new(place.x + left, place.center().y - side / 2.0, side, side)));
        let is_folder = work.app.ends_with("tsuta-trellis.exe") || work.app.ends_with("explorer.exe");
        match view.state.icon(&work.app) {
            _ if is_folder => canvas.emblem(Emblem::Folder(Tone::Jade), icon.inset(-0.5, -0.5), 1.0),
            Some(picture) => canvas.picture(picture, icon, 0.0, 1.0),
            None => sign(canvas, Icon::Program, icon.inset(1.0, 1.0), ink),
        }
        if place.w > WORK_WORDS {
            let before = WORK_SIDE + side + ICON_GAP;
            let words = Rect::new(place.x + before, place.y, place.w - before - 6.0, place.h);
            canvas.text(&work.label, grid.area(at_pane(words)), grid.bold(WORK_TEXT), ink);
        }
    }

    fn paint_then(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let area = |area: Rect| grid.area(at_pane(area));
        if self.at.is_none() {
            return;
        }
        // The time above it is a layer.
        let work = self.work();
        let left = if work.is_some() { TEXTS } else { DAY_EDGE };
        let style = grid.text(THEN_TEXT).tracked(-0.025);
        let Some(work) = work else {
            canvas.text(say::away_long(), area(Rect::new(left, SENTENCE, THEN_WORDS, THEN_TEXT * 1.45)), style, desk.ink_soft);
            return;
        };
        let snap = area(Rect::new(THEN.x, THEN.y, SNAP_WIDTH, THEN.h));
        let radius = grid.long(SNAP_RADIUS);
        let color = Color::rgb(0x08281C).alpha(0.6);
        canvas.shade(snap, radius, Shade { down: grid.long(16.0), blur: grid.long(34.0), grow: grid.long(-14.0), color });
        canvas.round(snap.inset(-LINE, -LINE), radius + LINE, desk.rim);
        canvas.round(snap, radius, desk.sheet.mix(desk.ink, 0.06));

        canvas.text(
            &self.view.works[work].sentence,
            area(Rect::new(left, SENTENCE, THEN_WORDS, THEN_TEXT * 1.45)),
            style,
            desk.ink_soft,
        );
        let style = grid.bold(USUAL.text);
        common.button(canvas, Spot::GoBack, say::go_back(), Look::main(style), view);
        common.button(canvas, Spot::FilesOnly, say::files_only(), Look::new(style), view);

        let whole = self.rows().len() as f32 * FILE;
        let draw = |canvas: &mut Canvas| self.paint_files(common, canvas, view, work);
        if whole > FILES.h {
            let (above, below) = ((self.push / 2.0).min(SOFT_END), ((whole - FILES.h - self.push) / 2.0).clamp(0.0, SOFT_END));
            canvas.soft_ends(area(FILES.inset(-12.0, 0.0)), grid.long(above), grid.long(below), draw);
        } else {
            draw(canvas);
        }
    }

    fn paint_files(&self, common: &Common, canvas: &mut Canvas, view: &View, work: usize) {
        let (grid, desk) = (common.grid, view.desk);
        let area = |area: Rect| grid.area(at_pane(area));
        let (rows, used) = (self.rows(), self.used());
        let sight = common.pictures.sight(Subject::Work(work));
        let most = used.iter().map(|used| used.minutes).max().unwrap_or(0).max(80) as f32;
        for (row, index) in rows.iter().enumerate() {
            let (one, y) = (&used[*index], FILES.y + row as f32 * FILE - self.push);
            if y + FILE < FILES.y || y > FILES.bottom() {
                continue;
            }
            if common.hovered == Some(Spot::Used(row)) {
                canvas.round(
                    area(Rect::new(FILES.x - 10.0, y + 2.0, FILES.w + 20.0, FILE - 5.0)),
                    grid.long(ROW_RADIUS),
                    desk.fill,
                );
            }
            if row + 1 < rows.len() {
                let line = area(Rect::new(FILES.x, y + FILE - 1.0, FILES.w, 1.0));
                canvas.fill(Rect { y: canvas.snap(line.y), h: 1.0f32.max(1.0 / canvas.scale()), ..line }, desk.line);
            }
            let face = sight.and_then(|sight| sight.faces.get(*index));
            let photo = sight.and_then(|sight| sight.icon(*index, view.state));
            let side = if photo.is_some() && is_photo(one) { FILE_ICON + 2.0 } else { FILE_ICON };
            let middle = y + FILE / 2.0;
            icon_of(canvas, face, photo, area(Rect::new(FILES.x, middle - side / 2.0, side, side)), view);
            let is_missing = sight.is_some_and(|sight| sight.is_missing(*index));
            let bar =
                Rect::new(FILES.right() - FILE_TIME - FILE_GAP - FILE_BAR.0, middle - FILE_BAR.1 / 2.0, FILE_BAR.0, FILE_BAR.1);
            let left = FILES.x + side + FILE_GAP;
            let words = Rect::new(left, y, bar.x - FILE_GAP - left, FILE - 1.0);
            canvas.text(&one.name, area(words), grid.text(FILE_TEXT), if is_missing { desk.ink_faint } else { desk.ink });
            canvas.round(area(bar), grid.long(FILE_BAR.1 / 2.0), desk.fill_strong);
            let part = (one.minutes as f32 / most).clamp(0.05, 1.0);
            canvas.round(area(Rect { w: bar.w * part, ..bar }), grid.long(FILE_BAR.1 / 2.0), desk.accent);
            let time = area(Rect::new(FILES.right() - FILE_TIME, y, FILE_TIME, FILE - 1.0));
            canvas.text(&words::length(one.minutes), time, grid.text(FILE_TIME_TEXT).aligned(Align::Right), desk.ink_soft);
        }
    }

    fn hours(&self) -> Vec<i32> {
        let plan = &self.plan;
        let step = [1, 2, 3, 4].into_iter().find(|step| *step as f32 * plan.hour >= HOUR_TEXT * 4.1).unwrap_or(6);
        let last = plan.first + TRACK.w / plan.hour.max(1.0);
        let is_seen = |hour: &i32| hour % step == 0 && plan.x(*hour as f32) <= TRACK.right() + 1.0;
        (plan.first as i32..=last as i32).filter(is_seen).collect()
    }

    /// What it would be good for, as long as nothing is recorded.
    fn paint_off(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let area = |area: Rect| grid.area(at_pane(area));
        // A vine that has not grown yet, from, to and lane.
        const LEAVES: [(f32, f32, usize); 6] =
            [(30.0, 188.0, 0), (208.0, 324.0, 1), (344.0, 538.0, 0), (558.0, 698.0, 2), (718.0, 898.0, 1), (918.0, 1160.0, 0)];
        let part = OFF_VINE.w / 1216.0;
        let place = |(from, to, lane): (f32, f32, usize)| {
            let y = OFF_VINE.y + 4.0 + lane as f32 * OFF_LANE;
            Rect::new(OFF_VINE.x + from * part, y, (to - from) * part, WORK)
        };
        canvas.faded(area(OFF_VINE), if desk.theme.dark { 0.62 } else { 0.7 }, |canvas| {
            for lane in 0..3 {
                canvas.round(
                    area(Rect { x: OFF_VINE.x, w: OFF_VINE.w, ..place((0.0, 0.0, lane)) }),
                    grid.long(WORK_RADIUS),
                    desk.fill.fade(TRACK_GROUND),
                );
            }
            for pair in LEAVES.windows(2) {
                let (one, other) = (place(pair[0]), place(pair[1]));
                let end = |x: f32, y: f32| area(Rect::new(x, y, 10.0, WORK));
                canvas.stem(end(one.right() - 14.0, one.y), &[end(other.x + 4.0, other.y)], vine(grid), desk.band);
            }
            for leaf in LEAVES {
                canvas.round(area(place(leaf)), grid.long(WORK_RADIUS), desk.band);
            }
        });
        canvas.text(say::off(), area(OFF_TITLE), centred(grid.heading(OFF_TITLE_TEXT)), desk.ink);
        for (line, words) in [say::off_keeps(), say::off_stays()].into_iter().enumerate() {
            let place = area(Rect { y: OFF_WORDS.y + line as f32 * OFF_LINE, h: OFF_LINE, ..OFF_WORDS });
            canvas.text(words, place, centred(grid.text(OFF_TEXT)), desk.ink_soft);
        }
        common.button(canvas, Spot::TurnOn, say::turn_on(), Look::main(grid.bold(LARGE.text)), view);
        common.button(canvas, Spot::Desks, say::desks(), Look::new(grid.bold(SMALL.text)).with(Icon::Desktops, SMALL_ICON), view);
    }

    fn arrange_again(&mut self, common: &mut Common, cx: &mut Cx) {
        common.places.clear();
        self.arrange(common, cx.canvas, &cx.view);
    }

    fn arrange_works(&mut self, state: &State) {
        // As many hours as the day has, but never only a few.
        let first = self.view.works.first().map_or(f32::from(state.now.minute / 60), |work| work.from.floor());
        let end = self.view.works.iter().map(|work| work.to).fold(first, f32::max);
        let mut plan = Plan { first, hour: TRACK.w / (end - first + 0.13).max(4.0), ..Plan::default() };
        (plan.step, plan.tall) = match self.view.lanes.len() {
            0..=3 => (LANE, WORK),
            lanes => {
                let step = LANES_ROOM / lanes as f32;
                (step, (WORK * if lanes == 4 { 0.85 } else { 0.75 }).min(step - 4.0))
            }
        };
        for work in &self.view.works {
            let (from, to) = (plan.x(work.from), plan.x(work.to));
            let gap = STEM_GAP.min((to - from) / 5.0);
            plan.works.push(Rect::new(from + gap, plan.y(work.lane), (to - from - gap * 2.0).max(6.0), plan.tall));
        }
        // Close lanes have no room for photos.
        let tall = (plan.step - plan.tall - LEAF_ABOVE - 4.0).min(LEAF);
        let (wide, below) = (tall * 1.5, if tall < LEAF { LEAF_ABOVE * 0.7 } else { LEAF_ABOVE });
        for (index, work) in self.view.works.iter().enumerate() {
            let own = plan.works[index];
            let next = self.view.works.iter().zip(&plan.works).skip(index + 1).find(|(other, _)| other.lane == work.lane);
            let end = next.map_or(TRACK.right(), |(_, area)| area.x - 6.0);
            let leaf = |(count, used): (usize, usize)| {
                let area = Rect::new(own.x + 3.0 + count as f32 * (wide + LEAF_GAP), own.bottom() + below, wide, tall);
                (tall >= 12.0 && area.right() <= end).then_some((used, area))
            };
            let photos = work.used.iter().enumerate().filter(|(_, used)| is_photo(used)).map(|(used, _)| used);
            plan.leaves.push(photos.take(if own.w > 78.0 { 3 } else { 1 }).enumerate().filter_map(leaf).collect());
        }
        self.plan = plan;
    }
}

/// The grip at the lower end of the handle.
fn grip_at(x: f32) -> Rect {
    let (width, height) = HANDLE_GRIP;
    Rect::new(x - width / 2.0, HANDLE.0 + HANDLE.1 - height * 0.54, width, height)
}

fn vine(grid: Grid) -> Stem {
    Stem { width: grid.long(STEM), radius: grid.long(STEM_RADIUS), flare: 0.0, lane: None, upright: false }
}

/// Opens what was used, in the way that brings back most.
fn open(used: &Used, cx: &mut Cx) {
    if let Some(path) = &used.path {
        return cx.send(Command::OpenFile(path.clone()));
    }
    let app = cx.state.app(&used.app);
    let same = app.and_then(|app| app.windows.iter().find(|window| window.title.contains(&used.name)).or(app.windows.first()));
    if let Some(window) = same {
        return cx.send(Command::Bring(window.id));
    }
    if app.is_some() {
        return cx.send(Command::NewWindow(used.app.clone()));
    }
    let path = PathBuf::from(&used.app);
    let target = if path.is_absolute() { Target::File(path) } else { Target::App(used.app.clone()) };
    cx.send(Command::Start(Start::from(target)));
}

impl Half for Day {
    fn layers(&mut self, common: &mut Common, cx: &mut Cx) {
        let (grid, desk) = (common.grid, cx.desk);
        self.old.clear();
        self.snap = None;
        common.pictures.shape(Size::Snap, Shape { width: grid.long(SNAP_WIDTH), radius: grid.long(SNAP_RADIUS), apart: false });
        let on = if desk.theme.dark { desk.on_mark } else { desk.chosen_ink };
        let line = cx.stage.painted(cx.canvas, grid.long(40.0), grid.long(HANDLE.1 + HANDLE_GRIP.1), |canvas| {
            let middle = grid.long(20.0);
            canvas.fill(Rect::new(middle - HANDLE_LINE / 2.0, 0.0, HANDLE_LINE, grid.long(HANDLE.1)), desk.ink);
            let (width, height) = (grid.long(HANDLE_GRIP.0), grid.long(HANDLE_GRIP.1));
            let grip = Rect::new(middle - width / 2.0, grid.long(HANDLE.1) - height * 0.54, width, height);
            canvas.round(grip, grid.long(HANDLE_RADIUS), desk.ink);
            sign(canvas, Icon::Grip, grip.centered(grid.long(HANDLE_GRIP.1 * 0.58), grid.long(HANDLE_GRIP.1 * 0.58)), on);
        });
        let label = cx.stage.painted(cx.canvas, grid.long(LABEL), grid.long(HANDLE_LABEL), |_| {});
        common.add_over(&line);
        common.add_over(&label);
        let clock = cx.stage.painted(cx.canvas, grid.long(THEN_WORDS), grid.long(THEN_TIME_HEIGHT), |_| {});
        common.add_over(&clock);
        (self.line, self.label, self.clock) = (Some(line), Some((label, u16::MAX)), Some((clock, u16::MAX)));
        self.show_handle(common, cx);
        self.ask(common, cx.state);
    }

    fn opened(&mut self, common: &mut Common, cx: &mut Cx) {
        self.asks = false;
        cx.send(Command::ShowDay(cx.state.now.date));
        self.arrange_again(common, cx);
        self.ask(common, cx.state);
        self.show_snap(common, cx);
        self.show_handle(common, cx);
    }

    fn far(&self) -> Vec<Spot> {
        // Photos can be reached at the piece of work that is chosen.
        let chosen = self.work();
        let photos = self.plan.leaves.iter().enumerate().filter(|(work, _)| Some(*work) != chosen);
        photos.flat_map(|(work, leaves)| leaves.iter().map(move |(used, _)| Spot::Leaf(work, *used))).collect()
    }

    fn arrange(&mut self, common: &mut Common, canvas: &mut Canvas, view: &View) {
        self.take(common, view.state);
        self.known = known(view.state);
        let (grid, state) = (common.grid, view.state);
        let place = |area: Rect| grid.area(at_pane(area));
        let small = grid.bold(SMALL.text);
        let width = grid.width(canvas, say::desks(), small) + SMALL.side * 2.0 + SMALL_ICON + ICON_GAP;
        let mut x = RIGHT - width;
        common.put(
            Spot::Desks,
            place(Rect::new(x, DAY_HEAD, width, SMALL.height)),
            grid.long(SMALL.radius),
            say::desks(),
            Role::Button,
        );
        if self.is_off(state) {
            let width = grid.width(canvas, say::turn_on(), grid.bold(LARGE.text)) + LARGE.side * 2.0;
            let area = Rect::new((DAY_EDGE + RIGHT - width) / 2.0, OFF_BUTTON, width, LARGE.height);
            common.put(Spot::TurnOn, place(area), grid.long(LARGE.radius), say::turn_on(), Role::Button);
            let words = format!("{} {}", say::off_keeps(), say::off_stays());
            common.put(Spot::Record, place(OFF_WORDS), 0.0, words, Role::Text);
            self.plan = Plan { off: true, ..Plan::default() };
            return;
        }
        for (spot, later) in [(Spot::After, true), (Spot::Before, false)] {
            if let Some(day) = self.other_day(state, later) {
                let words = say::day(day, state.now.date);
                let width = grid.width(canvas, &words, small) + SMALL.side * 2.0 + ARROW_ICON + ICON_GAP;
                x -= width + HEAD_GAP;
                common.put(
                    spot,
                    place(Rect::new(x, DAY_HEAD, width, SMALL.height)),
                    grid.long(SMALL.radius),
                    words,
                    Role::Button,
                );
            }
        }
        x -= HEAD_GAP * 2.0 + SWITCH.0;
        let role = Role::Switch(state.day.recording);
        common.put(
            Spot::Record,
            place(Rect::new(x - 5.0, DAY_HEAD, SWITCH.0 + 10.0, SMALL.height)),
            grid.long(SMALL.radius),
            say::record(),
            role,
        );
        x -= HEAD_GAP;
        if self.asks {
            for (spot, words) in [(Spot::ForgetNo, say::forget_no()), (Spot::ForgetYes, say::forget_yes())] {
                let width = grid.width(canvas, words, small) + SMALL.side * 2.0;
                x -= width;
                common.put(
                    spot,
                    place(Rect::new(x, DAY_HEAD, width, SMALL.height)),
                    grid.long(SMALL.radius),
                    words,
                    Role::Button,
                );
                x -= ICON_GAP;
            }
        } else {
            let style = grid.text(DAY_KEEPS_TEXT);
            let width =
                grid.width(canvas, self.keeps(state, false), style).max(grid.width(canvas, self.keeps(state, true), style));
            let (role, words) = match self.view.works.is_empty() {
                true => (Role::Text, self.keeps(state, false)),
                false => (Role::Button, say::forget()),
            };
            common.put(
                Spot::Forget,
                place(Rect::new(x - width, DAY_HEAD, width, SMALL.height)),
                grid.long(SMALL.radius),
                words,
                role,
            );
        }

        self.arrange_works(state);
        common.places.extend(self.handle(grid));
        let chosen = self.work();
        for (index, (work, area)) in self.view.works.iter().zip(&self.plan.works).enumerate() {
            let times = format!("{} – {}", words::clock_words(minutes(work.from)), words::clock_words(minutes(work.to)));
            let name = format!("{}, {times}", work.sentence);
            common.put(Spot::Work(index), place(*area), grid.long(WORK_RADIUS), name, Role::Entry(chosen == Some(index)));
            for (used, area) in &self.plan.leaves[index] {
                common.put(
                    Spot::Leaf(index, *used),
                    place(*area),
                    grid.long(LEAF_RADIUS),
                    work.used[*used].name.clone(),
                    Role::Button,
                );
            }
        }
        if chosen.is_none() {
            return;
        }
        let style = grid.bold(USUAL.text);
        let mut x = TEXTS;
        let has_files = !self.paths().is_empty();
        for (spot, words) in [(Spot::GoBack, say::go_back()), (Spot::FilesOnly, say::files_only())] {
            if spot == Spot::GoBack || has_files {
                let width = grid.width(canvas, words, style) + USUAL.side * 2.0;
                common.put(
                    spot,
                    place(Rect::new(x, THEN.bottom() - USUAL.height, width, USUAL.height)),
                    grid.long(USUAL.radius),
                    words,
                    Role::Button,
                );
                x += width + USUAL_GAP;
            }
        }
        let rows = self.rows();
        self.push = self.push.clamp(0.0, (rows.len() as f32 * FILE - FILES.h).max(0.0));
        for (row, index) in rows.into_iter().enumerate() {
            let area = Rect::new(FILES.x - 10.0, FILES.y + row as f32 * FILE - self.push, FILES.w + 20.0, FILE);
            let area = area.overlap(FILES.inset(-10.0, 0.0));
            if area.h > 14.0 {
                let one = &self.used()[index];
                let name = format!("{}, {}", one.name, words::length(one.minutes));
                common.put(Spot::Used(row), place(area), grid.long(ROW_RADIUS), name, Role::Button);
            }
        }
    }

    fn paint(&mut self, common: &mut Common, canvas: &mut Canvas, area: Rect, view: &View) {
        let grid = common.grid;
        canvas.pane(pane(grid), view.desk, view.state.ground);
        if self.plan.off {
            return self.paint_off(common, canvas, view);
        }
        let is_near = |part: Rect| !grid.area(at_pane(part)).overlap(area).is_empty();
        if is_near(Rect::new(0.0, 0.0, PANE.w, HOURS - 6.0)) {
            self.paint_head(common, canvas, view);
        }
        if is_near(Rect::new(0.0, HOURS - 6.0, PANE.w, LANES_TOP - HOURS + 6.0 + LANES_ROOM)) {
            self.paint_lanes(common, canvas, view);
        }
        if is_near(THEN.inset(-40.0, -10.0)) {
            self.paint_then(common, canvas, view);
        }
    }

    fn press(&mut self, spot: Spot, common: &mut Common, cx: &mut Cx) {
        match spot {
            Spot::Desks => cx.send(Command::Open(Screen::Resume, Part::Desks)),
            Spot::Record => cx.send(Command::Record(!cx.state.day.recording)),
            Spot::TurnOn => cx.send(Command::Record(true)),
            Spot::Before | Spot::After => {
                let day = self.other_day(cx.state, spot == Spot::After);
                self.show_day(day, cx);
            }
            Spot::Forget | Spot::ForgetNo => {
                self.asks = spot == Spot::Forget && !self.view.works.is_empty();
                cx.orders.repaint();
            }
            Spot::ForgetYes => {
                self.asks = false;
                if let Some(date) = self.date {
                    cx.send(Command::ForgetDay(date));
                }
                cx.orders.repaint();
            }
            Spot::Work(index) => {
                if let Some(work) = self.view.works.get(index) {
                    self.go(i32::from(minutes((work.from + work.to) / 2.0)), common, cx);
                }
            }
            Spot::Leaf(work, used) => {
                if let Some(path) = self.view.works.get(work).and_then(|work| work.used.get(used)?.path.clone()) {
                    cx.send(Command::OpenFile(path));
                    cx.orders.close();
                }
            }
            Spot::Used(row) => {
                if let Some(index) = self.rows().get(row) {
                    open(&self.used()[*index], cx);
                    cx.orders.close();
                }
            }
            Spot::GoBack => self.go_back(cx),
            Spot::FilesOnly => self.open_files(cx),
            _ => {}
        }
    }

    fn grab(&mut self, at: Point, spot: Option<Spot>, common: &mut Common, cx: &mut Cx) -> bool {
        let Some(minute) = self.at else { return false };
        if spot == Some(Spot::Handle) {
            self.hold = at.x - common.grid.point(PANE.x + self.plan.x(f32::from(minute) / 60.0), 0.0).x;
            return true;
        }
        // A press beside the pieces of work brings the handle there.
        let around = common.grid.area(at_pane(Rect::new(
            TRACK.x - 12.0,
            HOURS - 10.0,
            TRACK.w + 24.0,
            LANES_TOP - HOURS + 10.0 + LANES_ROOM,
        )));
        if spot.is_none() && around.contains(at) {
            self.hold = 0.0;
            self.drag(at, common, cx);
            return true;
        }
        false
    }

    fn drag(&mut self, at: Point, common: &mut Common, cx: &mut Cx) {
        let x = (at.x - self.hold - common.grid.point(PANE.x, 0.0).x) / common.grid.part;
        let hour = self.plan.first + (x - TRACK.x) / self.plan.hour;
        cx.orders.cursor(Cursor::Sideways);
        self.go((hour * 60.0).round() as i32, common, cx);
    }

    fn wheel(&mut self, at: Point, by: f32, common: &mut Common, cx: &mut Cx) {
        let list = common.grid.area(at_pane(FILES.inset(-12.0, 0.0)));
        if list.contains(at) {
            let most = (self.rows().len() as f32 * FILE - FILES.h).max(0.0);
            let push = (self.push - by * FILE).clamp(0.0, most);
            if push != self.push {
                self.push = push;
                cx.orders.repaint_area(list);
            }
        } else if let Some(minute) = self.at {
            self.go(i32::from(minute) - (by * 10.0).round() as i32, common, cx);
        }
    }

    fn key(&mut self, key: Key, mods: Mods, common: &mut Common, cx: &mut Cx) -> bool {
        match key {
            Key::Escape if self.asks => {
                self.asks = false;
                cx.orders.repaint();
                return true;
            }
            Key::PageUp | Key::PageDown => {
                let day = self.other_day(cx.state, key == Key::PageDown);
                self.show_day(day, cx);
                return true;
            }
            Key::Delete if !self.view.works.is_empty() => {
                self.asks = true;
                self.arrange_again(common, cx);
                common.focus = Some(Spot::ForgetNo);
                common.show_focus(cx);
                cx.orders.repaint();
                return true;
            }
            _ => {}
        }
        let (Some(at), Some((first, last))) = (self.at, self.ends()) else { return false };
        let minute = i32::from(at);
        let works = &self.view.works;
        let middle = |work: &Work| i32::from(minutes((work.from + work.to) / 2.0));
        let step = if mods.shift { 1 } else { 5 };
        let next = match key {
            Key::Left if mods.ctrl => works.iter().rev().find(|work| i32::from(minutes(work.to)) < minute).map(middle),
            Key::Right if mods.ctrl => works.iter().find(|work| i32::from(minutes(work.from)) > minute).map(middle),
            Key::Left => Some(minute - step),
            Key::Right => Some(minute + step),
            Key::Home => Some(first.into()),
            Key::End => Some(last.into()),
            Key::Enter if common.focus.is_none() && self.work().is_some() => {
                self.go_back(cx);
                return true;
            }
            _ => return false,
        };
        if let Some(next) = next {
            self.go(next, common, cx);
            if common.focus == Some(Spot::Handle) {
                self.arrange_again(common, cx);
                common.show_focus(cx);
            }
        }
        true
    }

    fn changed(&mut self, what: What, common: &mut Common, cx: &mut Cx) {
        if what != What::Day {
            return;
        }
        let other = self.date != cx.state.day.date;
        let is_new = self.take(common, cx.state);
        if !is_new && self.known == known(cx.state) {
            return;
        }
        if is_new {
            // The picture stays until a new one is drawn, but it is not that of this work any more.
            if let Some((.., version)) = &mut self.snap {
                *version = usize::MAX;
            }
        }
        self.arrange_again(common, cx);
        if other {
            for layer in [&cx.stage.content, &cx.stage.above] {
                layer.fade_to(0.35, Motion::AT_ONCE);
                layer.fade_to(1.0, Motion::new(180, Curve::EVEN));
            }
        }
        self.ask(common, cx.state);
        self.show_snap(common, cx);
        self.show_handle(common, cx);
        common.show_focus(cx);
        cx.orders.repaint();
    }

    fn drawn(&mut self, common: &mut Common, cx: &mut Cx) {
        self.show_snap(common, cx);
    }

    fn woke(&mut self, common: &mut Common, cx: &mut Cx) {
        self.old.retain(|(layer, until)| {
            let stays = cx.now < *until;
            if stays {
                cx.orders.wake_at(*until);
            } else {
                common.take_away(layer);
            }
            stays
        });
    }

    fn demo(&mut self, step: &str, common: &mut Common, cx: &mut Cx) -> bool {
        // at=895 puts the handle there, in minutes since midnight.
        let Some(minute) = step.strip_prefix("at=").and_then(|minute| minute.parse().ok()) else { return false };
        self.go(minute, common, cx);
        true
    }
}
