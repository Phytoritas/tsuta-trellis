//! 가득 펼침. The sheet that unfolds from the bar with weather, music, clipboard, notes and calendar.
//!
//! Here are its movement and everything it answers to. Every section has a file of its own, which lays out its places
//! and paints them.

mod calendar;
mod clips;
mod music;
mod places;
mod todos;
mod weather;

use crate::panel::*;
use crate::parts;
use crate::screens::Screen;
use crate::state::{Command, Part, State, What};
use crate::words::{self, either};
use layout::*;
use places::{Place, Scroll, Section, Spot, Way};
use std::time::{Duration, Instant};
use tsuta_index::Date;
use tsuta_shell::system::media::MediaWish;
use tsuta_ui::canvas::{Align, Canvas, Shade, Style};
use tsuta_ui::desk::{BAR_HEIGHT, Ground};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::text_field::TextField;
use tsuta_ui::wave::Wave;

/// Every size, distance, radius and strength of the screen, in units of the design. A tighter screen needs changes only
/// here. Heights count from the top of a column unless they say something else.
mod layout {
    use crate::parts::{bold, text};
    use tsuta_ui::canvas::{Style, Weight};

    /// The lowest place of the edge, and the space below it for the shadow. The columns end where the edge begins.
    pub const LOWEST: f32 = 566.0;
    pub const BELOW: f32 = 62.0;
    /// The line of light along the edge and around the handle.
    pub const RIM: f32 = 1.8;
    /// Blur and depth of the shadow under the edge.
    pub const EDGE_SHADE: (f32, f32) = (16.0, 22.0);
    /// How much of the colour of the cloth covers the blurred desktop.
    pub const CLOTH_COVER: f32 = 1.0;
    pub const HANDLE: (f32, f32) = (64.0, 30.0);
    pub const HANDLE_RADIUS: f32 = 10.0;

    /// Widths of the columns on a screen of 1600. They grow and shrink with the screen, up to this factor.
    pub const WIDTHS: [f32; 5] = [282.0, 280.0, 268.0, 222.0, 260.0];
    pub const WIDEST: f32 = 1.2;
    /// Beside the outer columns and between two of them, on a screen of 1280 and on one of 1600.
    pub const MARGIN: (f32, f32) = (32.0, 48.0);
    pub const GAP: (f32, f32) = (30.0, 48.0);
    /// From the bar to the headings, and from the contents to the edge.
    pub const ABOVE: f32 = 30.0;
    pub const FOOT: f32 = 14.0;

    /// A heading, and where the content under it begins.
    pub const HEAD: f32 = 28.0;
    pub const BODY: f32 = 46.0;
    pub const TITLE: Style = Style::new(19.0, Weight::Bold).tracked(-0.03).tabular();
    pub const ASIDE: Style = Style::new(14.0, Weight::Medium).tracked(-0.01).tabular();
    pub const LABEL: Style = bold(14.0);
    pub const WORDS: Style = text(14.0);
    pub const SMALL: Style = text(13.0);
    pub const STRONG: Style = bold(15.0);

    /// How far rows reach beyond their column on both sides, and the same for lines that are written in.
    pub const OUT: f32 = 10.0;
    pub const LINE_OUT: f32 = 6.0;
    pub const RADIUS: f32 = 8.0;
    /// Of small buttons.
    pub const SMALL_RADIUS: f32 = 7.0;
    /// How strong the ground of a marked row is, which is the pinned clip and the next appointment.
    pub const MARKED: f32 = 1.0;
    /// The ends of a list fade, so what should be seen keeps this far away from them.
    pub const SOFT: f32 = 18.0;

    /// The large number, its box and the middle of the three lines beside it, counted from BODY.
    pub const DEGREES: f32 = 124.0;
    pub const DEGREES_HIGH: f32 = 112.0;
    pub const SKY: Style = Style::new(20.0, Weight::Bold).tracked(-0.03);
    pub const SKY_LINES: [f32; 3] = [34.2, 62.3, 82.6];
    pub const OUTLOOK: f32 = 171.5;
    /// The curve of the hours. The rest counts from here, first the highest and the lowest place of its line.
    pub const HOURS: f32 = 200.0;
    pub const HIGH: f32 = 43.5;
    pub const LOW: f32 = 96.0;
    pub const HILL: f32 = 120.0;
    pub const HILL_COVER: f32 = 0.62;
    pub const HOUR_SIGN: f32 = 128.0;
    pub const HOUR_NAME: f32 = 154.5;
    pub const HOURS_HIGH: f32 = 180.0;
    pub const STEM: f32 = 3.0;

    pub const COVER: f32 = 112.0;
    pub const COVER_RADIUS: f32 = 9.0;
    /// Between the cover and the words. The lines and the middle of the buttons count from the top of the cover.
    pub const SONG_LEFT: f32 = 18.0;
    pub const SONG: Style = Style::new(18.0, Weight::Bold).tracked(-0.03);
    pub const SONG_LINES: (f32, f32) = (1.5, 28.2);
    pub const BUTTONS: f32 = 91.0;
    pub const PLAY: f32 = 42.0;
    pub const SIDE: f32 = 34.0;
    /// From the middle of one button to the next.
    pub const BUTTON_STEP: f32 = 46.0;
    pub const SEEK: f32 = BODY + COVER + 14.0;
    pub const VOLUME: f32 = SEEK + 42.0;
    pub const VOICES: f32 = VOLUME + HEAD;
    pub const VOICE_ROW: f32 = 35.0;
    pub const VOICE_SIGN: f32 = 19.0;

    /// A row lower than 44 puts the name and the source of a clip into one line.
    pub const CLIP_ROW: f32 = 58.0;
    pub const CLIP_SIGN: f32 = 44.0;
    pub const CLIP_LEFT: f32 = 14.0;
    pub const CLIP_BUTTON: f32 = 28.0;

    pub const TASK: Style = text(15.5);
    pub const TASK_LINE: f32 = 23.0;
    pub const TASK_PAD: f32 = 8.0;
    pub const TICK: f32 = 20.0;
    pub const TASK_LEFT: f32 = 32.0;
    /// The line for something new.
    pub const FIELD: f32 = 38.0;

    pub const WEEK: f32 = 26.0;
    /// All weeks of a month, however many there are.
    pub const WEEKS: f32 = 142.0;
    pub const DAY: f32 = 30.0;
    pub const PLANS: f32 = BODY + WEEK + WEEKS;
    pub const PLAN_ROW: f32 = 40.0;
    pub const PLAN_TIME: f32 = 66.0;
    pub const PLAN_LEFT: f32 = 14.0;
    pub const PLAN_BUTTON: f32 = 28.0;
}

/// Milliseconds for the way down and up.
const OPENS: u64 = 760;
const CLOSES: u64 = 460;
/// After the handle was let go and the sheet stays.
const SPRINGS: u64 = 420;
/// The content lies this much higher while the sheet is folded.
const LIFT: f32 = 36.0;
/// Follows the edge of the cloth, which is quick at first and then comes to rest.
const CLOTH: Curve = Curve::new(0.28, 1.0, 0.58, 1.0);
/// The ground has only soft colours, so it is painted with few pixels and made larger by Windows.
const COARSE: f32 = 4.0;
/// Around the handle, for its shadow.
const HANDLE_ROOM: f32 = 26.0;

/// How long a copied piece shows its tick, and how long the weather may take.
const COPIED: Duration = Duration::from_millis(1_800);
const WEATHER: Duration = Duration::from_secs(9);
/// A player needs a moment until it says where it plays now.
const SOUGHT: Duration = Duration::from_millis(900);
/// A list moves this far with one notch of the wheel.
const NOTCH: f32 = 58.0;
const FRAME: Duration = Duration::from_millis(8);

/// Something that is dragged.
struct Grab {
    spot: Spot,
    from: Point,
    moved: bool,
    /// The last place with its time, and the speed downwards in a second.
    last: (f32, Instant),
    speed: f32,
}

#[derive(Default)]
pub struct Sheet {
    handle: Option<Layer>,
    ground: Option<Layer>,
    wave: Option<Wave>,
    columns: [Rect; 5],
    places: Vec<Place>,

    pointer: Option<Point>,
    hover: Option<Spot>,
    /// The section under the pointer, which shows its smaller buttons.
    near: Option<Section>,
    pressed: Option<Spot>,
    grab: Option<Grab>,
    /// Where the keys are. A line that is written in has them as well.
    focus: Option<Spot>,
    /// Whether that place is marked, because the user got there with the keys.
    by_keys: bool,
    wheel: f32,

    /// The chosen hour of the weather.
    hour: usize,
    weather_until: Option<Instant>,
    /// The part of the song the user holds, until the player follows.
    seeking: Option<(f32, Option<Instant>)>,
    /// The second of the song that was painted last.
    second: u64,
    voice_name: f32,
    voices: Scroll,
    clips: Scroll,
    /// Copied again just now, until then.
    copied: Option<(u64, Instant)>,
    todos: Scroll,
    /// The texts of the notes, broken into lines.
    lines: Vec<Vec<String>>,
    todo: TextField,
    /// A new line was added, so the end should be seen.
    to_end: bool,
    /// None for the present day and month.
    shown_month: Option<Date>,
    shown_day: Option<Date>,
    plans: Scroll,
    /// The appointment that shows all it has.
    unfolded: Option<u64>,
    plan: TextField,
    glided: Option<Instant>,
}

impl Sheet {
    fn wave_of(area: Rect) -> Wave {
        Wave { width: area.w, bar: BAR_HEIGHT, lowest: (area.h - BELOW).max(BAR_HEIGHT + 1.0) }
    }

    // Places.

    /// Lays everything out anew. Comes after every change of what is shown.
    fn lay(&mut self, canvas: &mut Canvas, view: &View) {
        let wave = Sheet::wave_of(view.area);
        self.wave = Some(wave);
        self.columns = places::columns(&wave);
        self.places.clear();
        let [weather, music, clips, notes, calendar] = self.columns;
        self.lay_weather(canvas, view, weather);
        self.lay_music(canvas, view, music);
        self.lay_clips(canvas, view, clips);
        self.lay_todos(canvas, view, notes);
        self.lay_calendar(canvas, view, calendar);
        let middle = wave.handle(1.0, 0.0);
        self.put(Spot::Handle, Rect::new(middle.x, middle.y, 0.0, 0.0).centered(HANDLE.0 + 24.0, HANDLE.1 + 24.0));
        // What lies under the pointer may have moved away.
        self.hover = self.pointer.and_then(|at| self.spot_at(at));
        if self.focus.as_ref().is_some_and(|spot| self.place_of(spot).is_none()) {
            self.focus = None;
        }
    }

    fn put(&mut self, spot: Spot, area: Rect) {
        self.places.push(Place { spot, area, seen: area });
    }

    /// Something in a list, of which only a part can be seen.
    fn put_in(&mut self, spot: Spot, area: Rect, room: Rect) {
        self.places.push(Place { spot, area, seen: area.overlap(room) });
    }

    fn place_of(&self, spot: &Spot) -> Option<&Place> {
        self.places.iter().find(|place| place.spot == *spot)
    }

    fn spot_at(&self, at: Point) -> Option<Spot> {
        let there = |place: &&Place| !place.seen.is_empty() && place.seen.contains(at);
        self.places.iter().find(there).map(|place| place.spot.clone())
    }

    fn section_at(&self, at: Point) -> Option<Section> {
        let inside = |column: &Rect| {
            column.inset(-16.0, 0.0).contains(at) || (column.x - 16.0..column.right() + 16.0).contains(&at.x) && at.y < column.y
        };
        let index = self.columns.iter().position(inside)?;
        Some(Section::ALL[index])
    }

    fn column(&self, section: Section) -> Rect {
        self.columns[section as usize]
    }

    // What the pointer and the keys are at.

    /// Whether a section is being used, so that it shows everything it can do.
    fn is_hot(&self, section: Section) -> bool {
        let at = |spot: &Option<Spot>| spot.as_ref().and_then(Spot::section) == Some(section);
        self.near == Some(section)
            || at(&self.focus)
            || self.grab.as_ref().is_some_and(|grab| grab.spot.section() == Some(section))
    }

    fn is_hovered(&self, spot: &Spot) -> bool {
        self.grab.is_none() && self.hover.as_ref() == Some(spot)
    }

    fn is_held(&self, spot: &Spot) -> bool {
        self.is_hovered(spot) && self.pressed.as_ref() == Some(spot)
    }

    /// Whether the pointer or the keys are at a row or at one of its buttons.
    fn is_in_row(&self, row: &Spot) -> bool {
        let at = |spot: &Option<Spot>| spot.as_ref().is_some_and(|spot| spot.row() == *row);
        self.grab.is_none() && at(&self.hover) || self.by_keys && at(&self.focus)
    }

    fn writes(&self, spot: &Spot) -> bool {
        self.focus.as_ref() == Some(spot) && matches!(spot, Spot::NewTodo | Spot::NewPlan)
    }

    fn is_writing(&self) -> bool {
        self.writes(&Spot::NewTodo) || self.writes(&Spot::NewPlan)
    }

    fn month(&self, view: &View) -> Date {
        self.shown_month.unwrap_or(view.state.now.date).first_of_month()
    }

    fn day(&self, view: &View) -> Date {
        self.shown_day.unwrap_or(view.state.now.date)
    }

    // Painting again.

    fn bounds(&self, section: Section) -> Rect {
        let column = self.column(section);
        Rect::new(column.x - 14.0, column.y - 4.0, column.w + 28.0, column.h + 12.0)
    }

    fn repaint(&self, section: Section, cx: &mut Cx) {
        cx.orders.repaint_area(self.bounds(section));
    }

    /// Lays out again and paints one section.
    fn renew(&mut self, section: Section, cx: &mut Cx) {
        self.lay(cx.canvas, &cx.view);
        self.repaint(section, cx);
    }

    /// Paints the row or button of a spot again.
    fn repaint_spot(&self, spot: &Option<Spot>, cx: &mut Cx) {
        let Some(row) = spot.as_ref().map(Spot::row) else { return };
        for place in self.places.iter().filter(|place| place.spot.row() == row && !place.seen.is_empty()) {
            cx.orders.repaint_area(place.seen.inset(-9.0, -3.0));
        }
    }

    fn point_to(&mut self, at: Option<Point>, cx: &mut Cx) {
        self.pointer = at;
        let near = at.and_then(|at| self.section_at(at));
        let hover = at.and_then(|at| self.spot_at(at));
        if near != self.near {
            let before = std::mem::replace(&mut self.near, near);
            [before, near].into_iter().flatten().for_each(|section| self.repaint(section, cx));
        }
        if hover != self.hover {
            let before = std::mem::replace(&mut self.hover, hover);
            self.repaint_spot(&before, cx);
            self.repaint_spot(&self.hover, cx);
        }
    }

    // Movement.

    /// Lets the content follow the edge.
    fn settle_content(&self, cx: &Cx, time: u64) {
        cx.stage.content.move_to(Point::default(), Motion::new(time, CLOTH));
        let shown = cx.stage.openness();
        let wait = if shown < 0.1 { 90 } else { 0 };
        cx.stage.content.fade_to(1.0, Motion::new(time * 2 / 5, Curve::EVEN).after(wait));
    }

    /// Holds the sheet where the handle is dragged to.
    fn drag_handle(&mut self, at: Point, cx: &mut Cx) {
        let (Some(wave), Some(grab)) = (self.wave, &mut self.grab) else { return };
        let since = cx.view.now.saturating_duration_since(grab.last.1).as_secs_f32();
        if since > 0.004 {
            let speed = (at.y - grab.last.0) / since;
            grab.speed += (speed - grab.speed) * 0.5;
            grab.last = (at.y, cx.view.now);
        }
        let way = at.y - grab.from.y;
        grab.moved |= way.abs() > 3.0;
        if grab.moved {
            let open = 1.0 + way / (wave.lowest - wave.bar);
            // The cloth gives a little when it is pulled further than it reaches.
            let open = if open > 1.0 { 1.0 + (1.0 - (-(open - 1.0) * 6.0).exp()) * 0.04 } else { open.max(0.0) };
            cx.stage.hold(open, self.handle.as_ref());
            cx.stage.content.move_to(Point { x: 0.0, y: (open - 1.0) * LIFT }, Motion::AT_ONCE);
            cx.stage.content.fade_to((open * 1.8 - 0.7).clamp(0.0, 1.0), Motion::AT_ONCE);
        }
    }

    /// The handle was let go. The sheet goes where it was thrown to, or to the nearer end.
    fn drop_handle(&mut self, cx: &mut Cx) {
        let Some(grab) = self.grab.take() else { return };
        let resting = cx.view.now.saturating_duration_since(grab.last.1) > Duration::from_millis(90);
        let speed = if resting { 0.0 } else { grab.speed };
        if !grab.moved || speed < -260.0 || speed < 260.0 && cx.stage.openness() < 0.68 {
            cx.orders.close();
        } else {
            cx.stage.unfold(true, Duration::from_millis(SPRINGS), self.handle.as_ref());
            self.settle_content(cx, SPRINGS);
        }
    }

    /// The colours of the sheet as a layer of their own, which nothing has to paint again.
    fn paint_ground(&mut self, cx: &mut Cx) {
        if let Some(before) = self.ground.take() {
            cx.stage.below.remove(&before);
        }
        let (desk, ground, area) = (cx.view.desk, cx.view.state.ground, cx.view.area);
        // The border of the enlarged picture is soft, so it lies outside.
        let size = ((area.w / COARSE).ceil() + 2.0, (area.h / COARSE).ceil() + 2.0);
        let base = if ground == Ground::Glass { desk.pane } else { desk.ground };
        let place = Rect::new(1.0, 1.0, area.w / COARSE, area.h / COARSE);
        let layer = cx.stage.painted(cx.canvas, size.0, size.1, |canvas| {
            canvas.fill(place.inset(-1.0, -1.0), base.fade(CLOTH_COVER));
            for wash in desk.washes.iter().rev().filter(|wash| wash.color.a > 0.0) {
                canvas.wash(place, 0.0, wash);
            }
        });
        layer.turn_about(Point::default());
        layer.scale_to(COARSE, Motion::AT_ONCE);
        layer.move_to(Point { x: -COARSE, y: -COARSE }, Motion::AT_ONCE);
        cx.stage.below.add(&layer);
        self.ground = Some(layer);
    }

    // Time.

    /// Does what the time has come for, and says when the next thing is due.
    fn keep_time(&mut self, cx: &mut Cx) {
        let now = cx.view.now;
        let since = self.glided.map_or(FRAME, |before| now.saturating_duration_since(before)).as_secs_f32().min(0.05);
        let mut moved = Vec::new();
        for (list, section) in [
            (&mut self.voices, Section::Music),
            (&mut self.clips, Section::Clips),
            (&mut self.todos, Section::Notes),
            (&mut self.plans, Section::Calendar),
        ] {
            if list.is_moving() {
                list.step(since);
                moved.push((list.room, section));
            }
        }
        let gliding = [self.voices, self.clips, self.todos, self.plans].iter().any(Scroll::is_moving);
        self.glided = gliding.then_some(now);
        if !moved.is_empty() {
            self.lay(cx.canvas, &cx.view);
            moved.iter().for_each(|(room, _)| cx.orders.repaint_area(room.inset(-2.0, -2.0)));
        }
        if gliding {
            cx.wake_in(FRAME);
        }
        match self.copied {
            Some((_, until)) if until <= now => {
                self.copied = None;
                self.repaint(Section::Clips, cx);
            }
            Some((_, until)) => cx.orders.wake_at(until),
            None => {}
        }
        match self.weather_until {
            Some(until) if until <= now => {
                self.weather_until = None;
                self.renew(Section::Weather, cx);
            }
            Some(until) => cx.orders.wake_at(until),
            None => {}
        }
        match self.seeking {
            Some((_, Some(until))) if until <= now => self.seeking = None,
            Some((_, Some(until))) => cx.orders.wake_at(until),
            _ => {}
        }
        if let Some(song) = &cx.view.state.song {
            let place = self.song_place(song, now);
            if place.as_secs() != self.second {
                self.second = place.as_secs();
                let strip = self.seek_strip(self.column(Section::Music));
                cx.orders.repaint_area(strip);
            }
            let ends = !song.length.is_zero() && place >= song.length;
            if song.playing && !ends && self.seeking.is_none() {
                cx.wake_in(Duration::from_millis(1_004) - Duration::from_millis(u64::from(place.subsec_millis())));
            }
        }
    }

    fn wait_for_weather(&mut self, cx: &mut Cx) {
        let waits = cx.view.state.settings.city.is_some() && cx.view.state.weather.is_none();
        self.weather_until = waits.then(|| cx.view.now + WEATHER);
        if let Some(until) = self.weather_until {
            cx.orders.wake_at(until);
        }
    }

    // What is pressed.

    fn press(&mut self, spot: &Spot, cx: &mut Cx) {
        let state = cx.view.state;
        let area = self.place_of(spot).map(|place| place.seen).unwrap_or_default();
        match spot {
            Spot::City => {
                cx.orders.from(area);
                cx.send(Command::Menu(weather::city_menu(state)));
            }
            Spot::Again => {
                self.wait_for_weather(cx);
                cx.send(Command::City(state.settings.city.clone()));
                self.renew(Section::Weather, cx);
            }
            Spot::Hour(hour) => {
                self.hour = *hour;
                self.renew(Section::Weather, cx);
            }

            Spot::Previous => cx.send(Command::Media(MediaWish::Previous)),
            Spot::Play => cx.send(Command::Media(MediaWish::PlayPause)),
            Spot::Next => cx.send(Command::Media(MediaWish::Next)),
            Spot::Outputs => {
                cx.orders.from(area);
                cx.send(Command::Menu(music::outputs_menu(state)));
            }
            Spot::Mute => cx.send(Command::Mute(!state.sounds.muted)),
            Spot::VoiceMute(id) => {
                if let Some(voice) = state.sounds.voices.iter().find(|voice| voice.id == *id) {
                    cx.send(Command::VoiceMute { id: id.clone(), muted: !voice.muted });
                }
            }
            Spot::Seek | Spot::Volume | Spot::Voice(_) => {}

            Spot::Clip(id) => {
                self.copied = Some((*id, cx.view.now + COPIED));
                cx.wake_in(COPIED);
                cx.send(Command::CopyAgain(*id));
                cx.send(Command::Say(words::copied().to_owned()));
                self.repaint(Section::Clips, cx);
            }
            Spot::PinClip(id) => {
                let pinned = state.clips.iter().any(|clip| clip.id == *id && clip.pinned);
                cx.send(Command::PinClip(*id, !pinned));
            }
            Spot::RemoveClip(id) => cx.send(Command::RemoveClip(*id)),
            Spot::ClearClips => cx.send(Command::ClearClips),

            Spot::Todo(id) => {
                let done = state.notes.todos.iter().any(|todo| todo.id == *id && todo.done);
                cx.send(Command::TickTodo(*id, !done));
            }
            Spot::RemoveTodo(id) => cx.send(Command::RemoveTodo(*id)),
            Spot::NewTodo | Spot::NewPlan => {}

            Spot::Today => {
                (self.shown_month, self.shown_day) = (None, None);
                self.show_day(cx);
            }
            Spot::Month(step) => self.turn_month(i64::from(*step), cx),
            Spot::Day(date) => {
                self.shown_day = Some(*date);
                self.show_day(cx);
            }
            Spot::Plan(id) => {
                self.unfolded = (self.unfolded != Some(*id)).then_some(*id);
                self.renew(Section::Calendar, cx);
            }
            Spot::RemovePlan(id) => cx.send(Command::RemovePlan(*id)),
            Spot::Handle => cx.orders.close(),
        }
    }

    fn show_day(&mut self, cx: &mut Cx) {
        (self.plans, self.unfolded) = (Scroll::default(), None);
        self.lay(cx.canvas, &cx.view);
        self.show_next(cx);
        self.repaint(Section::Calendar, cx);
    }

    /// A long day begins with the appointment that comes next.
    fn show_next(&mut self, cx: &mut Cx) {
        let next = calendar::next_plan(cx.view.state, self.day(&cx.view));
        let Some(area) = next.and_then(|id| self.place_of(&Spot::Plan(id))).map(|place| place.area) else { return };
        if self.plans.show(area.y + self.plans.at - SOFT, area.bottom() + self.plans.at + SOFT) {
            self.plans.at = self.plans.to;
            self.lay(cx.canvas, &cx.view);
        }
    }

    fn turn_month(&mut self, months: i64, cx: &mut Cx) {
        self.shown_month = Some(self.month(&cx.view).plus_months(months));
        self.renew(Section::Calendar, cx);
    }

    /// Takes the line that was written.
    fn add(&mut self, cx: &mut Cx) {
        if self.writes(&Spot::NewTodo) {
            if !self.todo.text().trim().is_empty() {
                cx.send(Command::AddTodo(self.todo.text().to_owned()));
                self.to_end = true;
            }
            self.todo = TextField::default();
            self.renew(Section::Notes, cx);
        } else if let Some(written) = calendar::read(self.plan.text(), cx.view.state.now, self.day(&cx.view)) {
            (self.shown_day, self.shown_month) = (Some(written.date), Some(written.date));
            let calendar::Written { date, begin, length, title } = written;
            cx.send(Command::AddPlan { date, begin, length, title });
            self.plan = TextField::default();
            self.show_day(cx);
        }
    }

    // Sliders.

    fn slide_to(&mut self, spot: &Spot, at: Point, cx: &mut Cx) {
        let Some(place) = self.place_of(spot) else { return };
        let part = ((at.x - place.area.x) / place.area.w.max(1.0)).clamp(0.0, 1.0);
        self.slide(spot, part, cx);
    }

    fn slide(&mut self, spot: &Spot, part: f32, cx: &mut Cx) {
        let sounds = &cx.view.state.sounds;
        // Whole percent, as they are shown.
        let volume = (part.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        match spot {
            Spot::Seek => {
                self.seeking = Some((part.clamp(0.0, 1.0), None));
                let strip = self.seek_strip(self.column(Section::Music));
                cx.orders.repaint_area(strip);
            }
            Spot::Volume => {
                if sounds.muted && volume > 0.0 {
                    cx.send(Command::Mute(false));
                }
                cx.send(Command::Volume(volume));
            }
            Spot::Voice(id) => {
                if volume > 0.0 && sounds.voices.iter().any(|voice| voice.id == *id && voice.muted) {
                    cx.send(Command::VoiceMute { id: id.clone(), muted: false });
                }
                cx.send(Command::VoiceVolume { id: id.clone(), volume });
            }
            _ => {}
        }
    }

    /// Tells the player where to go on.
    fn seek(&mut self, cx: &mut Cx) {
        if let (Some((part, None)), Some(song)) = (self.seeking, &cx.view.state.song) {
            self.seeking = Some((part, Some(cx.view.now + SOUGHT)));
            cx.wake_in(SOUGHT);
            cx.send(Command::Media(MediaWish::Seek(song.length.mul_f32(part))));
        }
    }

    fn slider_part(&self, spot: &Spot, view: &View) -> f32 {
        let sounds = &view.state.sounds;
        match spot {
            Spot::Volume => sounds.volume,
            Spot::Voice(id) => sounds.voices.iter().find(|voice| voice.id == *id).map_or(0.0, |voice| voice.volume),
            Spot::Seek => view
                .state
                .song
                .as_ref()
                .filter(|song| !song.length.is_zero())
                .map_or(0.0, |song| self.song_place(song, view.now).as_secs_f32() / song.length.as_secs_f32()),
            _ => 0.0,
        }
    }

    /// One step with the keys or the wheel, five seconds or two percent.
    fn nudge(&mut self, spot: &Spot, steps: f32, cx: &mut Cx) {
        let length = cx.view.state.song.as_ref().map_or(1.0, |song| song.length.as_secs_f32().max(1.0));
        let step = if *spot == Spot::Seek { 5.0 / length } else { 0.02 };
        let part = self.slider_part(spot, &cx.view) + step * steps;
        self.slide(spot, part, cx);
        self.seek(cx);
    }

    // Keys.

    fn go_to(&mut self, spot: Option<Spot>, cx: &mut Cx) {
        let Some(spot) = spot else { return };
        let before = self.focus.replace(spot.clone());
        self.by_keys = true;
        if let Some(area) = self.place_of(&spot).map(|place| place.area) {
            let list = match spot.row() {
                Spot::VoiceMute(_) | Spot::Voice(_) => Some(&mut self.voices),
                Spot::Clip(_) => Some(&mut self.clips),
                Spot::Todo(_) => Some(&mut self.todos),
                Spot::Plan(_) => Some(&mut self.plans),
                _ => None,
            };
            if let Some(list) = list
                && list.show(area.y + list.at - SOFT, area.bottom() + list.at + SOFT)
            {
                cx.wake_in(Duration::ZERO);
            }
        }
        for section in [before.as_ref().and_then(Spot::section), spot.section()] {
            match section {
                Some(section) => self.repaint(section, cx),
                None => cx.orders.repaint_area(self.place_of(&Spot::Handle).map(|place| place.area).unwrap_or_default()),
            }
        }
    }

    /// The first place of a section, or the one the design begins with.
    fn first_of(&self, section: Section) -> Option<Spot> {
        let first = |wanted: fn(&Spot) -> bool| {
            let mine = self.places.iter().filter(|place| place.spot.section() == Some(section));
            mine.map(|place| &place.spot).find(|spot| wanted(spot)).cloned()
        };
        let liked = match section {
            Section::Weather => first(|spot| matches!(spot, Spot::City | Spot::Again)),
            Section::Music => first(|spot| matches!(spot, Spot::Play)),
            Section::Clips => first(|spot| matches!(spot, Spot::Clip(_))),
            Section::Notes => first(|spot| matches!(spot, Spot::NewTodo)),
            Section::Calendar => {
                let day = self.shown_day.and_then(|day| self.place_of(&Spot::Day(day)));
                day.map(|place| place.spot.clone()).or_else(|| first(|spot| matches!(spot, Spot::Day(_))))
            }
        };
        liked.or_else(|| first(|_| true))
    }

    /// Goes to the next section, around at the ends with the handle in between.
    fn tab(&mut self, back: bool, cx: &mut Cx) {
        let here = match &self.focus {
            Some(spot) => spot.section().map_or(5, |section| section as usize),
            None => self.near.map_or(5, |near| near as usize + 5) % 6,
        };
        for step in 1..=6 {
            let index = if back { here + 6 - step } else { here + step } % 6;
            let spot = match Section::ALL.get(index) {
                Some(Section::Calendar) if self.shown_day.is_none() => Some(Spot::Day(cx.view.state.now.date))
                    .filter(|day| self.place_of(day).is_some())
                    .or_else(|| self.first_of(Section::Calendar)),
                Some(section) => self.first_of(*section),
                None => Some(Spot::Handle),
            };
            if spot.is_some() {
                return self.go_to(spot, cx);
            }
        }
    }

    fn walk(&mut self, way: Way, cx: &mut Cx) {
        let Some(place) = self.focus.as_ref().and_then(|spot| self.place_of(spot)) else {
            let section = self.near.or(section_of(cx.view.part)).unwrap_or(Section::Weather);
            return self.go_to(self.first_of(section), cx);
        };
        let spot = places::next(&self.places, place.area, way).map(|place| place.spot.clone());
        self.go_to(spot, cx);
    }

    /// Removes the row the keys are at, and goes on with its neighbour.
    fn remove(&mut self, cx: &mut Cx) -> bool {
        let Some(row) = self.focus.as_ref().map(Spot::row) else { return false };
        let button = match row {
            Spot::Clip(id) => Spot::RemoveClip(id),
            Spot::Todo(id) => Spot::RemoveTodo(id),
            Spot::Plan(id) => Spot::RemovePlan(id),
            _ => return false,
        };
        let Some(area) = self.place_of(&row).map(|place| place.area) else { return false };
        let alike = |way| {
            let next = places::next(&self.places, area, way).map(|place| place.spot.clone());
            next.filter(|spot| std::mem::discriminant(spot) == std::mem::discriminant(&row))
        };
        let neighbour = alike(Way::Down).or_else(|| alike(Way::Up)).or(match row {
            Spot::Todo(_) => Some(Spot::NewTodo),
            Spot::Plan(_) => Some(Spot::NewPlan),
            _ => None,
        });
        self.focus = neighbour;
        self.press(&button, cx);
        true
    }

    // Painting that several sections share.

    fn paint_heading(&self, canvas: &mut Canvas, view: &View, column: Rect, section: Section, words: &str) {
        let asked = section_of(view.part) == Some(section);
        let ink = if asked { view.desk.accent } else { view.desk.ink };
        paint_digits(canvas, words, Rect::new(column.x, column.y - 0.5, column.w, HEAD), TITLE, ink);
    }

    /// A few words at the right of a heading.
    fn paint_aside(&self, canvas: &mut Canvas, view: &View, column: Rect, words: &str) {
        let area = Rect::new(column.x, column.y + 1.3, column.w, HEAD);
        canvas.text(words, area, ASIDE.aligned(Align::Right), view.desk.ink_soft);
    }

    /// A button without a ground, which appears while its section is used.
    #[allow(clippy::too_many_arguments)]
    fn paint_quiet(
        &self,
        canvas: &mut Canvas,
        view: &View,
        area: Rect,
        spot: &Spot,
        words: &str,
        icon: Option<Icon>,
        hovered: bool,
    ) {
        parts::touch(canvas, area, SMALL_RADIUS, hovered, self.is_held(spot), view);
        let ink = if hovered { view.desk.ink } else { view.desk.ink_soft };
        let room = if icon.is_some() { 25.0 } else { 14.0 };
        canvas.text(words, Rect::new(area.x + 7.0, area.y, area.w - room + 1.0, area.h), WORDS, ink);
        if let Some(icon) = icon {
            parts::sign(canvas, icon, Rect::new(area.right() - 19.0, area.center().y - 6.5, 13.0, 13.0), ink);
        }
    }

    fn paint_focus(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let Some(spot) = self.focus.as_ref().filter(|_| self.by_keys && !self.is_writing()) else { return };
        let Some(place) = self.place_of(spot).filter(|place| !place.seen.is_empty()) else { return };
        let ring = match spot {
            Spot::Handle => place.area.centered(HANDLE.0 + 10.0, HANDLE.1 + 10.0),
            Spot::Day(_) => place.area.centered(DAY + 4.0, place.area.h + 2.0),
            Spot::Play => place.area.inset(-3.0, -3.0),
            Spot::Voice(_) | Spot::Volume | Spot::Seek => place.seen.centered(place.seen.w + 20.0, 24.0),
            _ => place.seen.inset(1.0, 1.0),
        };
        if !ring.overlap(area).is_empty() {
            let radius = if *spot == Spot::Play { ring.h / 2.0 } else { RADIUS };
            canvas.outline(ring, radius, RIM, view.desk.accent);
        }
    }
}

/// A short text in which the digits stand alone, because beside Korean letters they lose their equal widths.
fn paint_digits(canvas: &mut Canvas, words: &str, area: Rect, style: Style, ink: Color) {
    let mut left = 0.0;
    let mut rest = words;
    while let Some(first) = rest.chars().next() {
        let same = |letter: char| letter.is_ascii_digit() == first.is_ascii_digit() || letter == ':';
        let (run, after) = rest.split_at(rest.find(|letter| !same(letter)).unwrap_or(rest.len()));
        canvas.text(run, Rect::new(area.x + left, area.y, area.w - left, area.h), style, ink);
        let spaces = run.len() - run.trim_end().len();
        left += canvas.width(run.trim_end(), style) + canvas.advance(' ', style) * spaces as f32;
        rest = after;
    }
}

fn section_of(part: Part) -> Option<Section> {
    Some(match part {
        Part::Weather => Section::Weather,
        Part::Music => Section::Music,
        Part::Clips => Section::Clips,
        Part::Notes => Section::Notes,
        Part::Calendar => Section::Calendar,
        _ => return None,
    })
}

/// The line at the end of a list where something new is written.
fn paint_field(canvas: &mut Canvas, view: &View, field: &mut TextField, line: Rect, hint: &str, (writes, hovered): (bool, bool)) {
    let desk = view.desk;
    if writes || hovered {
        canvas.round(line, RADIUS, desk.fill);
    }
    let sign = Rect::new(line.x + 7.0, line.center().y - 8.0, 17.0, 17.0);
    parts::sign(canvas, Icon::Plus, sign, if writes { desk.accent } else { desk.ink_soft });
    let area = Rect::new(line.x + LINE_OUT + TASK_LEFT - 1.0, line.y + 0.5, line.w - LINE_OUT * 2.0 - TASK_LEFT - 1.0, line.h);
    if writes {
        parts::edit(canvas, field, area, TASK, hint, view);
        return;
    }
    // The press that begins writing already looks for its place in here.
    field.area = area;
    let words = if field.text().is_empty() { hint } else { field.text() };
    canvas.text(words, area, TASK, desk.ink_soft);
}

impl Panel for Sheet {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        // The cloth always hangs down, so with a bar at the lower edge it comes from the top of the screen.
        let top = if room.at_bottom { room.screen.y } else { room.bar.y };
        Rect::new(room.bar.x, top, room.bar.w, (LOWEST + BELOW).min(room.screen.bottom() - top))
    }

    fn manners(&self) -> Manners {
        Manners::SHEET
    }

    fn backdrop(&self, _: &View) -> Backdrop {
        // The wave cuts the whole body, the blurred desktop with it.
        Backdrop::Whole
    }

    fn layers(&mut self, cx: &mut Cx) {
        self.lay(cx.canvas, &cx.view);
        self.ground = None;
        self.paint_ground(cx);
        let desk = cx.desk;
        let dark = desk.theme.dark;
        let light = if dark { Color::rgb(0xBEF6DA).alpha(0.62) } else { desk.edge };
        let shade = if dark { Color::rgb(0x021012).alpha(0.62) } else { Color::rgb(0x0C3A2A).alpha(0.34) };
        cx.stage.hang(Sheet::wave_of(cx.area), Some((RIM, light)));
        cx.stage.shade_edge(EDGE_SHADE.0, EDGE_SHADE.1, shade);
        let size = (HANDLE.0 + HANDLE_ROOM * 2.0, HANDLE.1 + HANDLE_ROOM * 2.0);
        let handle = cx.stage.painted(cx.canvas, size.0, size.1, |canvas| {
            let area = Rect::new(HANDLE_ROOM, HANDLE_ROOM, HANDLE.0, HANDLE.1);
            let around = area.inset(-RIM, -RIM);
            let color = Color::rgb(0).alpha(if dark { 0.6 } else { 0.45 });
            canvas.shade(area, HANDLE_RADIUS, Shade { down: 8.0, blur: 18.0, grow: -4.0, color });
            canvas.round(area, HANDLE_RADIUS, desk.band);
            canvas.outline(around, HANDLE_RADIUS + RIM, RIM, light);
            parts::sign(canvas, Icon::Up, area.centered(17.0, 17.0), if dark { desk.accent } else { desk.ink });
        });
        cx.stage.above.add(&handle);
        self.handle = Some(handle);
        if cx.state.is_open(Screen::Sheet) {
            cx.stage.unfold(true, Duration::ZERO, self.handle.as_ref());
        }
    }

    fn opened(&mut self, cx: &mut Cx) {
        if cx.stage.openness() < 0.001 {
            cx.stage.content.move_to(Point { x: 0.0, y: -LIFT }, Motion::AT_ONCE);
            cx.stage.content.fade_to(0.0, Motion::AT_ONCE);
            (self.hour, self.shown_day, self.shown_month, self.unfolded) = (0, None, None, None);
            (self.voices, self.clips, self.todos, self.plans) = Default::default();
        }
        (self.pointer, self.hover, self.near, self.pressed, self.grab, self.seeking) = Default::default();
        (self.focus, self.by_keys) = ((cx.part == Part::Notes).then_some(Spot::NewTodo), false);
        cx.stage.unfold(true, Duration::from_millis(OPENS), self.handle.as_ref());
        self.settle_content(cx, OPENS);
        cx.send(Command::AskWeather);
        self.wait_for_weather(cx);
        self.lay(cx.canvas, &cx.view);
        self.show_next(cx);
        self.keep_time(cx);
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        let open = cx.stage.openness().clamp(0.0, 1.0);
        // What is folded already needs no time any more.
        let time = (CLOSES as f32 * (0.35 + 0.65 * open)) as u64;
        self.grab = None;
        cx.stage.unfold(false, Duration::from_millis(time), self.handle.as_ref());
        cx.stage.content.move_to(Point { x: 0.0, y: -LIFT }, Motion::new(time, Curve::LEAVE));
        cx.stage.content.fade_to(0.0, Motion::new(time / 2, Curve::EVEN).after(time / 10));
        Duration::from_millis(time)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Settings => {
                self.paint_ground(cx);
                self.lay(cx.canvas, &cx.view);
                cx.orders.repaint();
            }
            What::Weather | What::Network => {
                if what == What::Weather && cx.state.settings.city.is_some() && cx.state.weather.is_none() {
                    // A city was chosen, or the answer was none.
                    if self.weather_until.is_none() {
                        self.wait_for_weather(cx);
                    }
                }
                if what == What::Weather {
                    self.hour = 0;
                }
                self.renew(Section::Weather, cx);
            }
            What::Song => {
                if self.seeking.is_some_and(|(_, until)| until.is_some()) {
                    self.seeking = None;
                }
                self.renew(Section::Music, cx);
                self.keep_time(cx);
            }
            What::Sounds | What::Icons => self.renew(Section::Music, cx),
            What::Clips => self.renew(Section::Clips, cx),
            What::Notes => {
                self.lay(cx.canvas, &cx.view);
                if std::mem::take(&mut self.to_end) && self.todos.by(f32::MAX) {
                    cx.wake_in(Duration::ZERO);
                }
                self.repaint(Section::Notes, cx);
                self.repaint(Section::Calendar, cx);
            }
            What::Clock => self.renew(Section::Calendar, cx),
            _ => {}
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        self.keep_time(cx);
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        let needed = Section::ALL.map(|section| !self.bounds(section).overlap(area).is_empty());
        let [weather, music, clips, notes, calendar] = self.columns;
        if needed[0] {
            self.paint_weather(canvas, view, weather);
        }
        if needed[1] {
            self.paint_music(canvas, view, music, area);
        }
        if needed[2] {
            self.paint_clips(canvas, view, clips, area);
        }
        if needed[3] {
            self.paint_todos(canvas, view, notes, area);
        }
        if needed[4] {
            self.paint_calendar(canvas, view, calendar, area);
        }
        self.paint_focus(canvas, view, area);
    }

    fn holds(&self, at: Point) -> bool {
        let handle = self.place_of(&Spot::Handle).is_some_and(|place| place.area.contains(at));
        handle || self.wave.is_none_or(|wave| at.y < wave.height_at(at.x.clamp(0.0, wave.width), 1.0))
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) => {
                if let Some(spot) = self.grab.as_ref().map(|grab| grab.spot.clone()) {
                    cx.orders.cursor(Cursor::Hand);
                    match spot {
                        Spot::Handle => self.drag_handle(at, cx),
                        slider => self.slide_to(&slider, at, cx),
                    }
                    return;
                }
                self.point_to(Some(at), cx);
                match self.hover {
                    Some(Spot::NewTodo | Spot::NewPlan) => cx.orders.cursor(Cursor::Text),
                    Some(_) => cx.orders.cursor(Cursor::Hand),
                    None => {}
                }
            }
            Pointer::Down(at, Button::Left, _) => {
                self.point_to(Some(at), cx);
                let spot = self.hover.clone();
                let before = self.focus.take().and_then(|spot| spot.section());
                self.by_keys = false;
                before.into_iter().for_each(|section| self.repaint(section, cx));
                match &spot {
                    Some(Spot::NewTodo | Spot::NewPlan) => {
                        self.focus = spot.clone();
                        spot.iter().filter_map(Spot::section).for_each(|section| self.repaint(section, cx));
                    }
                    Some(held) if held.is_slider() || *held == Spot::Handle => {
                        let last = (at.y, cx.now);
                        self.grab = Some(Grab { spot: held.clone(), from: at, moved: false, last, speed: 0.0 });
                        self.slide_to(held, at, cx);
                    }
                    _ => {}
                }
                self.pressed = spot;
                self.repaint_spot(&self.pressed, cx);
            }
            Pointer::Up(at, Button::Left) => {
                let pressed = self.pressed.take();
                if self.grab.as_ref().is_some_and(|grab| grab.spot == Spot::Handle) {
                    self.drop_handle(cx);
                } else if self.grab.take().is_some() {
                    self.seek(cx);
                    self.point_to(Some(at), cx);
                    self.repaint(Section::Music, cx);
                } else if let Some(spot) = pressed {
                    self.repaint_spot(&Some(spot.clone()), cx);
                    if self.spot_at(at).as_ref() == Some(&spot) {
                        self.press(&spot, cx);
                    }
                }
            }
            Pointer::Wheel(at, notches) => {
                self.point_to(Some(at), cx);
                // A list of programs that has more below scrolls, so that no volume changes by accident.
                let turns = |spot: &Spot| *spot == Spot::Volume || matches!(spot, Spot::Voice(_)) && self.voices.most == 0.0;
                if let Some(slider) = self.hover.clone().filter(turns) {
                    return self.nudge(&slider, notches, cx);
                }
                let inside = |room: Rect| (room.x..room.right()).contains(&at.x) && at.y >= room.y - 8.0;
                let list = [&mut self.voices, &mut self.clips, &mut self.todos, &mut self.plans];
                if let Some(list) = list.into_iter().find(|list| inside(list.room)) {
                    if list.by(-notches * NOTCH) {
                        cx.wake_in(Duration::ZERO);
                    }
                } else if self.near == Some(Section::Calendar) {
                    self.wheel += notches;
                    let months = self.wheel.trunc();
                    if months != 0.0 {
                        self.wheel -= months;
                        self.turn_month(-months as i64, cx);
                    }
                }
            }
            Pointer::Leave => {
                self.pressed = None;
                if self.grab.as_ref().is_some_and(|grab| grab.spot == Spot::Handle) {
                    self.drop_handle(cx);
                } else if self.grab.take().is_some() {
                    self.seek(cx);
                }
                self.point_to(None, cx);
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let writing = self.is_writing();
        if mods.ctrl || mods.alt {
            return false;
        }
        match key {
            Key::Tab => self.tab(mods.shift, cx),
            Key::Enter if writing => self.add(cx),
            Key::Escape if writing => {
                let field = if self.writes(&Spot::NewTodo) { &mut self.todo } else { &mut self.plan };
                if field.text().is_empty() {
                    return false;
                }
                *field = TextField::default();
                self.edited(cx);
            }
            Key::Enter | Key::Space if !writing => {
                let Some(spot) = self.focus.clone() else { return false };
                self.press(&spot, cx);
            }
            Key::Left | Key::Right if writing => return false,
            Key::Left | Key::Right if self.focus.as_ref().is_some_and(Spot::is_slider) => {
                let Some(spot) = self.focus.clone() else { return false };
                self.nudge(&spot, if key == Key::Left { -1.0 } else { 1.0 }, cx);
            }
            Key::Left => self.walk(Way::Left, cx),
            Key::Right => self.walk(Way::Right, cx),
            Key::Up => self.walk(Way::Up, cx),
            Key::Down => self.walk(Way::Down, cx),
            Key::PageUp => self.turn_month(-1, cx),
            Key::PageDown => self.turn_month(1, cx),
            Key::Home if !writing => self.press(&Spot::Today, cx),
            Key::Delete if !writing => return self.remove(cx),
            _ => return false,
        }
        true
    }

    fn field(&mut self) -> Option<&mut TextField> {
        if self.writes(&Spot::NewTodo) {
            Some(&mut self.todo)
        } else if self.writes(&Spot::NewPlan) {
            Some(&mut self.plan)
        } else {
            None
        }
    }

    fn edited(&mut self, cx: &mut Cx) {
        if let Some(place) = self.focus.as_ref().and_then(|spot| self.place_of(spot)) {
            cx.orders.repaint_area(place.area.inset(-3.0, -2.0));
        }
        if self.writes(&Spot::NewPlan) {
            // The day and hour that were understood stand above the list.
            self.repaint(Section::Calendar, cx);
        }
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let named = |place: &Place| {
            let (name, role) = self.name(&place.spot, view)?;
            (!place.seen.is_empty()).then_some(Named { area: place.seen, name, role })
        };
        self.places.iter().filter_map(named).collect()
    }
}

impl Sheet {
    /// For programs that read the screen aloud.
    fn name(&self, spot: &Spot, view: &View) -> Option<(String, Role)> {
        let state = view.state;
        let sounds = &state.sounds;
        let voice = |id: &String| sounds.voices.iter().find(|voice| voice.id == *id);
        let clip = |id: &u64| state.clips.iter().find(|clip| clip.id == *id);
        let todo = |id: &u64| state.notes.todos.iter().find(|todo| todo.id == *id);
        let plan = |id: &u64| state.notes.plans.iter().find(|plan| plan.id == *id);
        let button = |name: &str| Some((name.to_owned(), Role::Button));
        let remove = |name: &str| Some((format!("{} {name}", either("지우기", "Remove")), Role::Button));
        let sound = either("소리", "Sound");
        match spot {
            Spot::City => {
                let city = state.settings.city.as_ref().map_or(String::new(), |city| format!(" {}", city.name));
                Some((format!("{}{city}", words::pick_city()), Role::Button))
            }
            Spot::Again => button(either("날씨 다시 불러오기", "Read the weather again")),
            Spot::Hour(index) => {
                let hour = state.weather.as_ref()?.hours.get(*index)?;
                let time = if *index == 0 { words::now().to_owned() } else { words::hour(hour.hour) };
                Some((format!("{time} {}° {}", hour.degrees, hour.sky.name()), Role::Entry(*index == self.hour)))
            }
            Spot::Previous => button(either("이전 곡", "Previous track")),
            Spot::Play => {
                let playing = state.song.as_ref().is_some_and(|song| song.playing);
                button(if playing { words::pause() } else { words::play() })
            }
            Spot::Next => button(either("다음 곡", "Next track")),
            Spot::Seek => Some((either("재생 위치", "Position").to_owned(), Role::Slider(self.slider_part(spot, view)))),
            Spot::Outputs => button(either("출력 장치 고르기", "Choose the output device")),
            Spot::Mute => Some((sound.to_owned(), Role::Switch(!sounds.muted))),
            Spot::Volume => Some((words::volume(sounds.volume, sounds.muted), Role::Slider(sounds.volume))),
            Spot::VoiceMute(id) => {
                let voice = voice(id)?;
                Some((format!("{} {sound}", voice.name), Role::Switch(!voice.muted)))
            }
            Spot::Voice(id) => {
                let voice = voice(id)?;
                Some((format!("{} {}", voice.name, words::volume(voice.volume, voice.muted)), Role::Slider(voice.volume)))
            }
            Spot::Clip(id) => {
                let clip = clip(id)?;
                Some((format!("{} {}", clips::kind_name(&clip.kind), clip.title), Role::Button))
            }
            Spot::PinClip(id) => {
                let clip = clip(id)?;
                Some((format!("{} {}", words::pin(), clip.title), Role::Switch(clip.pinned)))
            }
            Spot::RemoveClip(id) => remove(&clip(id)?.title),
            Spot::ClearClips => button(either("클립보드 비우기", "Clear the clipboard history")),
            Spot::Todo(id) => {
                let todo = todo(id)?;
                Some((todo.text.clone(), Role::Switch(todo.done)))
            }
            Spot::RemoveTodo(id) => remove(&todo(id)?.text),
            Spot::NewTodo => Some((either("할 일 적기", "Write a task").to_owned(), Role::Field(self.todo.text().to_owned()))),
            Spot::Today => button(either("오늘로 가기", "Go to today")),
            Spot::Month(step) => {
                button(if *step < 0 { either("지난달", "Previous month") } else { either("다음 달", "Next month") })
            }
            Spot::Day(date) => Some((words::day_long(*date), Role::Entry(*date == self.day(view)))),
            Spot::Plan(id) => {
                let plan = plan(id)?;
                let time = plan.begin.map_or(words::all_day().to_owned(), words::clock);
                Some((format!("{time} {}", plan.title), Role::Button))
            }
            Spot::RemovePlan(id) => remove(&plan(id)?.title),
            Spot::NewPlan => {
                Some((either("일정 적기", "Write an appointment").to_owned(), Role::Field(self.plan.text().to_owned())))
            }
            Spot::Handle => button(either("접기", "Fold up")),
        }
    }
}

#[cfg(test)]
mod tests;
