//! 가득 펼침. One pane below the bar with everything at a glance. A press on a part opens it in the same pane, as
//! columns that the green outline joins like the folders of Trellis.
//!
//! Here is what the pane answers to. Each part has a file of its own. The columns, the outline and the rail are in
//! columns.rs, vine.rs and rail.rs.

mod clips;
mod columns;
mod desks;
mod glance;
mod keys;
mod layout;
mod names;
mod notes;
pub(crate) mod pen;
mod places;
pub(super) mod plans;
mod player;
mod press;
mod rail;
mod scenery;
mod sky;
mod time;
mod vine;

use crate::panel::*;
use crate::parts;
use crate::scenery::Scene;
use crate::screens::find::Find;
use crate::state::{Command, Part, State, What};
use columns::Branch;
pub(super) use layout::PANE;
use layout::*;
use places::{Line, Place, Scroll, Section, Spot, Zone};
use std::any::Any;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellis_files::api::{Picture, ThumbnailKey};
use tsuta_index::Date;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::desk::BELOW_BAR;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::layers::{self, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::text_field::TextField;
use vine::Vine;

/// How much of a part can be seen when it begins to come in.
const FRESH: f32 = 0.3;

#[derive(Default)]
pub struct Sheet {
    frame: Frame,
    section: Section,
    find: Find,
    places: Vec<Place>,
    vine: Vine,

    /// What is chosen in each section, by its place in the first column and by the number of the entry.
    branch: [usize; 7],
    entry: [Option<u64>; 7],
    /// The row of the chosen entry, for the one that takes its place when it is gone.
    row: usize,
    branches: Vec<Branch>,
    entries: Vec<u64>,
    branch_scroll: Scroll,
    list: Scroll,
    voices: Scroll,

    pointer: Option<Point>,
    hover: Option<Spot>,
    /// The part under the pointer, which shows its smaller buttons.
    near: Option<Zone>,
    pressed: Option<Spot>,
    /// The slider that is dragged.
    grab: Option<Spot>,
    /// Where the keys are. A line that is written in has them as well.
    focus: Option<Spot>,
    /// Whether that place is marked, because the user got there with the keys.
    by_keys: bool,
    wheel: f32,

    new_todo: TextField,
    new_plan: TextField,
    original_event: Option<tsuta_agenda::Event>,
    todo: TextField,
    date: TextField,
    minute: TextField,
    memo: TextField,
    creating_memo: bool,
    title: TextField,
    when: TextField,
    /// The entry whose words are in the details.
    loaded: Option<u64>,
    /// The details contain editable fields.
    editing: bool,
    /// A field needs correcting before the entry can be saved.
    misread: bool,
    /// Something new was written and is chosen as soon as it is there. Its number is larger than this one.
    wanted: Option<u64>,

    /// The part of the song the user holds, until the player follows.
    seeking: Option<(f32, Option<Instant>)>,
    /// The second of the song that was painted last.
    second: u64,
    voice_name: f32,
    /// Copied again just now, until then.
    copied: Option<(u64, Instant)>,
    /// None for the present month and no other day.
    shown_month: Option<Date>,
    picked: Option<Date>,
    today: Option<Date>,
    weather_until: Option<Instant>,
    /// A city that was reached with the keys is asked for when they rest.
    city_at: Option<Instant>,
    /// The files whose small pictures were asked for, and what the disk knows about them.
    asked: Vec<(u64, PathBuf)>,
    faces: HashMap<u64, ThumbnailKey>,
    /// The file that is shown large.
    large: Option<PathBuf>,
    /// Pictures of the scenes at the size of the details. None while one is on its way.
    scenes: HashMap<Scene, Option<Arc<Picture>>>,
    /// Free and whole bytes of the drive with Windows.
    drive: Option<(u64, u64)>,
    glided: Option<Instant>,
    /// It was opened before, so its choices are worth keeping while it closes.
    was_open: bool,
    prepared: usize,
    next_column: Option<Instant>,
}

impl Sheet {
    /// Asks the state for the rows, lays everything out and lets the outline follow.
    fn arrange(&mut self, cx: &mut Cx, at_once: bool) {
        self.gather(&cx.view);
        self.lay(cx.canvas, &cx.view);
        self.join(cx, at_once, true);
    }

    /// Lays everything out anew. Comes after every change of what is shown.
    fn lay(&mut self, canvas: &mut Canvas, view: &View) {
        self.places.clear();
        self.today = Some(view.state.now.date);
        self.lay_rail(canvas, view);
        if self.section != Section::Glance {
            self.lay_columns(canvas, view);
            self.lay_foot(canvas, view);
        } else if !self.find.showing {
            self.lay_glance(canvas, view);
        }
        // What lies under the pointer may have moved away.
        self.hover = self.pointer.and_then(|at| self.spot_at(at));
        if self.focus.as_ref().is_some_and(|spot| self.place_of(spot).is_none()) {
            self.focus = None;
        }
    }

    fn put(&mut self, zone: Zone, spot: Spot, area: Rect) {
        self.places.push(Place { spot, zone, area, seen: area });
    }

    /// Something in a list, of which only a part can be seen.
    fn put_in(&mut self, zone: Zone, spot: Spot, area: Rect, room: Rect) {
        self.places.push(Place { spot, zone, area, seen: area.overlap(room) });
    }

    fn place_of(&self, spot: &Spot) -> Option<&Place> {
        self.places.iter().find(|place| place.spot == *spot)
    }

    fn area_of(&self, spot: &Spot) -> Option<Rect> {
        self.place_of(spot).map(|place| place.area)
    }

    fn spot_at(&self, at: Point) -> Option<Spot> {
        self.places.iter().find(|place| place.seen.contains(at)).map(|place| place.spot.clone())
    }

    fn zones(&self) -> &'static [Zone] {
        match self.section {
            Section::Glance if self.find.showing => &[],
            Section::Glance => &[Zone::Song, Zone::Voices, Zone::Clips, Zone::Notes, Zone::Month, Zone::Plans, Zone::Foot],
            _ => &[Zone::Branches, Zone::List, Zone::Details, Zone::Foot],
        }
    }

    /// The part of the window that belongs to a zone, with room for lines around its rows.
    fn bounds(&self, zone: Zone) -> Rect {
        let frame = &self.frame;
        let (top, middle, foot) = (frame.glance[0].y + 4.0, frame.second(), frame.foot.y - 2.0);
        let part = |column: usize, below: bool| {
            let area = frame.glance[column];
            let (from, until) = if below { (middle, foot) } else { (top, middle) };
            Rect::new(area.x - 11.0, from, area.w + 22.0, until - from)
        };
        match zone {
            Zone::Rail => Rect { w: frame.rail, ..frame.pane },
            Zone::Song => part(0, false),
            Zone::Voices => part(0, true),
            Zone::Clips => part(1, false),
            Zone::Notes => part(1, true),
            Zone::Month => part(2, false),
            Zone::Plans => part(2, true),
            Zone::Branches => frame.branches.inset(-2.0, -3.0),
            Zone::List => frame.list.inset(-2.0, -3.0),
            Zone::Details => frame.details.inset(-4.0, -3.0),
            Zone::Foot => {
                let area = frame.foot.inset(-11.0, -2.0);
                Rect { w: frame.pane.right() - 4.0 - area.x, ..area }
            }
        }
    }

    // What the pointer and the keys are at.

    fn is_hovered(&self, spot: &Spot) -> bool {
        self.grab.is_none() && self.hover.as_ref() == Some(spot) || self.by_keys && self.focus.as_ref() == Some(spot)
    }

    fn is_held(&self, spot: &Spot) -> bool {
        self.pressed.as_ref() == Some(spot) && self.hover.as_ref() == Some(spot)
    }

    /// How a button is to be painted.
    fn state_of(&self, spot: &Spot) -> (bool, bool) {
        (self.is_hovered(spot), self.is_held(spot))
    }

    /// Whether the row of a spot shows its smaller buttons.
    fn is_in_row(&self, row: &Spot) -> bool {
        let at = |spot: &Option<Spot>| spot.as_ref().is_some_and(|spot| spot.row() == *row);
        self.grab.is_none() && at(&self.hover) || self.by_keys && at(&self.focus)
    }

    /// Whether the pointer or the keys are in this zone.
    fn is_hot(&self, zone: Zone) -> bool {
        let keys = || self.focus.as_ref().filter(|_| self.by_keys).and_then(|spot| self.place_of(spot));
        self.near == Some(zone) || keys().is_some_and(|place| place.zone == zone)
    }

    fn writing(&self) -> Option<Line> {
        if let Some(Spot::Line(line)) = self.focus { Some(line) } else { None }
    }

    fn line(&mut self, line: Line) -> &mut TextField {
        match line {
            Line::NewTodo => &mut self.new_todo,
            Line::NewPlan => &mut self.new_plan,
            Line::Todo => &mut self.todo,
            Line::Date => &mut self.date,
            Line::Minute => &mut self.minute,
            Line::Memo => &mut self.memo,
            Line::Title => &mut self.title,
            Line::When => &mut self.when,
        }
    }

    // Painting again.

    fn repaint(&self, zone: Zone, cx: &mut Cx) {
        if zone == Zone::Rail {
            self.vine.paint_rail(cx, 0, |canvas, view| self.paint_rail_rows(canvas, view));
            self.vine.paint_rail(cx, 1, |canvas, view| self.paint_rail_sky(canvas, view));
        } else if self.zones().contains(&zone) {
            cx.orders.repaint_area(self.bounds(zone));
        }
    }

    fn repaint_columns(&self, cx: &mut Cx) {
        [Zone::Branches, Zone::List, Zone::Details].into_iter().for_each(|zone| self.repaint(zone, cx));
    }

    /// Lays out again and paints some zones.
    fn renew(&mut self, zones: &[Zone], cx: &mut Cx) {
        self.arrange(cx, false);
        zones.iter().for_each(|zone| self.repaint(*zone, cx));
    }

    /// Paints the row or button of a spot again.
    fn repaint_spot(&self, spot: &Option<Spot>, cx: &mut Cx) {
        let Some(row) = spot.as_ref().map(Spot::row) else { return };
        let Some(place) = self.place_of(&row).filter(|place| !place.seen.is_empty()) else { return };
        if place.zone == Zone::Rail {
            if self.by_keys {
                self.repaint(Zone::Rail, cx);
            }
            return;
        }
        let whole = match row {
            Spot::Clip(_) | Spot::Todo(_) => self.whole_row(place.seen),
            _ => place.seen,
        };
        cx.orders.repaint_area(whole.inset(-5.0, -3.0));
    }

    /// A row of the second column at a glance with the buttons at its end.
    fn whole_row(&self, row: Rect) -> Rect {
        Rect { w: self.frame.glance[1].right() + 8.0 - row.x, ..row }
    }

    fn point_to(&mut self, at: Option<Point>, cx: &mut Cx) {
        self.pointer = at;
        let near = at.and_then(|at| self.zones().iter().copied().find(|zone| self.bounds(*zone).contains(at)));
        let hover = at.and_then(|at| self.spot_at(at));
        if near != self.near {
            let before = std::mem::replace(&mut self.near, near);
            for zone in [before, near].into_iter().flatten().filter(|zone| matches!(zone, Zone::Voices | Zone::Month)) {
                self.repaint(zone, cx);
            }
        }
        if hover != self.hover {
            let before = std::mem::replace(&mut self.hover, hover);
            self.repaint_spot(&before, cx);
            self.repaint_spot(&self.hover, cx);
        }
        self.show_touch();
    }

    /// Moves the light ground to what is under the pointer.
    fn show_touch(&mut self) {
        let spot = self.hover.clone().filter(|_| self.grab.is_none());
        let area = spot.as_ref().and_then(|spot| self.touched(spot));
        self.vine.touch(area, spot.is_some_and(|spot| self.is_held(&spot)));
    }

    /// The ground of a spot under the pointer. Buttons with a ground of their own change that one.
    fn touched(&self, spot: &Spot) -> Option<Rect> {
        let place = self.place_of(&spot.row())?;
        // A row that is cut off at the end of its list has none.
        let row = |place: &Place| Some(place.area.inset(0.0, INSET)).filter(|area| area.overlap(place.seen).h > area.h - 1.0);
        match place.spot {
            Spot::Play | Spot::Deed(_) | Spot::Line(_) | Spot::PlayScenery => None,
            _ if place.spot.is_slider() => None,
            Spot::Entry(id) | Spot::Tick(id) if self.chosen() == Some(id) => None,
            Spot::Tick(id) => self.place_of(&Spot::Entry(id)).and_then(row),
            Spot::Clip(_) | Spot::Todo(_) => Some(self.whole_row(place.area).inset(0.0, INSET)),
            Spot::Plan(_) | Spot::Branch(_) | Spot::Entry(_) => row(place),
            Spot::Day(_) => Some(place.area.centered(place.area.w.min(28.0), place.area.h - 1.0)),
            _ => Some(place.area),
        }
    }

    /// Goes to another part. The frame and the rail stay, the outline grows into the new columns.
    fn open(&mut self, section: Section, cx: &mut Cx) {
        if self.find.showing {
            self.search(cx, Find::clear);
        }
        if section == self.section {
            return;
        }
        self.keep_note(cx);
        let foot_marked = self.is_hot(Zone::Foot);
        let before = std::mem::replace(&mut self.section, section);
        self.drop_lines();
        self.focus = self.focus.take().filter(|spot| matches!(spot, Spot::Rail(_)));
        (self.branch_scroll, self.list, self.row) = Default::default();
        let motion = Motion::new(110, Curve::SETTLE);
        self.vine.come_in(FRESH, motion);
        self.arrange(cx, false);
        self.show_choice(cx, true);
        self.fetch(cx);
        if self.by_keys && [before, section].contains(&Section::Sky) {
            // The line around the weather comes or goes.
            self.repaint(Zone::Rail, cx);
        } else {
            self.vine.paint_rail(cx, 0, |canvas, view| self.paint_rail_rows(canvas, view));
        }
        let pane = self.frame.pane;
        let from = pane.x + self.frame.rail;
        // Only the glance has a different foot. Song, volume and focus changes repaint it separately.
        let inset = if foot_marked || [before, section].contains(&Section::Glance) { 2.0 } else { FOOT_LINE + 2.0 };
        cx.orders.repaint_area(Rect::new(from, pane.y + 2.0, pane.right() - 2.0 - from, pane.h - inset - 2.0));
        // The new words come in from the side they belong to.
        let side = if section == Section::Glance { -6.0 } else { 6.0 };
        let content = &cx.stage.content;
        content.fade_to(FRESH, Motion::AT_ONCE);
        content.fade_to(1.0, motion);
        content.move_to(Point { x: side, y: 0.0 }, Motion::AT_ONCE);
        content.move_to(Point::default(), motion);
        self.show_touch();
    }

    /// Leaves the lines of the details. What stands in those for something new stays.
    fn drop_lines(&mut self) {
        self.creating_memo = false;
        self.original_event = None;
        (self.editing, self.misread, self.loaded) = (false, false, None);
    }

    /// After the opening animation, let DirectWrite shape one column between
    /// turns. The ordinary layout cache lasts until the sheet cools. A scratch
    /// sheet has no layers or orders and cannot change selection or load files.
    fn prepare_column(&mut self, cx: &mut Cx) {
        let Some(at) = self.next_column else { return };
        if cx.now < at {
            cx.orders.wake_at(at);
            return;
        }
        self.next_column = None;
        if cx.state.power.as_ref().is_some_and(|power| power.saving) {
            return;
        }
        let columns = [Zone::Branches, Zone::List, Zone::Details];
        let sections = &Section::ALL[1..];
        if !self.vine.is_moving() && self.grab.is_none() {
            let section = sections[self.prepared / columns.len()];
            if section != self.section {
                let zone = columns[self.prepared % columns.len()];
                let mut draft = Sheet { section, frame: self.frame, ..Default::default() };
                draft.gather(&cx.view);
                draft.lay_columns(cx.canvas, &cx.view);
                let stage = layers::Stage::without_window(&cx.canvas.device, cx.scale);
                stage.painted(cx.canvas, 1.0, 1.0, |canvas| {
                    draft.paint_zone(zone, canvas, &cx.view, cx.view.area);
                });
            }
            self.prepared += 1;
        }
        if self.prepared < sections.len() * columns.len() {
            let at = cx.now + Duration::from_millis(30);
            self.next_column = Some(at);
            cx.orders.wake_at(at);
        }
    }

    /// Asks workers for what the shown part needs.
    fn fetch(&mut self, cx: &mut Cx) {
        if self.find.showing {
            return;
        }
        match self.section {
            Section::Scenery => self.fetch_scene(cx),
            Section::Glance | Section::Clips => self.fetch_photos(cx),
            Section::Desks => self.fetch_day(cx),
            _ => {}
        }
        if self.section == Section::Glance && self.drive.is_none() {
            cx.orders.work(glance::drive);
        }
    }

    /// A key, a click on a chip or a late answer can each change what stands below the line.
    fn search<T>(&mut self, cx: &mut Cx, act: impl FnOnce(&mut Find, &mut Cx) -> T) -> T {
        let before = self.find.showing;
        let result = act(&mut self.find, cx);
        if self.find.showing != before {
            let ring = self.by_keys && matches!(self.focus, Some(Spot::Rail(_) | Spot::Gear | Spot::Power));
            (self.focus, self.by_keys, self.pressed, self.grab, self.near) = Default::default();
            self.lay(cx.canvas, &cx.view);
            self.show_touch();
            if ring {
                self.repaint(Zone::Rail, cx);
            }
            if self.find.showing {
                self.next_column = None;
            } else {
                self.fetch(cx);
                self.ask_for_faces(cx);
                self.keep_time(cx);
                if cx.state.calendars.connected() {
                    let month = self.shown_month.unwrap_or(cx.state.now.date);
                    cx.send(Command::Calendar(crate::calendars::Action::Month(month)));
                }
            }
        }
        result
    }
}

fn section_for(part: Part) -> Section {
    match part {
        Part::Clips => Section::Clips,
        Part::Notes => Section::Notes,
        Part::Calendar => Section::Plans,
        Part::Weather => Section::Sky,
        Part::Desks | Part::Day => Section::Desks,
        _ => Section::Glance,
    }
}

impl Panel for Sheet {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        let (width, height) = (PANE.0.min(free.w - BESIDE), PANE.1.min(free.h - BELOW));
        let y = if room.at_bottom { free.bottom() - BELOW_BAR - height } else { free.y + BELOW_BAR };
        parts::around(Rect::new(free.x + (free.w - width) / 2.0, y, width, height))
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn layers(&mut self, cx: &mut Cx) {
        self.frame = Frame::of(parts::inner(cx.view.area), cx.view.scale);
        let opening = !self.was_open && !cx.state.is_open(crate::screens::Screen::Sheet);
        if opening {
            self.section = section_for(cx.view.part);
        }
        let mut vine = Vine::default();
        vine.make(cx, self.frame, |canvas, view, half| {
            if half == 0 {
                self.paint_rail_rows(canvas, view);
            } else {
                self.paint_rail_sky(canvas, view);
            }
        });
        self.vine = vine;
        self.find.layers(self.frame.body(), cx);
        // A new window arranges its columns in opened, before its first picture.
        if !opening {
            self.arrange(cx, true);
        }
    }

    fn opened(&mut self, cx: &mut Cx) {
        let new = !self.was_open;
        if !self.vine.is_for(&Frame::of(parts::inner(cx.view.area), cx.view.scale)) {
            self.layers(cx);
        }
        self.search(cx, Find::reset);
        let hidden = !self.was_open || cx.stage.all.opacity(layers::now()) < 0.001;
        let section = section_for(cx.view.part);
        let fresh_rail = new && self.section == section;
        parts::appear(cx.stage);
        if hidden {
            (self.branch, self.entry, self.shown_month, self.picked) = Default::default();
            (self.pointer, self.hover, self.near, self.pressed, self.grab, self.seeking) = Default::default();
            (self.voices, self.branch_scroll, self.list, self.row) = Default::default();
            (self.section, self.focus, self.by_keys, self.wheel) = (section, None, false, 0.0);
            self.drop_lines();
            self.vine.forget();
            self.vine.touch(None, false);
            self.arrange(cx, true);
            self.show_choice(cx, true);
            if !matches!(cx.view.part, Part::Run | Part::Search) {
                self.fetch(cx);
            }
        } else {
            self.open(section, cx);
        }
        if new {
            let at = cx.now + Duration::from_millis(250);
            self.next_column = Some(at);
            cx.orders.wake_at(at);
        }
        self.was_open = true;
        match cx.view.part {
            Part::Search => self.search(cx, Find::show),
            Part::Run => self.search(cx, Find::run),
            _ => {}
        }
        if cx.view.part == Part::Notes {
            (self.focus, self.by_keys) = (Some(Spot::Line(Line::NewTodo)), false);
            self.lay(cx.canvas, &cx.view);
        }
        cx.send(Command::AskWeather);
        if cx.state.session.real {
            cx.send(Command::System(crate::session::Action::ReadPower));
        }
        self.wait_for_weather(cx);
        self.keep_time(cx);
        if hidden && !fresh_rail {
            self.repaint(Zone::Rail, cx);
        }
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.find.closing();
        self.keep_note(cx);
        self.next_column = None;
        self.grab = None;
        parts::vanish(cx.stage)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if self.find.showing {
            self.search(cx, |find, cx| find.changed(what, cx));
        }
        match what {
            What::Settings => {
                self.vine.paint_glass(cx);
                self.renew(&[Zone::Rail], cx);
                cx.orders.repaint();
            }
            What::Weather | What::Network => {
                let waits = cx.view.state.settings.city.is_some() && cx.view.state.weather.is_none();
                if what == What::Weather && waits && self.weather_until.is_none() {
                    self.wait_for_weather(cx);
                }
                self.renew(&[Zone::Rail], cx);
                if self.section == Section::Sky {
                    self.repaint_columns(cx);
                }
            }
            What::Song => {
                if self.seeking.is_some_and(|(_, until)| until.is_some()) {
                    self.seeking = None;
                }
                self.lay(cx.canvas, &cx.view);
                self.repaint(Zone::Song, cx);
                self.repaint(Zone::Foot, cx);
                self.keep_time(cx);
            }
            What::Sounds => {
                self.lay(cx.canvas, &cx.view);
                self.repaint(if self.section == Section::Glance { Zone::Voices } else { Zone::Foot }, cx);
            }
            What::Clips => {
                self.renew(&[Zone::Rail, Zone::Clips], cx);
                if self.section == Section::Clips {
                    self.repaint_columns(cx);
                }
                self.fetch(cx);
            }
            What::Notes => {
                if self.editing
                    && self.section == Section::Plans
                    && self.original_event.is_some()
                    && self.loaded.is_some_and(|id| cx.state.calendars.event(id).is_none())
                {
                    cx.send(Command::Say(crate::words::calendar_trouble(tsuta_agenda::Trouble::Gone).into()));
                }
                if !self.editing {
                    self.loaded = None;
                }
                self.renew(&[Zone::Rail, Zone::Notes, Zone::Month, Zone::Plans, Zone::Foot], cx);
                if matches!(self.section, Section::Notes | Section::Plans) {
                    self.show_choice(cx, false);
                    self.repaint_columns(cx);
                }
            }
            What::Desks | What::Day => {
                self.renew(&[Zone::Rail], cx);
                if self.section == Section::Desks {
                    self.repaint_columns(cx);
                }
            }
            What::Scenery => {
                let before = self.branch[Section::Scenery.index()];
                self.renew(&[Zone::Rail], cx);
                if self.section == Section::Scenery {
                    self.repaint(Zone::List, cx);
                    self.repaint(Zone::Details, cx);
                    if before != self.branch[Section::Scenery.index()] {
                        self.repaint(Zone::Branches, cx);
                        self.fetch_scene(cx);
                    }
                }
            }
            What::Icons => self.renew(&[Zone::Voices, Zone::List, Zone::Details], cx),
            What::Files => self.renew(&[Zone::Clips, Zone::List, Zone::Details], cx),
            What::Clock => self.renew(&[Zone::Rail, Zone::Month, Zone::Plans, Zone::Foot, Zone::List, Zone::Details], cx),
            _ => {}
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        if self.find.showing {
            self.find.woke(cx);
        }
        self.keep_time(cx);
        self.prepare_column(cx);
    }

    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        match result.downcast::<glance::Drive>() {
            Ok(drive) => {
                self.drive = drive.0;
                self.repaint(Zone::Foot, cx);
            }
            Err(result) => match result.downcast::<scenery::Drawn>() {
                Ok(scene) => {
                    self.scenes.insert(scene.0, scene.1);
                    self.repaint(Zone::Details, cx);
                }
                Err(result) => match result.downcast::<clips::Seen>() {
                    Ok(seen) => self.seen(*seen, cx),
                    Err(result) if self.find.showing => self.find.done(result, cx),
                    _ => {}
                },
            },
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        if self.section == Section::Glance {
            self.find.paint(canvas, area, view);
            if self.find.showing {
                return;
            }
            let line = self.frame.glance[0];
            pen::hairline(canvas, view, line.x, line.y, self.frame.glance[2].right() - line.x);
        }
        for zone in self.zones() {
            if !self.bounds(*zone).overlap(area).is_empty() {
                self.paint_zone(*zone, canvas, view, area);
            }
        }
        self.paint_focus(canvas, view, area);
    }

    fn holds(&self, at: Point) -> bool {
        self.frame.pane.contains(at)
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        if self.section == Section::Glance {
            let header = Rect { h: SEARCH, ..self.frame.body() };
            if self.find.showing {
                self.search(cx, |find, cx| find.pointer(pointer, cx));
                match pointer {
                    Pointer::Move(at) if at.x >= header.x => return self.point_to(None, cx),
                    Pointer::Down(at, ..) | Pointer::Up(at, _) | Pointer::Wheel(at, _) if at.x >= header.x => return,
                    _ => {}
                }
            } else if let Pointer::Down(at, Button::Left, _) = pointer
                && header.contains(at)
            {
                return self.search(cx, Find::show);
            }
            if let Pointer::Move(at) = pointer
                && header.contains(at)
            {
                cx.orders.cursor(Cursor::Text);
            }
        }
        match pointer {
            Pointer::Move(at) => {
                if let Some(slider) = self.grab.clone() {
                    cx.orders.cursor(Cursor::Hand);
                    return self.slide_to(&slider, at, cx);
                }
                self.point_to(Some(at), cx);
                match self.hover {
                    Some(Spot::Line(_)) => cx.orders.cursor(Cursor::Text),
                    Some(_) => cx.orders.cursor(Cursor::Hand),
                    None => {}
                }
            }
            Pointer::Down(at, Button::Left, clicks) => self.push(at, clicks, cx),
            Pointer::Up(at, Button::Left) => {
                let pressed = self.pressed.take();
                if let Some(slider) = self.grab.take() {
                    self.seek(cx);
                    self.point_to(Some(at), cx);
                    self.repaint_spot(&Some(slider), cx);
                } else if let Some(spot) = pressed {
                    self.repaint_spot(&Some(spot.clone()), cx);
                    self.show_touch();
                    if self.spot_at(at).as_ref() == Some(&spot) {
                        self.press(&spot, cx);
                    }
                }
            }
            Pointer::Wheel(at, notches) => {
                self.point_to(Some(at), cx);
                self.roll(at, notches, cx);
            }
            Pointer::Leave => {
                self.pressed = None;
                if self.grab.take().is_some() {
                    self.seek(cx);
                }
                self.point_to(None, cx);
            }
            _ => {}
        }
    }

    fn confirming(&self) -> bool {
        self.find.confirming()
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        if self.find.showing {
            if mods.ctrl && !mods.alt && matches!(key, Key::Letter('1'..='7')) {
                self.search(cx, Find::clear);
            } else {
                return self.search(cx, |find, cx| find.key(key, mods, cx));
            }
        } else if self.section == Section::Glance && key == Key::Down && mods == Mods::default() && self.focus.is_none() {
            self.search(cx, Find::show);
            return true;
        }
        self.answer(key, mods, cx)
    }

    fn field(&mut self) -> Option<&mut TextField> {
        if self.section == Section::Glance {
            return Some(self.find.field());
        }
        let line = self.writing()?;
        Some(self.line(line))
    }

    fn edited(&mut self, cx: &mut Cx) {
        if self.section == Section::Glance {
            return self.search(cx, Find::edited);
        }
        self.misread = false;
        match self.writing() {
            Some(Line::NewTodo | Line::NewPlan) => self.repaint_spot(&self.focus, cx),
            _ => self.repaint(Zone::Details, cx),
        }
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let named = |place: &Place| {
            let (name, role) = self.name(&place.spot, view)?;
            (!place.seen.is_empty()).then_some(Named { area: place.seen, name, role })
        };
        let mut names = if self.section == Section::Glance { self.find.names(view) } else { Vec::new() };
        names.extend(self.places.iter().filter_map(named));
        names
    }

    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        // The free space of this PC has no place in a picture.
        if step != "drive" {
            return self.find.showing && self.find.demo(step, cx);
        }
        self.drive = Some((412 << 30, 1_873 << 30));
        self.repaint(Zone::Foot, cx);
        true
    }
}

#[cfg(test)]
mod tests;
