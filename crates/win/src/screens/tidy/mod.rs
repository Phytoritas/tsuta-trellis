//! 창 정리. A board under the bar with layouts for the open windows. The small pictures show the real windows, pointing
//! at one shows the places over the screen, and pressing it puts the windows there.

/// Layout. Every size, space, radius and rim of the board and of the places over the screen, in units of the drawing.
/// The rest of the screen follows from these numbers.
mod layout {
    use tsuta_ui::canvas::{Align, Style, Weight};
    use tsuta_ui::desk::ROW_RADIUS;
    use tsuta_ui::geometry::Rect;

    /// The whole board, with the curves where it meets the bar.
    pub const WIDTH: f32 = 1036.0;
    /// Everything on the board is centred in this height.
    pub const HEIGHT: f32 = 146.0;
    /// How far the pane widens where it meets the bar, and its lower corners.
    pub const FLARE: f32 = 18.0;
    pub const CORNER: f32 = 14.0;
    /// The part with the name, which hangs from the middle of the pane. Half its width at the lower end, in the middle
    /// of its curves and at the pane.
    pub const TONGUE: f32 = 23.0;
    pub const TONGUE_HALF: (f32, f32, f32) = (48.0, 70.0, 92.0);
    pub const TONGUE_SIGN: f32 = 13.0;
    /// The line around the pane.
    pub const RIM: f32 = 1.0;
    /// How far down the shadow falls, how soft and how strong it is, and the room for it beside and below the pane.
    pub const SHADOW: (f32, f32, f32) = (8.0, 24.0, 0.42);
    pub const SIDE: f32 = 20.0;
    pub const BELOW: f32 = 40.0;
    /// The ring around what was chosen with the keys.
    pub const FOCUS: f32 = 2.0;

    /// From the edge to the first layout.
    pub const LEFT: f32 = 32.0;
    /// One layout with its name, and the least width on narrow screens.
    pub const TILE: (f32, f32) = (182.0, 118.0);
    pub const NARROW: f32 = 96.0;
    pub const BAND_RADIUS: f32 = 10.0;
    /// The small picture in it. The width is what it leaves free at both sides together.
    pub const SMALL: Rect = Rect::new(9.0, 13.75, 18.0, 70.0);
    pub const SMALL_RADIUS: f32 = 6.0;
    /// The line around it, and around the one in use.
    pub const SMALL_RIM: (f32, f32) = (1.0, 2.0);
    /// The line with the name, below the picture.
    pub const NAME_SPACE: f32 = 6.5;
    pub const NAME_HEIGHT: f32 = 22.5;
    /// The small buttons at its ends.
    pub const CHIP: f32 = 22.0;
    pub const CHIP_RADIUS: f32 = 6.0;
    pub const CHIP_SIGN: f32 = 15.0;

    /// Room between the edge of a small picture and the screen in it.
    pub const EDGE: (f32, f32) = (7.0, 3.0);
    /// The windows in it, and the line around one that stays on top.
    pub const MINI_RADIUS: f32 = 2.3;
    pub const MINI_RIM: f32 = 0.9;
    pub const MINI_PINNED: f32 = 1.4;
    pub const MINI_ICON: f32 = 22.0;

    /// The part with the switches, and the space before the line in front of it and behind the switches.
    pub const TOOLS: f32 = 222.0;
    pub const AROUND: (f32, f32) = (16.0, 20.0);
    /// From the line to the signs.
    pub const TOOLS_SPACE: f32 = 21.0;
    /// The height of a row, and from one to the next.
    pub const ROW: (f32, f32) = (46.0, 52.0);
    /// What lights up under the pointer goes so far beyond the row, and leaves so much of its height free.
    pub const ROW_TOUCH: (f32, f32) = (8.0, 3.0);
    pub const ROW_CORNER: f32 = ROW_RADIUS;
    /// The sign of a row, and from it to the words.
    pub const SIGN: f32 = 19.0;
    pub const SIGN_SPACE: f32 = 12.0;
    pub const SWITCH: (f32, f32) = (34.0, 20.0);
    pub const KNOB_SPACE: f32 = 3.0;

    pub const NAME: Style = Style::new(15.5, Weight::Semibold).tracked(-0.025).tabular();
    /// The size of the names under narrow pictures.
    pub const NAME_NARROW: f32 = 13.0;
    pub const TONGUE_NAME: Style = Style::new(13.5, Weight::Semibold).tracked(-0.012);

    /// The places over the screen. Their line, corners, how much they cover, and the same for a window that stays.
    pub const PLACE_RIM: f32 = 2.5;
    pub const PLACE_RADIUS: f32 = 11.0;
    pub const PLACE_COVERS: f32 = 0.88;
    pub const PLACE_HELD: f32 = 0.5;
    /// How much the rest of the screen steps back.
    pub const VEIL: f32 = 0.34;
    pub const PLACE_ICON: f32 = 46.0;
    /// The icon with its words.
    pub const PLACE_WORDS: (f32, f32) = (260.0, 86.0);
    pub const PLACE_NAME: Style = Style::new(17.0, Weight::Semibold).tracked(-0.025).aligned(Align::Center);
    pub const PLACE_MORE: f32 = 13.0;
}

mod facts;
mod landing;
mod paint;
mod plan;
mod small;

pub use landing::Landing;

use crate::menu::{Item, Menu};
use crate::panel::*;
use crate::screens::Screen;
use crate::state::{Command, Part as Begin, State, What};
use crate::words;
use facts::{Facts, Known, Wall};
use landing::{Place, Places};
use plan::{COUNT, Part, Plan};
use small::{Live, Mini, shrunk};
use std::any::Any;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use tsuta_shell::tidy::{Layout, Smallest, WIDE_SHARE, frames_with};
use tsuta_shell::{Rect as Pixels, WindowId, pixels};
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;

const LAYOUTS: [Layout; COUNT] = [Layout::Halves, Layout::Wide, Layout::Columns, Layout::Middle];
const WIDE: usize = 1;
const MIDDLE: usize = 3;
/// The space between windows, as the engine keeps it.
const GAP: i32 = 12;
const OPENS: u64 = 450;
const CLOSES: u64 = 300;
/// The living pictures come when the board stands still, because Windows does not move them along.
const LIVE_COMES: Duration = Duration::from_millis(150);
const PICTURE: Duration = Duration::from_millis(16);
/// Windows need a moment to go to their places.
const SETTLED: Duration = Duration::from_millis(350);
/// How much of the width the main window can take in the wide layout.
const SHARES: (f32, f32) = (0.5, 0.8);
const STEP: f32 = 0.02;

thread_local! {
    /// The small wallpaper stays when the board is gone, so that the next one has it from the first picture on.
    static WALL: RefCell<Option<Wall>> = const { RefCell::new(None) };
}

/// A switch whose knob is moved by Windows.
struct Switch {
    on: Layer,
    knobs: [Layer; 2],
    area: Rect,
}

impl Switch {
    fn new(area: Rect, cx: &mut Cx) -> Switch {
        let side = area.h - layout::KNOB_SPACE * 2.0;
        let on = cx.stage.plate(area.w, area.h, area.h / 2.0, cx.desk.chosen);
        on.move_to(Point { x: area.x, y: area.y }, Motion::AT_ONCE);
        let knobs = [cx.desk.ink_soft, Color::rgb(0xFFFFFF)].map(|color| cx.stage.plate(side, side, side / 2.0, color));
        cx.stage.above.add(&on);
        knobs.iter().for_each(|knob| cx.stage.above.add(knob));
        Switch { on, knobs, area }
    }

    /// None when there is nothing to switch.
    fn turn(&self, on: Option<bool>, motion: Motion) {
        let area = self.area;
        let space = layout::KNOB_SPACE;
        let x = if on == Some(true) { area.right() - area.h + space } else { area.x + space };
        self.on.fade_to(if on == Some(true) { 1.0 } else { 0.0 }, motion);
        self.knobs.iter().for_each(|knob| knob.move_to(Point { x, y: area.y + space }, motion));
        self.knobs[0].fade_to(
            if on == Some(false) {
                1.0
            } else if on.is_none() {
                0.35
            } else {
                0.0
            },
            motion,
        );
        self.knobs[1].fade_to(if on == Some(true) { 1.0 } else { 0.0 }, motion);
    }
}

#[derive(Default)]
pub struct Tidy {
    open: bool,
    /// It was seen since its layers were made.
    begun: bool,
    /// The windows of the layouts, the main window first.
    windows: Vec<WindowId>,
    /// Those on top of all others, which no layout moves.
    pinned: Vec<WindowId>,
    /// Those of stronger programs, which stay where they are.
    held: Vec<WindowId>,
    /// The work area of the monitor with these windows, in pixels of the screen, and its resolution.
    work: Pixels,
    dpi: u32,
    /// Where the area begins that the places are shown in.
    origin: (i32, i32),
    /// The area on the monitor of the board, when it is known.
    area: Option<Rect>,
    /// Counted from 1, when it is another monitor than that of the board.
    other_monitor: Option<usize>,
    /// Whether the main window stands on the right side, and its share in the wide layout.
    main: (bool, Option<f32>),
    frames: [Vec<Pixels>; COUNT],
    /// The layout the engine is working out now.
    asked: Option<usize>,
    facts: Facts,
    chosen: Option<usize>,
    /// The layout that was used last, as the state had it.
    used: Option<Layout>,
    undo: usize,
    over: Option<Part>,
    pressed: Option<Part>,
    /// Chosen with the keys.
    focus: Option<Part>,
    /// The main window is being made larger or smaller.
    dragging: bool,
    /// The layout whose places are shown over the screen.
    shown: Option<usize>,
    live: Live,
    live_from: Option<Instant>,
    look_at: Option<Instant>,
    band: Option<Layer>,
    entries: Vec<Layer>,
    switches: Vec<Switch>,
    /// Where the pane is, for the question whether something lies at a place.
    shape: Option<Plan>,
}

fn plan(view: &View) -> Plan {
    Plan::new(view.area, view.room.at_bottom)
}

fn name_of(layout: usize) -> &'static str {
    match layout {
        0 => words::either("반반 나누기", "Halves"),
        WIDE => words::either("넓게 펼치기", "Wide"),
        2 => words::either("세 칸 배치", "Columns"),
        _ => words::either("가운데로 모으기", "Centered"),
    }
}

fn share_words(share: f32) -> String {
    format!("{} {}%", words::either("주 창", "Main"), words::percent(share))
}

fn scaled(area: Rect, scale: f32) -> Pixels {
    let pixel = |length: f32| (length * scale).round() as i32;
    Pixels { left: pixel(area.x), top: pixel(area.y), right: pixel(area.right()), bottom: pixel(area.bottom()) }
}

impl Tidy {
    // What is shown.

    /// Takes the windows over from the state. Returns whether they are other ones.
    fn read(&mut self, state: &State) -> bool {
        let tidying = &state.tidying;
        let is_there = |window: &&WindowId| {
            let open = state.apps.iter().flat_map(|app| &app.windows).find(|open| open.id == **window);
            open.is_some_and(|open| !open.minimized)
        };
        let pinned: Vec<WindowId> = tidying.on_top.iter().filter(is_there).copied().collect();
        let moves = |window: &&WindowId| is_there(window) && !pinned.contains(window);
        let windows: Vec<WindowId> = tidying.windows.iter().filter(moves).copied().collect();
        let held: Vec<WindowId> = tidying.held.iter().filter(moves).copied().collect();
        let differs = (&windows, &pinned, &held) != (&self.windows, &self.pinned, &self.held);
        (self.windows, self.pinned, self.held) = (windows, pinned, held);
        differs
    }

    /// The monitor the windows are on.
    fn monitor(&self, view: &View) -> isize {
        let first = self.windows.first().or(self.held.first()).or(self.pinned.first());
        let open = first.and_then(|first| {
            view.state.apps.iter().flat_map(|app| &app.windows).find(|open| open.id == *first).map(|open| open.monitor)
        });
        open.unwrap_or(view.room.monitor)
    }

    /// Works out all places at once. The engine corrects them afterwards, because only it knows how small a window
    /// can get.
    fn reckon(&mut self, view: &View) {
        let monitors = &self.facts.monitors;
        let monitor = self.monitor(view);
        let at = |handle| monitors.iter().position(|one| one.handle == handle);
        if let (Some(place), Some(own)) = (at(monitor), at(view.room.monitor)) {
            let (target, own) = (&monitors[place], &monitors[own]);
            (self.work, self.dpi, self.origin) = (target.work, target.dpi, (target.work.left, target.work.top));
            let part = |length: i32| length as f32 / view.scale;
            let (x, y) = (target.work.left - own.area.left, target.work.top - own.area.top);
            self.area = Some(Rect::new(part(x), part(y), part(target.work.width()), part(target.work.height())));
            self.other_monitor = (monitor != view.room.monitor).then_some(place + 1);
        } else {
            // Pictures have no window and no monitor. Their windows stand below the bar.
            let work = if view.window.0 == 0 { view.room.free() } else { view.room.work };
            let corner = scaled(view.room.work, view.scale);
            (self.work, self.dpi) = (scaled(work, view.scale), (96.0 * view.scale).round() as u32);
            (self.origin, self.area, self.other_monitor) = ((corner.left, corner.top), None, None);
        }
        let smallest = vec![Smallest::default(); self.windows.len()];
        let gap = pixels(GAP, self.dpi);
        self.frames = LAYOUTS.map(|layout| frames_with(layout, self.work, gap, self.main.0, self.main.1, &smallest));
    }

    fn known(&self, window: WindowId) -> Option<&Known> {
        self.facts.windows.iter().find(|known| known.window == window)
    }

    /// Where the windows will really stand. One that cannot change its size stands in the middle of its frame.
    fn places(&self, layout: usize) -> Vec<(WindowId, Pixels)> {
        let place = |(window, frame): (&WindowId, &Pixels)| match self.known(*window) {
            Some(known) if known.fixed => {
                let (width, height) = (known.place.width(), known.place.height());
                let left = frame.left + (frame.width() - width) / 2;
                (*window, Pixels::new(left, frame.top + (frame.height() - height) / 2, width, height))
            }
            _ => (*window, *frame),
        };
        self.windows.iter().zip(&self.frames[layout]).map(place).collect()
    }

    /// The windows that stay, behind all others.
    fn staying(&self) -> impl Iterator<Item = (WindowId, Pixels)> {
        self.held.iter().filter_map(|window| self.known(*window)).map(|known| (known.window, known.place))
    }

    /// The place of a window on top. Before it is known, it is one at the lower end of the main window.
    fn pin_place(&self, window: WindowId, layout: usize) -> Pixels {
        if let Some(known) = self.known(window) {
            return known.place;
        }
        let main = self.frames[layout].first().copied().unwrap_or(self.work);
        let part = if main.width() * 5 < self.work.width() * 2 { 0.1275 } else { 0.1875 };
        let width = (self.work.width() as f32 * part) as i32;
        let out = self.work.width() * if layout == MIDDLE { -26 } else { 38 } / 1600;
        let bottom = main.bottom + self.work.height() * 26 / 856;
        Pixels::new(main.right + out - width, bottom - width * 2 / 3, width, width * 2 / 3).kept_in(&self.work)
    }

    /// The windows of a small picture, within its entry.
    fn minis(&self, layout: usize, plan: &Plan) -> Vec<Mini> {
        let into = plan.small();
        let small = |place: Pixels| shrunk(self.work, place.shared(&self.work), into);
        let places: Vec<_> =
            self.places(layout).into_iter().chain(self.staying()).map(|(window, place)| (window, small(place))).collect();
        let pinned: Vec<_> = self.pinned.iter().map(|window| (*window, small(self.pin_place(*window, layout)))).collect();
        small::stacked(&places, &pinned).into_iter().filter(|mini| mini.area.w > 1.0 && mini.area.h > 1.0).collect()
    }

    /// The border between the main window and the others in the small picture of the wide layout, within its entry.
    fn border(&self, plan: &Plan) -> Option<Rect> {
        let frames = &self.frames[WIDE];
        let (main, other) = (frames.first()?, frames.get(1)?);
        let between = if self.main.0 { (other.right, main.left) } else { (main.right, other.left) };
        if between.0 > between.1 {
            return None;
        }
        let small = shrunk(self.work, Pixels { left: between.0, right: between.1, ..self.work }, plan.small());
        Some(Rect::new(small.center().x - 5.0, small.y, 10.0, small.h))
    }

    fn share(&self) -> f32 {
        self.main.1.unwrap_or(WIDE_SHARE)
    }

    /// Whether the windows stand as this layout would put them. Terminals and others that only take certain sizes
    /// come close to it.
    fn stands(&self, layout: usize) -> bool {
        let near = pixels(36, self.dpi);
        let places = self.places(layout);
        let fits = |(window, place): &(WindowId, Pixels)| {
            self.known(*window).is_some_and(|known| {
                let sides = |area: Pixels| [area.left, area.top, area.right, area.bottom];
                sides(known.place).iter().zip(sides(*place)).all(|(one, other)| (one - other).abs() <= near)
            })
        };
        !places.is_empty() && places.iter().all(fits)
    }

    /// The window the first switch is for.
    fn pin_target(&self) -> Option<WindowId> {
        self.pinned.first().or(self.windows.first()).copied()
    }

    /// The entry with the button for taking back.
    fn undo_entry(&self) -> Option<usize> {
        let used = || LAYOUTS.iter().position(|layout| Some(*layout) == self.used);
        (self.undo > 0).then(|| self.chosen.or_else(used)).flatten()
    }

    // Changes.

    fn ask(&mut self, layout: usize, cx: &mut Cx) {
        self.asked = Some(layout);
        cx.send(Command::TryLayout(LAYOUTS[layout]));
    }

    /// Other windows, another side or another monitor. Everything that shows them is made anew.
    fn renew(&mut self, cx: &mut Cx) {
        self.reckon(&cx.view);
        if self.windows.is_empty() {
            self.choose(None, Motion::new(200, Curve::EVEN), cx);
        }
        self.draw_entries(cx);
        self.show_live(cx);
        cx.orders.repaint();
        self.turn(cx);
        if self.shown.is_some() {
            self.guide(true, cx);
        }
        if cx.window.0 != 0 && !self.windows.is_empty() {
            self.ask(0, cx);
        }
    }

    fn draw_entry(&self, index: usize, cx: &mut Cx) {
        let view = cx.view;
        if let Some(layer) = self.entries.get(index) {
            cx.stage.paint_again(layer, cx.canvas, |canvas| self.paint_entry(canvas, index, &view));
        }
    }

    fn draw_entries(&self, cx: &mut Cx) {
        (0..COUNT).for_each(|index| self.draw_entry(index, cx));
    }

    fn show_live(&mut self, cx: &Cx) {
        if self.live_from.is_none() || cx.window.0 == 0 {
            return;
        }
        let plan = plan(&cx.view);
        let of_entry = |index: usize| {
            let corner = plan.entry(index);
            let moved = move |mini: Mini| Mini {
                area: mini.area.moved(corner.x, corner.y),
                free: mini.free.moved(corner.x, corner.y),
                ..mini
            };
            self.minis(index, &plan).into_iter().map(moved)
        };
        let minis: Vec<Mini> = (0..COUNT).flat_map(of_entry).collect();
        self.live.show(cx.window, cx.scale, &minis);
    }

    fn choose(&mut self, layout: Option<usize>, motion: Motion, cx: &mut Cx) {
        let before = std::mem::replace(&mut self.chosen, layout);
        if let Some(band) = &self.band {
            if let Some(layout) = layout {
                let entry = plan(&cx.view).entry(layout);
                // It does not come from where it was seen long ago.
                let way = if before.is_some() { motion } else { Motion::AT_ONCE };
                band.move_to(Point { x: entry.x, y: entry.y }, way);
            }
            band.fade_to(
                if layout.is_some() { 1.0 } else { 0.0 },
                Motion { time: motion.time.min(Duration::from_millis(200)), ..motion },
            );
        }
        if before != layout {
            self.draw_entries(cx);
        }
    }

    fn turn(&self, cx: &Cx) {
        let motion = if self.begun { Motion::new(200, Curve::EVEN) } else { Motion::AT_ONCE };
        let pin = self.pin_target().map(|window| self.pinned.contains(&window));
        for (switch, on) in self.switches.iter().zip([pin, Some(cx.state.tidying.sharing)]) {
            switch.turn(on, motion);
        }
    }

    /// Asks Windows for the windows, the monitors and the wallpaper.
    fn look(&self, cx: &mut Cx) {
        if cx.window.0 == 0 {
            return;
        }
        let small = plan(&cx.view).small();
        let size = ((small.w * cx.scale).round() as u32, (small.h * cx.scale).round() as u32);
        let windows: Vec<WindowId> = self.windows.iter().chain(&self.pinned).chain(&self.held).copied().collect();
        let (monitor, known) = (self.monitor(&cx.view), WALL.with(|own| own.borrow().clone()));
        cx.orders.work(move || facts::read(&windows, monitor, size, known.as_ref()));
    }

    fn look_soon(&mut self, cx: &mut Cx) {
        self.look_at = Some(cx.now + SETTLED);
        cx.wake_in(SETTLED);
    }

    /// Shows the places of the layout that is pointed at, or takes them away.
    fn guide(&mut self, anew: bool, cx: &mut Cx) {
        let part = if self.dragging { Some(Part::Share) } else { self.over.or(self.focus) };
        let layout = part.and_then(Part::layout).filter(|layout| {
            let stands = self.chosen == Some(*layout) && part != Some(Part::Share);
            !self.windows.is_empty() && !stands
        });
        let Some(layout) = layout else {
            if self.shown.take().is_some() {
                cx.send(Command::Close(Screen::Landing));
            }
            return;
        };
        if self.shown.replace(layout) == Some(layout) && !anew {
            return;
        }
        let part = |length: i32| length as f32 / cx.scale;
        let mut places: Vec<Place> = Vec::new();
        // Those that stay lie below the places, because the others come to the front.
        let going = self.places(layout).into_iter().map(|(window, place)| (window, place, false));
        for (window, place, held) in going.chain(self.staying().map(|(window, place)| (window, place, true))) {
            let (x, y) = (place.left - self.origin.0, place.top - self.origin.1);
            let area = Rect::new(part(x), part(y), part(place.width()), part(place.height()));
            match places.iter_mut().find(|known| known.area == area && !held) {
                Some(known) => known.behind += 1,
                None => places.push(Place { window, area, behind: 0, held }),
            }
        }
        let zoom = self.dpi as f32 / 96.0 / cx.scale;
        let board = self.other_monitor.is_none().then(|| {
            let (own, room) = (plan::place(&cx.view.room), &cx.view.room);
            let area = self.area.unwrap_or(room.work);
            plan(&cx.view).body().moved(own.x - area.x, own.y - area.y)
        });
        landing::set(Places { area: self.area, zoom, places, board, at_once: self.dragging });
        cx.send(Command::Open(Screen::Landing, Begin::Usual));
    }

    fn point(&mut self, over: Option<Part>, cx: &mut Cx) {
        let before = std::mem::replace(&mut self.over, over);
        if before != over {
            self.show_marks([before, over], cx);
            self.guide(false, cx);
        }
    }

    fn focus_on(&mut self, focus: Option<Part>, cx: &mut Cx) {
        let before = std::mem::replace(&mut self.focus, focus);
        if before != focus {
            self.show_marks([before, focus], cx);
            self.guide(false, cx);
        }
    }

    /// Paints what looks different when it is pointed at.
    fn show_marks(&self, parts: [Option<Part>; 2], cx: &mut Cx) {
        let undo = self.undo_entry();
        let entry = |part: Part| if part == Part::Undo { undo } else { part.layout() };
        let mut entries = parts.map(|part| part.and_then(entry));
        if entries[0] == entries[1] {
            entries[0] = None;
        }
        entries.into_iter().flatten().for_each(|index| self.draw_entry(index, cx));
        for part in parts.into_iter().flatten().filter(|part| entry(*part).is_none()) {
            let area = Self::area_of(part, &plan(&cx.view));
            cx.orders.repaint_area(area.inset(-12.0, -4.0));
        }
    }

    // Parts.

    /// Only for parts that lie in the window itself. Those of an entry are given by [Tidy::part_area].
    fn area_of(part: Part, plan: &Plan) -> Rect {
        match part {
            Part::Pin => {
                let row = plan.row(0);
                Rect { y: row.y, h: row.h, ..plan.switch(0).inset(-8.0, 0.0) }
            }
            Part::Pins => {
                let row = plan.row(0);
                Rect { w: row.w - layout::SWITCH.0 - 8.0, ..row }
            }
            Part::Hide => plan.row(1),
            _ => plan.tongue(),
        }
    }

    fn part_area(&self, part: Part, plan: &Plan) -> Rect {
        let within = |index: usize, area: Rect| {
            let entry = plan.entry(index);
            area.moved(entry.x, entry.y)
        };
        match part {
            Part::Layout(index) => plan.entry(index),
            Part::Swap(index) => within(index, plan.chip(false)),
            Part::Share => within(WIDE, self.border(plan).unwrap_or_default()),
            Part::Undo => within(self.undo_entry().unwrap_or(0), plan.chip(true)),
            other => Self::area_of(other, plan),
        }
    }

    /// Everything that can be used now, the smaller parts before those they lie on.
    fn parts(&self, plan: &Plan) -> Vec<Part> {
        let mut parts = Vec::new();
        if !self.windows.is_empty() {
            if self.border(plan).is_some() {
                parts.push(Part::Share);
            }
            if self.undo_entry().is_some() {
                parts.push(Part::Undo);
            }
            if self.windows.len() > 1 {
                parts.extend((0..MIDDLE).map(Part::Swap));
            }
            parts.extend((0..COUNT).map(Part::Layout));
        }
        if self.pin_target().is_some() {
            parts.push(Part::Pin);
            parts.push(if self.windows.len() + self.pinned.len() > 1 { Part::Pins } else { Part::Pin });
            parts.dedup();
        }
        parts.extend([Part::Hide, Part::Fold]);
        parts
    }

    fn part_at(&self, at: Point, plan: &Plan) -> Option<Part> {
        let single = self.windows.len() + self.pinned.len() == 1;
        let found = self.parts(plan).into_iter().find(|part| self.part_area(*part, plan).contains(at));
        // With one window the whole row is its switch.
        found.or((single && plan.row(0).contains(at)).then_some(Part::Pin))
    }

    /// The order of the Tab key.
    fn stops(&self, plan: &Plan) -> Vec<Part> {
        let parts = self.parts(plan);
        // The button of a layout comes right after it, and can be seen only while the layout is chosen.
        let swap = self.focus.and_then(Part::layout);
        let of_layout = |index| [Some(Part::Layout(index)), (swap == Some(index)).then_some(Part::Swap(index))];
        let rest = [Part::Undo, Part::Pin, Part::Pins, Part::Hide, Part::Fold].map(Some);
        let all = (0..COUNT).flat_map(of_layout).chain(rest);
        all.flatten().filter(|part| parts.contains(part)).collect()
    }

    fn press(&mut self, part: Part, cx: &mut Cx) {
        match part {
            Part::Layout(layout) => self.arrange(layout, cx),
            Part::Share => self.arrange(WIDE, cx),
            Part::Swap(layout) => self.main_to(!self.main.0, Some(layout), cx),
            Part::Undo => self.take_back(cx),
            Part::Pin => {
                if let Some(window) = self.pin_target() {
                    cx.send(Command::KeepOnTop(window, !self.pinned.contains(&window)));
                }
            }
            Part::Pins => self.show_pins(cx),
            Part::Hide => cx.send(Command::Share(!cx.view.state.tidying.sharing)),
            Part::Fold => cx.orders.close(),
        }
    }

    /// Puts the main window on the other side. When the windows stand in this layout, they go there at once.
    fn main_to(&mut self, right: bool, layout: Option<usize>, cx: &mut Cx) {
        if right == self.main.0 {
            return;
        }
        cx.send(Command::MainRight(right));
        if let Some(layout) = layout.filter(|layout| self.chosen == Some(*layout)) {
            cx.send(Command::Arrange(LAYOUTS[layout]));
            self.look_soon(cx);
        }
    }

    fn arrange(&mut self, layout: usize, cx: &mut Cx) {
        if self.windows.is_empty() {
            return;
        }
        cx.send(Command::Arrange(LAYOUTS[layout]));
        self.choose(Some(layout), Motion::new(450, Curve::SETTLE), cx);
        self.guide(false, cx);
        self.look_soon(cx);
    }

    fn take_back(&mut self, cx: &mut Cx) {
        if cx.view.state.tidying.undo > 0 {
            cx.send(Command::UndoArrange);
            self.choose(None, Motion::new(200, Curve::EVEN), cx);
            self.look_soon(cx);
        }
    }

    /// A list of all windows, with a tick at those that are kept on top.
    fn show_pins(&self, cx: &mut Cx) {
        let state = cx.view.state;
        let item = |window: &WindowId| {
            let on = self.pinned.contains(window);
            let title = state.title(*window);
            // Stronger programs do not let themselves be changed.
            if self.held.contains(window) {
                return Item::note(title);
            }
            Item::new(title, None, Command::KeepOnTop(*window, !on)).ticked(on)
        };
        let items = self.pinned.iter().chain(&self.windows).chain(&self.held).map(item).collect();
        cx.orders.from(Self::area_of(Part::Pins, &plan(&cx.view)));
        cx.send(Command::Menu(Menu { items }));
    }

    /// Gives the main window another share. The usual one is easy to find again.
    fn set_share(&mut self, share: f32, cx: &mut Cx) {
        let share = (share.clamp(SHARES.0, SHARES.1) * 100.0).round() / 100.0;
        let share = ((share - WIDE_SHARE).abs() > 0.012).then_some(share);
        if self.main.1 != share {
            self.main.1 = share;
            self.reckon(&cx.view);
            self.draw_entry(WIDE, cx);
            self.show_live(cx);
            self.guide(true, cx);
        }
    }

    fn share_at(&self, x: f32, plan: &Plan) -> f32 {
        let gap = pixels(GAP, self.dpi);
        let area = shrunk(self.work, self.work.inset(gap), plan.small()).moved(plan.entry(WIDE).x, 0.0);
        let width = if self.main.0 { area.right() - x } else { x - area.x };
        width / area.w
    }

    fn step(&mut self, by: isize, cx: &mut Cx) {
        let stops = self.stops(&plan(&cx.view));
        let count = stops.len() as isize;
        let known = self.focus.and_then(|focus| stops.iter().position(|part| *part == focus));
        let start = match known {
            Some(place) => (place as isize + by).rem_euclid(count),
            // The first key begins at the layout in use.
            None => {
                self.chosen.and_then(|chosen| stops.iter().position(|part| *part == Part::Layout(chosen))).unwrap_or(0) as isize
            }
        };
        self.focus_on(Some(stops[start as usize]), cx);
    }
}

impl Panel for Tidy {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        plan::place(room)
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        Backdrop::Shape(plan(view).outline())
    }

    fn layers(&mut self, cx: &mut Cx) {
        let (view, plan) = (cx.view, plan(&cx.view));
        self.read(view.state);
        let tidying = &view.state.tidying;
        (self.main, self.undo) = ((tidying.main_right, tidying.main_share), tidying.undo);
        if !self.begun {
            self.used = tidying.layout;
            self.chosen = LAYOUTS.iter().position(|layout| Some(*layout) == self.used && !self.windows.is_empty());
        }
        self.shape = Some(plan);
        self.reckon(&view);
        let (w, h) = plan.tile();
        let band = cx.stage.plate(w, h, layout::BAND_RADIUS, cx.desk.band);
        cx.stage.above.add(&band);
        self.band = Some(band);
        self.entries.clear();
        for index in 0..COUNT {
            let layer = cx.stage.painted(cx.canvas, w, h, |canvas| self.paint_entry(canvas, index, &view));
            let entry = plan.entry(index);
            layer.move_to(Point { x: entry.x, y: entry.y }, Motion::AT_ONCE);
            cx.stage.above.add(&layer);
            self.entries.push(layer);
        }
        self.switches = (0..2).map(|row| Switch::new(plan.switch(row), cx)).collect();
        self.begun = false;
        self.turn(cx);
        self.choose(self.chosen, Motion::AT_ONCE, cx);
        self.begun = self.open;
    }

    fn opened(&mut self, cx: &mut Cx) {
        if self.read(cx.view.state) || self.main != (cx.state.tidying.main_right, cx.state.tidying.main_share) {
            self.main = (cx.state.tidying.main_right, cx.state.tidying.main_share);
            self.reckon(&cx.view);
            self.draw_entries(cx);
        }
        if !self.begun {
            cx.stage.all.move_to(plan(&cx.view).folded(), Motion::AT_ONCE);
        }
        (self.open, self.begun) = (true, true);
        (self.over, self.pressed, self.focus, self.dragging, self.shown) = (None, None, None, false, None);
        cx.stage.all.move_to(Point::default(), Motion::new(OPENS, Curve::SETTLE));
        self.turn(cx);
        cx.orders.repaint();
        self.look(cx);
        if cx.window.0 != 0 {
            if !self.windows.is_empty() {
                self.ask(0, cx);
            }
            let still = Duration::from_millis(OPENS);
            self.live.clear();
            self.live_from = Some(cx.now + still);
            cx.wake_in(still);
        }
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.open = false;
        self.live.clear();
        (self.live_from, self.look_at, self.asked) = (None, None, None);
        if self.shown.take().is_some() {
            cx.send(Command::Close(Screen::Landing));
        }
        cx.stage.all.move_to(plan(&cx.view).folded(), Motion::new(CLOSES, Curve::LEAVE));
        Duration::from_millis(CLOSES)
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        self.paint_pane(canvas, view);
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let plan = plan(&cx.view);
        match pointer {
            Pointer::Move(at) if self.dragging => {
                cx.orders.cursor(Cursor::Sideways);
                self.set_share(self.share_at(at.x, &plan), cx);
            }
            Pointer::Move(at) => {
                let over = self.part_at(at, &plan);
                if over.is_some() && over != self.over {
                    self.focus_on(None, cx);
                }
                self.point(over, cx);
                match over {
                    Some(Part::Share) => cx.orders.cursor(Cursor::Sideways),
                    Some(_) => cx.orders.cursor(Cursor::Hand),
                    None => {}
                }
            }
            Pointer::Down(at, button, _) => {
                let part = self.part_at(at, &plan);
                self.point(part, cx);
                self.pressed = part;
                if part == Some(Part::Share) && button == Button::Left {
                    self.dragging = true;
                    self.guide(true, cx);
                }
                self.show_marks([part, None], cx);
            }
            Pointer::Up(at, button) => {
                let pressed = self.pressed.take();
                let part = self.part_at(at, &plan);
                if std::mem::take(&mut self.dragging) {
                    cx.send(Command::MainShare(self.main.1));
                    self.over = part;
                    self.arrange(WIDE, cx);
                    self.draw_entry(WIDE, cx);
                } else if let Some(part) = part.filter(|part| pressed == Some(*part)) {
                    match (button, part) {
                        (Button::Left, part) => self.press(part, cx),
                        (Button::Right, Part::Pin | Part::Pins) => self.show_pins(cx),
                        _ => {}
                    }
                }
                self.show_marks([pressed, None], cx);
            }
            Pointer::Wheel(at, notches) => {
                let wide = self.part_at(at, &plan).and_then(Part::layout) == Some(WIDE);
                if wide && self.border(&plan).is_some() {
                    self.set_share(self.share() + notches * STEP, cx);
                    cx.send(Command::MainShare(self.main.1));
                }
            }
            Pointer::Leave => {
                if std::mem::take(&mut self.dragging) {
                    // Something else took the pointer, so nothing was decided.
                    self.main.1 = cx.state.tidying.main_share;
                    self.reckon(&cx.view);
                    self.draw_entry(WIDE, cx);
                    self.show_live(cx);
                }
                self.pressed = None;
                self.point(None, cx);
            }
        }
    }

    fn holds(&self, at: Point) -> bool {
        self.shape.is_none_or(|plan| plan.holds(at))
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let layout = self.focus.and_then(Part::layout).filter(|_| !self.windows.is_empty());
        match key {
            Key::Letter('Z') if mods.ctrl => self.take_back(cx),
            Key::Left | Key::Right if mods.ctrl => self.main_to(key == Key::Right, layout, cx),
            Key::Left | Key::Right if mods.shift && layout == Some(WIDE) => {
                // The border goes where the arrow shows.
                let grows = (key == Key::Right) != self.main.0;
                self.set_share(self.share() + if grows { STEP } else { -STEP }, cx);
                cx.send(Command::MainShare(self.main.1));
                self.guide(true, cx);
            }
            Key::Tab => self.step(if mods.shift { -1 } else { 1 }, cx),
            Key::Right => self.step(1, cx),
            Key::Left => self.step(-1, cx),
            Key::Down | Key::Up => {
                let next = match (self.focus, key) {
                    (Some(Part::Pin | Part::Pins), Key::Down) => Part::Hide,
                    (Some(Part::Hide), Key::Up) if self.pin_target().is_some() => Part::Pin,
                    (Some(Part::Fold), Key::Up) | (None, _) => return self.start_again(cx),
                    (_, Key::Down) => Part::Fold,
                    _ => return true,
                };
                self.focus_on(Some(next), cx);
            }
            Key::Enter | Key::Space => {
                let Some(part) = self.focus else { return false };
                self.press(part, cx);
            }
            _ => return false,
        }
        true
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Windows => {
                if self.read(cx.view.state) {
                    self.renew(cx);
                    self.look(cx);
                } else {
                    // The name of a program can have come.
                    cx.orders.repaint_area(plan(&cx.view).row(0));
                }
            }
            What::Icons => {
                self.draw_entries(cx);
                cx.orders.repaint_area(plan(&cx.view).row(0));
            }
            What::Tidying => self.tidying_changed(cx),
            What::Settings => cx.orders.repaint(),
            _ => {}
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        if self.look_at.is_some_and(|time| time <= cx.now) {
            self.look_at = None;
            self.look(cx);
        }
        if let Some(from) = self.live_from {
            if from <= cx.now {
                self.show_live(cx);
                let part = (cx.now - from).as_secs_f32() / LIVE_COMES.as_secs_f32();
                self.live.fade_to(part.min(1.0));
                if part < 1.0 {
                    cx.wake_in(PICTURE);
                }
            } else {
                cx.orders.wake_at(from);
            }
        }
        if let Some(time) = self.look_at {
            cx.orders.wake_at(time);
        }
    }

    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        let Ok(mut facts) = result.downcast::<Facts>() else { return };
        let wall = facts.wall.take();
        let new_wall = wall.is_some();
        if new_wall {
            WALL.with(|own| *own.borrow_mut() = wall);
        }
        let known = std::mem::replace(&mut self.facts, *facts);
        let before = (self.work, self.other_monitor);
        let answered = self.frames.clone();
        self.reckon(&cx.view);
        let same = before == (self.work, self.other_monitor);
        if same {
            // What the engine worked out is still right.
            self.frames = answered;
        }
        let stands = (0..COUNT).filter(|layout| self.stands(*layout));
        let chosen = stands.min_by_key(|layout| Some(*layout) != self.chosen);
        if cx.state.tidying.windows.iter().any(|window| self.known(*window).is_some()) && chosen != self.chosen {
            self.choose(chosen, Motion::new(200, Curve::EVEN), cx);
        }
        if new_wall || !same || known.windows != self.facts.windows {
            self.draw_entries(cx);
            self.show_live(cx);
        }
        if !same {
            cx.orders.repaint();
            if !self.windows.is_empty() {
                self.ask(0, cx);
            }
        }
        if self.shown.is_some() {
            self.guide(true, cx);
        }
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let plan = plan(view);
        let state = view.state;
        let mut parts = self.parts(&plan);
        // The same place has one name, so the whole row stands for its switch.
        parts.dedup();
        let name = |part: Part| {
            let (name, role) = match part {
                Part::Layout(layout) => (name_of(layout).to_owned(), Role::Entry(self.chosen == Some(layout))),
                Part::Swap(layout) => {
                    let words = words::either("주 창을 다른 쪽으로", "Main window to the other side");
                    (format!("{}, {words}", name_of(layout)), Role::Button)
                }
                Part::Share => {
                    let part = (self.share() - SHARES.0) / (SHARES.1 - SHARES.0);
                    (share_words(self.share()), Role::Slider(part))
                }
                Part::Undo => (words::either("창 배치 되돌리기", "Take the window layout back").to_owned(), Role::Button),
                Part::Pin => {
                    let window = self.pin_target().unwrap_or_default();
                    let words = words::either("위에 고정", "on top");
                    (format!("{} {words}", state.title(window)), Role::Switch(self.pinned.contains(&window)))
                }
                Part::Pins => (words::either("위에 고정할 창 고르기", "Choose windows to keep on top").to_owned(), Role::Button),
                Part::Hide => (words::share().to_owned(), Role::Switch(state.tidying.sharing)),
                Part::Fold => (words::either("창 정리 접기", "Fold the board").to_owned(), Role::Button),
            };
            Named { area: self.part_area(part, &plan), name, role }
        };
        parts.into_iter().map(name).collect()
    }

    /// wall:file shows another desktop, windows:7,5 arranges these, held:2 and fixed:2 give the window with this number
    /// such a state.
    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        let (name, rest) = step.split_once(':').unwrap_or((step, ""));
        match name {
            "wall" => {
                let small = plan(&cx.view).small();
                let size = ((small.w * cx.scale) as u32, (small.h * cx.scale) as u32);
                let picture = std::fs::read(rest).ok().and_then(|bytes| crate::assets::decoded(&bytes, Some(size)).ok());
                let Some(picture) = picture else { return false };
                WALL.with(|own| *own.borrow_mut() = Some(Wall { picture, made_from: (rest.into(), None, size) }));
            }
            "held" | "fixed" => {
                let Ok(number) = rest.parse() else { return false };
                let part = |length: i32, part: f32| (length as f32 * part) as i32;
                let (w, h) = (self.work.width(), self.work.height());
                let place =
                    Pixels::new(self.work.left + part(w, 0.05), self.work.top + part(h, 0.4), part(w, 0.3), part(h, 0.45));
                let window = WindowId(number);
                self.facts.windows.push(Known { window, place, fixed: name == "fixed" });
                if name == "held" {
                    self.windows.retain(|known| *known != window);
                    self.held.push(window);
                    self.renew(cx);
                }
            }
            "windows" => {
                self.windows = rest.split(',').filter_map(|number| number.parse().ok().map(WindowId)).collect();
                self.pinned.clear();
                self.renew(cx);
            }
            _ => return false,
        }
        self.draw_entries(cx);
        self.guide(true, cx);
        true
    }
}

impl Tidy {
    fn start_again(&mut self, cx: &mut Cx) -> bool {
        self.focus = None;
        self.step(0, cx);
        true
    }

    fn tidying_changed(&mut self, cx: &mut Cx) {
        let tidying = &cx.view.state.tidying;
        // The answer to a question. One about other windows or another monitor comes too late.
        if let Some((layout, frames)) = &tidying.frames
            && let Some(index) = LAYOUTS.iter().position(|known| known == layout)
        {
            let fits = frames.len() == self.windows.len() && frames.iter().all(|frame| self.work.contains(frame));
            if fits && !self.dragging && cx.window.0 != 0 && self.frames[index] != *frames {
                self.frames[index] = frames.clone();
                self.draw_entry(index, cx);
                self.show_live(cx);
                if self.shown == Some(index) {
                    self.guide(true, cx);
                }
            }
            if self.asked == Some(index) {
                self.asked = None;
                if index + 1 < COUNT {
                    self.ask(index + 1, cx);
                }
            }
        }
        let main = (tidying.main_right, tidying.main_share);
        let others = self.read(cx.view.state);
        if (others || main != self.main) && !self.dragging {
            self.main = main;
            self.renew(cx);
        }
        if others {
            self.look(cx);
        }
        // Somebody else can have used a layout, for example the search line.
        if tidying.layout != self.used {
            self.used = tidying.layout;
            let layout = LAYOUTS.iter().position(|layout| Some(*layout) == self.used && !self.windows.is_empty());
            if layout != self.chosen {
                self.choose(layout, Motion::new(450, Curve::SETTLE), cx);
            }
        }
        if tidying.undo != self.undo {
            let before = self.undo_entry();
            self.undo = tidying.undo;
            let entries = [before, self.undo_entry()];
            entries.into_iter().flatten().for_each(|index| self.draw_entry(index, cx));
        }
        self.turn(cx);
    }
}

#[cfg(test)]
mod tests;
