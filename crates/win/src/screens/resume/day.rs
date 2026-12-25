//! 오늘의 덩굴. The day from left to right, with a lane for every piece of work and a vine that goes from one to the next.
//! A handle moves through the day, and below it stands what was open then.

use super::desks::icon_of;
use super::faces::{self, Face, Kind};
use super::layout::*;
use super::mini::scene_of;
use super::phrases as say;
use super::pictures::{Shape, Sight, Size, Subject};
use super::{Common, Grid, Half, Look, Place, Spot, centred, hairline, picture_line};
use crate::panel::*;
use crate::parts::sign;
use crate::scenery::Scene;
use crate::state::{Command, DayView, State, Used, What, Work};
use crate::{when, words};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tsuta_index::{Date, Moment};
use tsuta_shell::windows::{Start, Target};
use tsuta_shell::workspace::desks::Desk as PutAway;
use tsuta_ui::canvas::{Align, Canvas, Style};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::outline::Stem;
use tsuta_ui::theme::Desk;

/// Shorter breaks are bridged by the vine, longer ones by dots. In hours.
const SHORT: f32 = 0.11;
/// The layer of the label, wide enough for every time.
const LABEL: f32 = 150.0;
/// So many things are opened at once, more would be in the way.
const MOST: usize = 6;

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
    /// Where the date begins in the upper line.
    date: f32,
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
    /// Whether the day is recorded, and the days there are, as they were painted.
    known: (bool, usize),
    /// The picture, the piece of work it shows and its version.
    snap: Option<(Layer, usize, usize)>,
    old: Vec<(Layer, Instant)>,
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
            cx.orders.repaint_area(grid.area(HOURS.inset(-40.0, 0.0)));
        }
        if before == now {
            return;
        }
        self.push = 0.0;
        for work in [before, now].into_iter().flatten() {
            if let Some(area) = self.plan.works.get(work) {
                cx.orders.repaint_area(grid.area(area.inset(-2.0, -2.0)));
            }
        }
        cx.orders.repaint_area(grid.area(THEN.inset(-ROW_OUT, -2.0)));
        self.ask(common, cx.state);
        self.show_snap(common, cx);
    }

    /// Where the handle can be taken, at its grip, its label and its line.
    fn handle(&self, grid: Grid) -> Vec<Place> {
        let (Some(at), Some((from, to))) = (self.at, self.ends()) else { return Vec::new() };
        let x = self.plan.x(f32::from(at) / 60.0);
        let role = Role::Slider(f32::from(at.saturating_sub(from)) / f32::from((to - from).max(1)));
        let name = format!("{}, {}", say::handle(), words::clock_words(at));
        let label = Rect::new((x - 46.0).min(WINDOW.0 - HANDLE_EDGE - 92.0), HANDLE.0 - HANDLE_LABEL + 1.0, 92.0, HANDLE_LABEL);
        let line = Rect::new(x - 5.0, HANDLE.0, 10.0, HANDLE.1);
        let place = |(area, name): (Rect, String)| {
            let (area, radius) = (grid.area(area), grid.long(HANDLE_RADIUS));
            Place { spot: Spot::Handle, area, radius, name, role: role.clone() }
        };
        [(grip_at(x).inset(-1.0, -1.0), name), (label, String::new()), (line, String::new())].map(place).into()
    }

    /// Whether the number of an hour would stand behind the label of the handle.
    fn covers(&self, hour: i32) -> bool {
        let label = self.at.map(|at| self.plan.x(f32::from(at) / 60.0).min(WINDOW.0 - HANDLE_EDGE - 46.0));
        label.is_some_and(|label| (self.plan.x(hour as f32) - label).abs() < HANDLE_ROOM)
    }

    fn covered(&self) -> Vec<i32> {
        self.hours().into_iter().filter(|hour| self.covers(*hour)).collect()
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
        let (Some(line), Some((label, painted))) = (&self.line, &mut self.label) else { return };
        let Some(at) = self.at.filter(|_| !self.plan.off) else {
            return [line, label].into_iter().for_each(|layer| layer.fade_to(0.0, Motion::AT_ONCE));
        };
        let place = grid.point(self.plan.x(f32::from(at) / 60.0), HANDLE.0);
        let scale = cx.scale;
        let snap = |value: f32| (value * scale).round() / scale;
        let (left, width) = (snap(place.x), grid.long(LABEL));
        line.move_to(Point { x: left - grid.long(16.0), y: snap(place.y) }, Motion::AT_ONCE);
        line.fade_to(1.0, Motion::AT_ONCE);
        let (words, desk, style) = (words::clock_words(at), cx.desk, grid.label(12.5));
        let wide = cx.canvas.width(&words, style) + grid.long(HANDLE_SIDE * 2.0);
        // At the end of the day the label stays within the pane.
        let middle = left.min(grid.point(WINDOW.0 - HANDLE_EDGE, 0.0).x - wide / 2.0);
        label.move_to(Point { x: snap(middle - width / 2.0), y: snap(place.y - grid.long(HANDLE_LABEL - 1.0)) }, Motion::AT_ONCE);
        label.fade_to(1.0, Motion::AT_ONCE);
        if *painted != at {
            *painted = at;
            cx.stage.paint_again(label, cx.canvas, |canvas| {
                let area = Rect::new((width - wide) / 2.0, 0.0, wide, grid.long(HANDLE_LABEL));
                canvas.round(area, grid.long(HANDLE_RADIUS), desk.ink);
                canvas.text(&words, area, centred(style), on_handle(desk));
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
        group.move_to(grid.point(THEN.x, THEN.y), Motion::AT_ONCE);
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
    fn put_away<'a>(&self, state: &'a State) -> Option<&'a PutAway> {
        let (work, date) = (self.view.works.get(self.work()?)?, self.date?);
        let fits = |desk: &&PutAway| {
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
        let today = state.now.date;
        let shown = self.date.unwrap_or(today);
        // The day with its arrows, and the switch.
        let head = |x: f32, width: f32| grid.area(Rect::new(x, HEAD - USUAL.height / 2.0, width, USUAL.height));
        canvas.text(&words::day_short(shown), head(self.plan.date, DATE), centred(grid.strong()), desk.ink);
        for (spot, icon, x) in
            [(Spot::Before, Icon::Left, self.plan.date - USUAL.height), (Spot::After, Icon::Right, self.plan.date + DATE)]
        {
            if common.place(spot).is_some() {
                common.small_button(canvas, spot, icon, ARROW, view);
            } else {
                sign(canvas, icon, head(x, USUAL.height).centered(grid.long(ARROW), grid.long(ARROW)), desk.ink_faint.fade(0.5));
            }
        }
        if let Some(place) = common.place(Spot::Record) {
            canvas.text(say::record(), place.area, grid.fact(), desk.ink);
            let (width, height) = (grid.long(SWITCH.0), grid.long(SWITCH.1));
            let switch = Rect::new(place.area.right() - width, place.area.center().y - height / 2.0, width, height);
            canvas.switch(switch, if state.day.recording { 1.0 } else { 0.0 }, desk);
        }

        // What the whole day was, and the way to forget it.
        let line = |x: f32, width: f32| grid.area(Rect::new(x, DAY_LINE - USUAL.height / 2.0, width, USUAL.height));
        let ends =
            common.place(Spot::ForgetYes).or(common.place(Spot::Forget)).map_or(grid.point(RIGHT, 0.0).x, |place| place.area.x);
        let (words, style) = if self.asks { (say::forget_ask(), grid.strong()) } else { (self.keeps(state), grid.small()) };
        let width = canvas.width(words, style) + 4.0;
        let area = Rect { x: ends - width - grid.long(USUAL_GAP), w: width, ..line(0.0, 0.0) };
        canvas.text(words, area, style, if self.asks { desk.ink } else { desk.ink_faint });
        if self.asks {
            common.button(canvas, Spot::ForgetYes, Look::main(say::forget_yes()), view);
            common.button(canvas, Spot::ForgetNo, Look::new(say::forget_no()), view);
        } else {
            common.small_button(canvas, Spot::Forget, Icon::Trash, ICON, view);
        }
        let mut used: Vec<usize> = self.view.works.iter().map(|work| work.lane).collect();
        used.sort_unstable();
        used.dedup();
        let title = say::title_of_day(shown, today, used.len());
        let style = grid.title(HEADING_TEXT);
        let first = line(SIDE_EDGE, grid.width(canvas, &title, style) + 3.0);
        canvas.text(&title, first, style, desk.ink);
        let words = if self.view.works.is_empty() {
            if shown == today { say::begins() } else { say::nothing_then() }.to_owned()
        } else {
            let minutes: f32 = self.view.works.iter().map(|work| length(work) * 60.0).sum();
            let moves = self.view.works.windows(2).filter(|pair| pair[0].lane != pair[1].lane).count();
            say::length_of_day(minutes.round() as u32, moves)
        };
        // On the same line of writing as the title.
        let x = first.right() + grid.long(USUAL_GAP);
        let second = Rect { x, y: first.y + grid.long(1.5), w: (area.x - x - grid.long(USUAL_GAP)).max(0.0), ..first };
        canvas.text(&words, second, grid.fact(), desk.ink_soft);
    }

    /// The words in front of the bin.
    fn keeps(&self, state: &State) -> &'static str {
        if state.day.recording { say::stays() } else { say::paused() }
    }

    fn paint_lanes(&self, common: &Common, canvas: &mut Canvas, seen: Rect, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let plan = &self.plan;
        let area = |area: Rect| grid.area(area);
        let is_seen = |part: Rect| !area(part).overlap(seen).is_empty();
        for (lane, name) in self.view.lanes.iter().enumerate() {
            let y = plan.y(lane);
            canvas.round(area(Rect::new(TRACK.x, y, TRACK.w, plan.tall)), grid.long(WORK_RADIUS), desk.theme.hover.fade(0.7));
            if !is_seen(Rect::new(SIDE_EDGE, y - 6.0, NAMES, plan.tall + 12.0)) {
                continue;
            }
            let sum: f32 = self.view.works.iter().filter(|work| work.lane == lane).map(length).sum();
            let time = words::length((sum * 60.0).round() as u32);
            let (first, second) = (19.0, 17.0);
            let (room, name_style, style) = (NAMES, grid.strong(), grid.small());
            if plan.step > first + second + 6.0 {
                let y = y + (plan.tall - first - second) / 2.0;
                canvas.text(name, area(Rect::new(SIDE_EDGE, y, room, first)), name_style, desk.ink);
                canvas.text(&time, area(Rect::new(SIDE_EDGE, y + first, room, second)), style, desk.ink_soft);
            } else {
                // Close lanes have one line for both.
                let width = grid.width(canvas, &time, style) + 4.0;
                let line = Rect::new(SIDE_EDGE, y, room, plan.tall);
                canvas.text(name, area(Rect { w: room - width - 8.0, ..line }), name_style, desk.ink);
                canvas.text(&time, area(Rect { x: line.right() - width, w: width, ..line }), style, desk.ink_soft);
            }
        }
        for hour in self.hours().into_iter().filter(|hour| is_seen(HOURS) && !self.covers(*hour)) {
            let (words, style) = (words::hour(hour as u16), grid.small());
            // The last number stays within the lines of everything else.
            let middle = plan.x(hour as f32).min(TRACK.right() - grid.width(canvas, &words, style) / 2.0);
            canvas.text(&words, area(Rect { x: middle - 40.0, w: 80.0, ..HOURS }), centred(style), desk.ink_soft);
        }

        // The vine is one shape in one colour, however its parts lie over each other.
        let near = |index: usize| {
            let (one, other) = (plan.works[index], plan.works[index + 1]);
            let (x, y) = (one.x.min(other.x), one.y.min(other.y));
            is_seen(Rect::new(x, y, one.right().max(other.right()) - x, one.bottom().max(other.bottom()) - y))
        };
        let open = desk.theme.open;
        let room = area(Rect::new(TRACK.x, TRACK.y, TRACK.w, LANES_ROOM));
        canvas.faded(room, open.a, |canvas| {
            for index in (1..self.view.works.len()).filter(|index| near(index - 1)) {
                self.paint_stem(common, canvas, open.alpha(1.0), index - 1);
            }
            for place in plan.works.iter().filter(|place| is_seen(**place)) {
                let area = area(*place);
                canvas.round(area, work_radius(grid, area), open.alpha(1.0));
            }
        });
        for index in (1..self.view.works.len()).filter(|index| near(index - 1)) {
            self.paint_away(common, canvas, view, index - 1);
        }
        let chosen = self.work();
        for (index, place) in plan.works.iter().enumerate().filter(|(_, place)| is_seen(**place)) {
            self.paint_work(common, canvas, view, index, *place, chosen == Some(index));
        }
        let sight = common.pictures.sight(Subject::Leaves);
        for (work, leaves) in self.view.works.iter().zip(&plan.leaves) {
            for (used, place) in leaves.iter().filter(|(_, place)| is_seen(*place)) {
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

    fn is_near(&self, index: usize) -> bool {
        self.view.works[index + 1].from - self.view.works[index].to < SHORT
    }

    /// The stem from a piece of work to the next one.
    fn paint_stem(&self, common: &Common, canvas: &mut Canvas, color: Color, index: usize) {
        let (grid, plan) = (common.grid, &self.plan);
        let (one, other) = (plan.works[index], plan.works[index + 1]);
        if !self.is_near(index) || other.x < one.right() {
            return;
        }
        let reach = 4.0_f32.min(one.w / 2.0).min(other.w / 2.0);
        if (one.y - other.y).abs() < 0.5 {
            let stem = Rect::new(one.right() - reach, one.center().y - STEM / 2.0, other.x - one.right() + reach * 2.0, STEM);
            canvas.fill(grid.area(stem), color);
        } else {
            let end = |x: f32, y: f32| grid.area(Rect::new(x, y, 10.0, plan.tall));
            canvas.stem(end(one.right() - reach - 10.0, one.y), &[end(other.x + reach, other.y)], vine(grid), color);
        }
    }

    /// The dots from a piece of work to the next one while nobody was there.
    fn paint_away(&self, common: &Common, canvas: &mut Canvas, view: &View, index: usize) {
        if self.is_near(index) {
            return;
        }
        let (grid, desk, plan) = (common.grid, view.desk, &self.plan);
        let (one, other) = (plan.works[index], plan.works[index + 1]);
        let (from, to) = (one.right(), other.x);
        let level = (one.y - other.y).abs() < 0.5;
        let middle = plan.tall / 2.0;
        let (mut start, mut end) = (from + STEM_GAP, to - STEM_GAP * 0.8);
        if end < start {
            (start, end) = ((from + to) / 2.0, (from + to) / 2.0);
        }
        let point = |x: f32, y: f32| grid.point(x, y + middle);
        let radius = DOTS_RADIUS.min((end - start) / 2.0);
        let (thick, step) = (grid.long(DOTS), grid.long(DOTS_STEP));
        canvas.dotted_stem(point(start, one.y), point(end, other.y), grid.long(radius), thick, step, desk.accent);
        let (style, high) = (grid.small(), 17.0);
        let width = grid.width(canvas, say::away(), style);
        let (x, y) = ((start + end) / 2.0, (one.y + other.y) / 2.0 + middle);
        let place = if level {
            Rect::new(x - width / 2.0, y - high - 5.0, width + 4.0, high)
        } else {
            Rect::new(x + 9.0, y - high / 2.0 - 1.0, width + 4.0, high)
        };
        // Nothing is written over a piece of work or a photo, nor where it would not fit.
        let mut taken = plan.works.iter().chain(plan.leaves.iter().flatten().map(|(_, area)| area));
        let is_free = place.right() < TRACK.right() && taken.all(|work| work.overlap(place).is_empty());
        if is_free && (!level || end - start > width + 12.0) {
            canvas.text(say::away(), grid.area(place), style, desk.ink_soft);
        }
    }

    /// What stands on a piece of work, and the ground of the chosen one.
    fn paint_work(&self, common: &Common, canvas: &mut Canvas, view: &View, index: usize, place: Rect, on: bool) {
        let (grid, desk, work) = (common.grid, view.desk, &self.view.works[index]);
        let area = grid.area(place);
        let radius = work_radius(grid, area);
        let ink = if on { desk.chosen_ink } else { desk.ink };
        if on {
            canvas.round(area, radius, desk.chosen);
        } else {
            common.touch(canvas, Spot::Work(index), area, radius, view);
        }
        if place.w < WORK_ICON_ALONE {
            return;
        }
        let side = WORK_ICON.min(place.h - 6.0);
        // Smaller letters before dots, and dots only where enough stays to be read.
        let before = WORK_SIDE + side + ICON_GAP;
        let words = Rect::new(place.x + before, place.y, place.w - before - 5.0, place.h);
        let usual = if on { grid.strong() } else { grid.body() };
        let less = Style { size: grid.small().size, ..usual };
        let style = if grid.width(canvas, &work.label, usual) <= words.w { usual } else { less };
        let shows = words.w >= WORK_WORDS || grid.width(canvas, &work.label, style) <= words.w;
        let left = if shows { WORK_SIDE } else { (place.w - side) / 2.0 };
        let icon = grid.area(Rect::new(place.x + left, place.center().y - side / 2.0, side, side));
        match view.state.icon(&work.app) {
            _ if work.app.ends_with("tsuta-trellis.exe") => {
                canvas.emblem(Emblem::Folder(Tone::Jade), icon.inset(-0.5, -0.5), 1.0)
            }
            Some(picture) => canvas.picture(picture, icon, 0.0, 1.0),
            None if faces::is_explorer(&work.app) => canvas.emblem(Emblem::Folder(Tone::Ginkgo), icon, 1.0),
            None => sign(canvas, Icon::Program, icon.inset(1.0, 1.0), ink),
        }
        if shows {
            canvas.text(&work.label, grid.area(words), style, ink);
        }
    }

    fn paint_then(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let area = |area: Rect| grid.area(area);
        if self.at.is_none() {
            return;
        }
        let work = self.work();
        let left = if work.is_some() { TEXTS } else { SIDE_EDGE };
        let title = area(Rect::new(left, THEN.y - 3.0, THEN_WORDS, 27.0));
        let time = area(Rect::new(left, THEN.y + 26.0, THEN_WORDS, 19.0));
        canvas.text(&self.span(), time, grid.fact(), desk.ink_soft);
        let Some(work) = work else {
            canvas.text(say::away_long(), title, grid.title(HEADING_TEXT), desk.ink);
            return;
        };
        canvas.text(&self.view.works[work].sentence, title, grid.title(HEADING_TEXT), desk.ink);
        let (snap, radius) = (area(Rect { w: SNAP_WIDTH, ..THEN }), grid.long(PICTURE_RADIUS));
        canvas.round(snap, radius, desk.fill_strong);
        picture_line(canvas, snap, radius, desk);
        for (spot, look) in choices() {
            common.button(canvas, spot, look, view);
        }

        let whole = self.rows().len() as f32 * ROW;
        let draw = |canvas: &mut Canvas| self.paint_files(common, canvas, view, work);
        if whole > FILES.h {
            let (above, below) = ((self.push / 2.0).min(SOFT_END), ((whole - FILES.h - self.push) / 2.0).clamp(0.0, SOFT_END));
            canvas.soft_ends(area(FILES.inset(-ROW_OUT, 0.0)), grid.long(above), grid.long(below), draw);
        } else {
            draw(canvas);
        }
    }

    /// From when to when the piece of work went, or the time between two of them.
    fn span(&self) -> String {
        let works = &self.view.works;
        let at = f32::from(self.at.unwrap_or(0)) / 60.0;
        let (from, to) = match self.work() {
            Some(work) => (works[work].from, works[work].to),
            None => (
                works.iter().map(|work| work.to).filter(|to| *to <= at).fold(0.0, f32::max),
                works.iter().map(|work| work.from).filter(|from| *from >= at).fold(24.0, f32::min),
            ),
        };
        let (from, to) = (minutes(from), minutes(to));
        format!("{} – {} · {}", words::clock(from), words::clock(to), words::length(u32::from(to.saturating_sub(from))))
    }

    fn paint_files(&self, common: &Common, canvas: &mut Canvas, view: &View, work: usize) {
        let (grid, desk) = (common.grid, view.desk);
        let area = |area: Rect| grid.area(area);
        let (rows, used) = (self.rows(), self.used());
        let sight = common.pictures.sight(Subject::Work(work));
        let most = used.iter().map(|used| used.minutes).max().unwrap_or(0).max(80) as f32;
        for (row, index) in rows.iter().enumerate() {
            let (one, y) = (&used[*index], FILES.y + row as f32 * ROW - self.push);
            if y + ROW < FILES.y || y > FILES.bottom() {
                continue;
            }
            let ground = area(Rect::new(FILES.x, y, FILES.w, ROW).inset(-ROW_OUT, 0.0));
            common.touch(canvas, Spot::Used(row), ground, grid.long(USUAL.radius), view);
            let face = sight.and_then(|sight| sight.faces.get(*index));
            let photo = sight.and_then(|sight| sight.icon(*index, view.state));
            let side = if photo.is_some() && is_photo(one) { ROW_ICON + 2.0 } else { ROW_ICON };
            let middle = y + ROW / 2.0;
            icon_of(
                canvas,
                face,
                photo,
                area(Rect::new(FILES.x + (ROW_ICON - side) / 2.0, middle - side / 2.0, side, side)),
                view,
            );
            let is_missing = sight.is_some_and(|sight| sight.is_missing(*index));
            let bar = Rect::new(
                FILES.right() - FILE_TIME - ROW_GAP / 2.0 - FILE_BAR.0,
                middle - FILE_BAR.1 / 2.0,
                FILE_BAR.0,
                FILE_BAR.1,
            );
            let left = FILES.x + ROW_ICON + ROW_GAP;
            let words = Rect::new(left, y, bar.x - ROW_GAP - left, ROW);
            canvas.text(&one.name, area(words), grid.body(), if is_missing { desk.ink_faint } else { desk.ink });
            canvas.round(area(bar), grid.long(FILE_BAR.1 / 2.0), desk.fill_strong);
            let part = (one.minutes as f32 / most).clamp(0.05, 1.0);
            canvas.round(area(Rect { w: bar.w * part, ..bar }), grid.long(FILE_BAR.1 / 2.0), desk.accent);
            let time = area(Rect::new(FILES.right() - FILE_TIME, y, FILE_TIME, ROW));
            canvas.text(&words::length(one.minutes), time, grid.fact().aligned(Align::Right), desk.ink_soft);
        }
    }

    fn hours(&self) -> Vec<i32> {
        let plan = &self.plan;
        let step = [1, 2, 3, 4].into_iter().find(|step| *step as f32 * plan.hour >= 52.0).unwrap_or(6);
        let last = plan.first + TRACK.w / plan.hour.max(1.0);
        let is_seen = |hour: &i32| hour % step == 0 && plan.x(*hour as f32) <= TRACK.right() + 1.0;
        (plan.first as i32..=last as i32).filter(is_seen).collect()
    }

    /// What it would be good for, as long as nothing is recorded.
    fn paint_off(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let area = |area: Rect| grid.area(area);
        // A vine that has not grown yet, from, to and lane.
        const LEAVES: [(f32, f32, usize); 6] =
            [(0.0, 188.0, 0), (208.0, 324.0, 1), (344.0, 538.0, 0), (558.0, 698.0, 2), (718.0, 898.0, 1), (918.0, 1160.0, 0)];
        let part = OFF_VINE.w / 1160.0;
        let place = |(from, to, lane): (f32, f32, usize)| {
            let y = OFF_VINE.y + lane as f32 * OFF_LANE;
            Rect::new(OFF_VINE.x + from * part, y, (to - from) * part, WORK)
        };
        let open = desk.theme.open;
        for lane in 0..3 {
            let track = Rect { x: OFF_VINE.x, w: OFF_VINE.w, ..place((0.0, 0.0, lane)) };
            canvas.round(area(track), grid.long(WORK_RADIUS), desk.theme.hover.fade(0.7));
        }
        canvas.faded(area(OFF_VINE), open.a * 0.8, |canvas| {
            for pair in LEAVES.windows(2) {
                let (one, other) = (place(pair[0]), place(pair[1]));
                let end = |x: f32, y: f32| area(Rect::new(x, y, 10.0, WORK));
                canvas.stem(end(one.right() - 14.0, one.y), &[end(other.x + 4.0, other.y)], vine(grid), open.alpha(1.0));
            }
            for leaf in LEAVES {
                canvas.round(area(place(leaf)), grid.long(WORK_RADIUS), open.alpha(1.0));
            }
        });
        canvas.text(say::off(), area(OFF_TITLE), centred(grid.title(TITLE_TEXT)), desk.ink);
        for (line, words) in [say::off_keeps(), say::off_stays()].into_iter().enumerate() {
            let place = area(Rect { y: OFF_WORDS.y + line as f32 * OFF_LINE, h: OFF_LINE, ..OFF_WORDS });
            canvas.text(words, place, centred(grid.body()), desk.ink_soft);
        }
        common.button(canvas, Spot::TurnOn, Look::main(say::turn_on()), view);
    }

    fn arrange_again(&mut self, common: &mut Common, cx: &mut Cx) {
        common.begin(cx.canvas, &cx.view);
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
                let area = Rect::new(own.x + 2.0 + count as f32 * (wide + LEAF_GAP), own.bottom() + below, wide, tall);
                (tall >= 12.0 && area.right() <= end).then_some((used, area))
            };
            let photos = work.used.iter().enumerate().filter(|(_, used)| is_photo(used)).map(|(used, _)| used);
            plan.leaves.push(photos.take(if own.w > 64.0 { 3 } else { 1 }).enumerate().filter_map(leaf).collect());
        }
        self.plan = plan;
    }
}

/// The grip at the lower end of the handle.
fn grip_at(x: f32) -> Rect {
    let (width, height) = HANDLE_GRIP;
    Rect::new(x - width / 2.0, HANDLE.0 + HANDLE.1 - height * 0.54, width, height)
}

fn work_radius(grid: Grid, area: Rect) -> f32 {
    grid.long(WORK_RADIUS).min(area.w / 2.0).min(area.h / 2.0)
}

/// Letters on the handle, which is as dark as they are on the pane.
fn on_handle(desk: &Desk) -> Color {
    if desk.theme.dark { desk.on_mark } else { desk.chosen_ink }
}

/// What can be done with a piece of work.
fn choices() -> [(Spot, Look<'static>); 2] {
    [(Spot::GoBack, Look::main(say::go_back()).key("Enter")), (Spot::FilesOnly, Look::new(say::files_only()))]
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
        common
            .pictures
            .shape(Size::Snap, Shape { width: grid.long(SNAP_WIDTH), radius: grid.long(PICTURE_RADIUS), apart: false });
        let on = on_handle(desk);
        let line = cx.stage.painted(cx.canvas, grid.long(32.0), grid.long(HANDLE.1 + HANDLE_GRIP.1), |canvas| {
            let middle = grid.long(16.0);
            canvas.fill(Rect::new(middle - HANDLE_LINE / 2.0, 0.0, HANDLE_LINE, grid.long(HANDLE.1)), desk.ink);
            let (width, height) = (grid.long(HANDLE_GRIP.0), grid.long(HANDLE_GRIP.1));
            let grip = Rect::new(middle - width / 2.0, grid.long(HANDLE.1) - height * 0.54, width, height);
            canvas.round(grip, grid.long(HANDLE_RADIUS), desk.ink);
            sign(canvas, Icon::Grip, grip.centered(grid.long(HANDLE_GRIP.1 * 0.58), grid.long(HANDLE_GRIP.1 * 0.58)), on);
        });
        let label = cx.stage.painted(cx.canvas, grid.long(LABEL), grid.long(HANDLE_LABEL), |_| {});
        common.add_over(&line);
        common.add_over(&label);
        (self.line, self.label) = (Some(line), Some((label, u16::MAX)));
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
        let place = |area: Rect| grid.area(area);
        if self.is_off(state) {
            let look = Look::main(say::turn_on());
            let x = (WINDOW.0 - look.wide(canvas, grid)) / 2.0;
            common.add(canvas, Spot::TurnOn, (x, OFF_BUTTON), look);
            let words = format!("{} {}", say::off_keeps(), say::off_stays());
            common.put(Spot::Record, place(OFF_WORDS), 0.0, words, Role::Text);
            self.plan = Plan { off: true, ..Plan::default() };
            return;
        }
        let head = |x: f32, width: f32| place(Rect::new(x, HEAD - USUAL.height / 2.0, width, USUAL.height));
        let radius = grid.long(USUAL.radius);
        let width = grid.width(canvas, say::record(), grid.fact()) + 3.0 + USUAL_GAP + SWITCH.0;
        common.put(Spot::Record, head(RIGHT - width, width), radius, say::record(), Role::Switch(state.day.recording));
        let date = RIGHT - width - HEAD_GAP - USUAL.height - DATE;
        for (spot, later, x) in [(Spot::Before, false, date - USUAL.height), (Spot::After, true, date + DATE)] {
            if let Some(day) = self.other_day(state, later) {
                common.put(spot, head(x, USUAL.height), radius, say::day(day, state.now.date), Role::Button);
            }
        }
        let line = DAY_LINE - USUAL.height / 2.0;
        if self.asks {
            let width = common.add_before(canvas, Spot::ForgetNo, (RIGHT, line), Look::new(say::forget_no()));
            common.add_before(canvas, Spot::ForgetYes, (RIGHT - width - USUAL_GAP, line), Look::main(say::forget_yes()));
        } else if !self.view.works.is_empty() {
            let area = Rect::new(RIGHT - USUAL.height + (USUAL.height - ICON) / 2.0, line, USUAL.height, USUAL.height);
            common.put(Spot::Forget, place(area), radius, say::forget(), Role::Button);
        }

        self.arrange_works(state);
        self.plan.date = date;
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
        let mut x = TEXTS;
        let has_files = !self.paths().is_empty();
        for (spot, look) in choices() {
            if spot == Spot::GoBack || has_files {
                x += common.add(canvas, spot, (x, THEN.bottom() - USUAL.height), look) + USUAL_GAP;
            }
        }
        let rows = self.rows();
        self.push = self.push.clamp(0.0, (rows.len() as f32 * ROW - FILES.h).max(0.0));
        for (row, index) in rows.into_iter().enumerate() {
            let area = Rect::new(FILES.x, FILES.y + row as f32 * ROW - self.push, FILES.w, ROW).inset(-ROW_OUT, 0.0);
            let area = area.overlap(FILES.inset(-ROW_OUT, 0.0));
            if area.h > 14.0 {
                let one = &self.used()[index];
                let name = format!("{}, {}", one.name, words::length(one.minutes));
                common.put(Spot::Used(row), place(area), grid.long(USUAL.radius), name, Role::Button);
            }
        }
    }

    fn paint(&mut self, common: &mut Common, canvas: &mut Canvas, area: Rect, view: &View) {
        let grid = common.grid;
        if self.plan.off {
            return self.paint_off(common, canvas, view);
        }
        let is_near = |part: Rect| !grid.area(part).overlap(area).is_empty();
        if is_near(Rect::new(0.0, 0.0, WINDOW.0, HOURS.y)) {
            self.paint_head(common, canvas, view);
        }
        if is_near(Rect::new(0.0, HOURS.y, WINDOW.0, LANES_TOP - HOURS.y + LANES_ROOM)) {
            self.paint_lanes(common, canvas, area, view);
        }
        if is_near(Rect::new(0.0, LINE_Y - 1.0, WINDOW.0, WINDOW.1 - LINE_Y)) {
            let left = grid.point(SIDE_EDGE, LINE_Y);
            hairline(canvas, left.x, left.y, grid.long(WIDTH), view.desk);
            self.paint_then(common, canvas, view);
        }
    }

    fn press(&mut self, spot: Spot, common: &mut Common, cx: &mut Cx) {
        match spot {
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
            self.hold = at.x - common.grid.point(self.plan.x(f32::from(minute) / 60.0), 0.0).x;
            return true;
        }
        // A press beside the pieces of work brings the handle there.
        let around = common.grid.area(Rect::new(TRACK.x - 12.0, HOURS.y, TRACK.w + 24.0, LANES_TOP - HOURS.y + LANES_ROOM));
        if spot.is_none() && around.contains(at) {
            self.hold = 0.0;
            self.drag(at, common, cx);
            return true;
        }
        false
    }

    fn drag(&mut self, at: Point, common: &mut Common, cx: &mut Cx) {
        let x = (at.x - self.hold - common.grid.point(0.0, 0.0).x) / common.grid.part;
        let hour = self.plan.first + (x - TRACK.x) / self.plan.hour;
        cx.orders.cursor(Cursor::Sideways);
        self.go((hour * 60.0).round() as i32, common, cx);
    }

    fn wheel(&mut self, at: Point, by: f32, common: &mut Common, cx: &mut Cx) {
        let list = common.grid.area(FILES.inset(-ROW_OUT, 0.0));
        if list.contains(at) {
            let most = (self.rows().len() as f32 * ROW - FILES.h).max(0.0);
            let push = (self.push - by * ROW).clamp(0.0, most);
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
