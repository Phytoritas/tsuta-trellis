//! 두고 간 책상 and 오늘의 덩굴 in one screen. Desks that were put away with a picture of their windows, and the day as a
//! vine of pieces of work. Both are parts of one floating pane and change places in it.

mod day;
mod desks;
mod faces;
mod layout;
mod mini;
mod note;
mod phrases;
mod pictures;
mod sample;
mod view;

#[cfg(test)]
mod tests;

pub use view::day_view;

use crate::panel::*;
use crate::parts;
use crate::state::{Command, Part, State, What};
use layout::*;
use pictures::Pictures;
use std::any::Any;
use std::time::Duration;
use tsuta_ui::canvas::{Align, Canvas, Shade, Style, Weight};
use tsuta_ui::desk::PANE_RADIUS;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::text_field::TextField;
use tsuta_ui::theme::Desk;

/// The layers of a part come and go so fast when the other one is shown.
const COMES: u64 = 140;
const GOES: u64 = 70;
/// What takes longest is made so many milliseconds after the first picture, which is still almost invisible then.
const LATER: u64 = 12;

/// Everything that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    // Both parts, which are also the way from one to the other.
    Desks,
    Today,
    // Desks.
    Save,
    Title,
    Note,
    Window(usize),
    LayOut,
    EditNote,
    Tile(usize),
    Remove(usize),
    New,
    Newer,
    Older,
    Keep,
    NeverMind,
    Undo,
    Rename,
    Delete,
    // The day.
    Record,
    Before,
    After,
    Forget,
    ForgetYes,
    ForgetNo,
    TurnOn,
    Handle,
    Work(usize),
    Leaf(usize, usize),
    GoBack,
    FilesOnly,
    Used(usize),
}

/// Where a spot lies, and what it is for programs that read aloud.
#[derive(Clone, Debug)]
pub struct Place {
    pub spot: Spot,
    pub area: Rect,
    pub radius: f32,
    pub name: String,
    pub role: Role,
}

/// Turns lengths of the design into those of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    origin: Point,
    pub part: f32,
    /// Sizes of texts in the design are taken this many times.
    words: f32,
    dark: bool,
}

impl Grid {
    fn of(view: &View) -> Grid {
        let pane = parts::inner(view.area);
        let part = (pane.w / WINDOW.0).max(0.3);
        let words = part * (part.max(TEXT_LEAST) / part).min(TEXT_MOST);
        Grid { origin: Point { x: pane.x, y: pane.y }, part, words, dark: view.desk.theme.dark }
    }

    pub fn area(&self, area: Rect) -> Rect {
        let part = self.part;
        Rect::new(self.origin.x + area.x * part, self.origin.y + area.y * part, area.w * part, area.h * part)
    }

    pub fn point(&self, x: f32, y: f32) -> Point {
        Point { x: self.origin.x + x * self.part, y: self.origin.y + y * self.part }
    }

    pub fn long(&self, length: f32) -> f32 {
        length * self.part
    }

    fn sized(&self, style: Style) -> Style {
        Style { size: style.size * self.words, ..style }
    }

    pub fn body(&self) -> Style {
        self.sized(parts::body(self.dark))
    }

    pub fn strong(&self) -> Style {
        self.sized(parts::strong())
    }

    pub fn fact(&self) -> Style {
        self.sized(parts::fact(self.dark))
    }

    pub fn small(&self) -> Style {
        self.sized(parts::small(self.dark))
    }

    /// Words on buttons.
    pub fn label(&self, size: f32) -> Style {
        self.sized(parts::bold(size))
    }

    pub fn title(&self, size: f32) -> Style {
        self.sized(Style { weight: Weight::Bold, ..parts::text(size) }.tracked(-0.025))
    }

    /// The width of a text in lengths of the design.
    pub fn width(&self, canvas: &mut Canvas, text: &str, style: Style) -> f32 {
        canvas.width(text, style) / self.part
    }
}

/// What both parts share.
#[derive(Default)]
pub struct Common {
    pub grid: Grid,
    pub places: Vec<Place>,
    pub hovered: Option<Spot>,
    pub pressed: Option<Spot>,
    /// The first picture is on its way, so what takes long has to wait.
    pub first: bool,
    /// Chosen with the keyboard.
    pub focus: Option<Spot>,
    pub pictures: Pictures,
    /// Above what is painted, for the layers of the part that is shown.
    over: Option<Layer>,
    ring: Option<Layer>,
}

impl Common {
    /// Puts a layer over everything painted.
    pub fn add_over(&self, layer: &Layer) {
        self.over.iter().for_each(|over| over.add(layer));
    }

    pub fn take_away(&self, layer: &Layer) {
        self.over.iter().for_each(|over| over.remove(layer));
    }

    pub fn put(&mut self, spot: Spot, area: Rect, radius: f32, name: impl Into<String>, role: Role) {
        self.places.push(Place { spot, area, radius, name: name.into(), role });
    }

    pub fn place(&self, spot: Spot) -> Option<&Place> {
        self.places.iter().find(|place| place.spot == spot)
    }

    /// Forgets all places and puts the two parts first, which stand in the same corner in both.
    fn begin(&mut self, canvas: &mut Canvas, view: &View) {
        self.grid = Grid::of(view);
        self.places.clear();
        let (grid, mut x) = (self.grid, SIDE_EDGE);
        for (spot, _, words) in tabs() {
            // As wide as in bold letters, so that nothing moves when the other one opens.
            let width = TAB.side * 2.0 + TAB_ICON + ICON_GAP + grid.width(canvas, words, grid.strong()) + 1.0;
            let area = grid.area(Rect::new(x, HEAD - TAB.height / 2.0, width, TAB.height));
            let is_open = (spot == Spot::Today) == (view.part == Part::Day);
            self.put(spot, area, grid.long(TAB.radius), words, Role::Entry(is_open));
            x += width + USUAL_GAP / 2.0;
        }
    }

    fn at(&self, at: Point) -> Option<Spot> {
        self.places.iter().find(|place| place.area.contains(at) && place.role != Role::Text).map(|place| place.spot)
    }

    pub fn repaint(&self, spot: Option<Spot>, cx: &mut Cx) {
        if let Some(place) = spot.and_then(|spot| self.place(spot)) {
            cx.orders.repaint_area(place.area.inset(-3.0, -3.0));
        }
    }

    /// Puts the outline around what the keyboard is on.
    pub fn show_focus(&mut self, cx: &mut Cx) {
        let place = self.focus.and_then(|spot| self.place(spot)).map(|place| (place.area, place.radius));
        let Some((area, radius)) = place else {
            self.focus = None;
            return self.ring.iter().for_each(|ring| ring.fade_to(0.0, Motion::new(90, Curve::EVEN)));
        };
        let ring = self.ring.get_or_insert_with(|| {
            let ring = cx.stage.painted(cx.canvas, 8.0, 8.0, |_| {});
            ring.fade_to(0.0, Motion::AT_ONCE);
            cx.stage.above.add(&ring);
            ring
        });
        let around = area.inset(-FOCUS_GAP, -FOCUS_GAP);
        ring.size_to(around.w, around.h, Motion::AT_ONCE);
        ring.move_to(Point { x: around.x, y: around.y }, Motion::AT_ONCE);
        let ink = cx.desk.accent;
        cx.stage.paint_again(ring, cx.canvas, |canvas| {
            canvas.outline(Rect::new(0.0, 0.0, around.w, around.h), radius + FOCUS_GAP, FOCUS, ink);
        });
        ring.fade_to(1.0, Motion::new(90, Curve::EVEN));
    }

    /// Finds the place of a button, whose words say what it does.
    pub fn add(&mut self, canvas: &mut Canvas, spot: Spot, (x, y): (f32, f32), look: Look) -> f32 {
        let wide = look.wide(canvas, self.grid);
        let area = self.grid.area(Rect::new(x, y, wide, look.build.height));
        self.put(spot, area, self.grid.long(look.build.radius), look.words, Role::Button);
        wide
    }

    /// The same with its right end there.
    pub fn add_before(&mut self, canvas: &mut Canvas, spot: Spot, (x, y): (f32, f32), look: Look) -> f32 {
        let wide = look.wide(canvas, self.grid);
        self.add(canvas, spot, (x - wide, y), look)
    }

    /// A button at its place.
    pub fn button(&self, canvas: &mut Canvas, spot: Spot, look: Look, view: &View) {
        let Some(place) = self.place(spot) else { return };
        let (desk, grid) = (view.desk, self.grid);
        let (hovered, pressed) = (self.hovered == Some(spot), self.pressed == Some(spot));
        let lifted = if pressed {
            0.05
        } else if hovered {
            0.1
        } else {
            0.0
        };
        let (ground, ink) = match look.main {
            true => (desk.chosen.mix(desk.chosen_ink, lifted), desk.chosen_ink),
            false if look.bare => (Color::rgb(0).alpha(0.0), desk.ink_soft),
            false => (desk.ink.alpha(if desk.theme.dark { 0.1 } else { 0.075 }), desk.ink),
        };
        canvas.faded(place.area, if look.off { 0.45 } else { 1.0 }, |canvas| {
            canvas.round(place.area, place.radius, ground);
            if !look.main && (hovered || pressed) {
                canvas.round(place.area, place.radius, if pressed { desk.theme.press } else { desk.theme.hover });
            }
            let (style, small) = (grid.label(look.build.text), grid.small());
            let mut x = place.area.center().x - grid.long(look.wide(canvas, grid) - look.build.side * 2.0) / 2.0;
            if let Some(icon) = look.icon {
                let side = grid.long(ICON);
                parts::sign(canvas, icon, Rect::new(x, place.area.center().y - side / 2.0, side, side), ink);
                x += side + grid.long(ICON_GAP);
            }
            let width = canvas.width(look.words, style);
            canvas.text(look.words, Rect::new(x, place.area.y, width + 3.0, place.area.h), style, ink);
            if !look.key.is_empty() {
                x += width + grid.long(KEY_GAP);
                let width = canvas.width(look.key, small) + 3.0;
                let soft = if look.main { ink.fade(0.94) } else { desk.ink_soft };
                canvas.text(look.key, Rect::new(x, place.area.y, width, place.area.h), small, soft);
            }
        });
    }

    /// A small button with nothing but its icon. Its ground is only seen below the pointer.
    pub fn small_button(&self, canvas: &mut Canvas, spot: Spot, icon: Icon, side: f32, view: &View) {
        let Some(place) = self.place(spot) else { return };
        self.touch(canvas, spot, place.area, place.radius, view);
        let (side, ink) = (self.grid.long(side), if self.hovered == Some(spot) { view.desk.ink } else { view.desk.ink_soft });
        parts::sign(canvas, icon, place.area.centered(side, side), ink);
    }

    /// The ground of a row or a small button below the pointer.
    pub fn touch(&self, canvas: &Canvas, spot: Spot, area: Rect, radius: f32, view: &View) {
        let theme = &view.desk.theme;
        if self.pressed == Some(spot) {
            canvas.round(area, radius, theme.press);
        } else if self.hovered == Some(spot) {
            canvas.round(area, radius, theme.hover);
        }
    }
}

/// How a button is drawn.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub words: &'a str,
    pub build: Build,
    pub icon: Option<Icon>,
    /// The key that does the same.
    pub key: &'a str,
    pub main: bool,
    pub bare: bool,
    pub off: bool,
}

impl<'a> Look<'a> {
    pub fn new(words: &'a str) -> Look<'a> {
        Look { words, build: USUAL, icon: None, key: "", main: false, bare: false, off: false }
    }

    pub fn main(words: &'a str) -> Look<'a> {
        Look { main: true, ..Look::new(words) }
    }

    pub fn with(self, icon: Icon) -> Look<'a> {
        Look { icon: Some(icon), ..self }
    }

    pub fn key(self, key: &'a str) -> Look<'a> {
        Look { key, ..self }
    }

    fn wide(&self, canvas: &mut Canvas, grid: Grid) -> f32 {
        let icon = if self.icon.is_some() { ICON + ICON_GAP } else { 0.0 };
        let key = if self.key.is_empty() { 0.0 } else { KEY_GAP + grid.width(canvas, self.key, grid.small()) };
        self.build.side * 2.0 + icon + grid.width(canvas, self.words, grid.label(self.build.text)) + key
    }
}

/// A short message or a small round button that lies over pictures.
pub fn floating(canvas: &mut Canvas, area: Rect, radius: f32, desk: &Desk) {
    canvas.shade(area, radius, Shade { down: 4.0, blur: 14.0, grow: -2.0, color: Color::rgb(0).alpha(0.34) });
    canvas.round(area, radius, desk.ground);
    canvas.outline(area, radius, 1.0, desk.theme.popup_edge);
}

/// The fine line around a picture.
pub fn picture_line(canvas: &Canvas, area: Rect, radius: f32, desk: &Desk) {
    let half = PICTURE_LINE / 2.0;
    canvas.outline(
        area.inset(-half, -half),
        radius + half,
        PICTURE_LINE,
        desk.ink.alpha(if desk.theme.dark { 0.2 } else { 0.16 }),
    );
}

/// A line of one pixel between two areas.
pub fn hairline(canvas: &Canvas, x: f32, y: f32, width: f32, desk: &Desk) {
    let line = Rect::new(x, canvas.snap(y), width, 1.0f32.max(1.0 / canvas.scale()));
    canvas.fill(line, desk.theme.line.fade(if desk.theme.dark { 1.2 } else { 1.35 }));
}

/// One of the two parts.
trait Half {
    /// Makes the layers with [Common::add_over]. They stay while the other part is shown.
    fn layers(&mut self, common: &mut Common, cx: &mut Cx);

    fn opened(&mut self, _: &mut Common, _: &mut Cx) {}

    /// The screen closes or shows the other part. What was written is kept.
    fn left(&mut self, _: &mut Common, _: &mut Cx) {}

    /// Finds the places of everything.
    fn arrange(&mut self, common: &mut Common, canvas: &mut Canvas, view: &View);

    fn paint(&mut self, common: &mut Common, canvas: &mut Canvas, area: Rect, view: &View);

    fn press(&mut self, spot: Spot, common: &mut Common, cx: &mut Cx);

    /// The pointer went down somewhere. Returns true when the part follows it from here.
    fn grab(&mut self, _at: Point, _spot: Option<Spot>, _common: &mut Common, _cx: &mut Cx) -> bool {
        false
    }

    fn drag(&mut self, _at: Point, _common: &mut Common, _cx: &mut Cx) {}

    /// What lies there beyond the places.
    fn beyond(&self, _at: Point, _common: &Common) -> Option<Spot> {
        None
    }

    fn touched(&mut self, _common: &mut Common, _cx: &mut Cx) {}

    fn double(&mut self, _spot: Spot, _common: &mut Common, _cx: &mut Cx) {}

    /// Places that Tab passes over, because there are too many of them and another key does the same.
    fn far(&self) -> Vec<Spot>;

    fn wheel(&mut self, _at: Point, _by: f32, _common: &mut Common, _cx: &mut Cx) {}

    fn key(&mut self, _key: Key, _mods: Mods, _common: &mut Common, _cx: &mut Cx) -> bool {
        false
    }

    /// The field that is written in, and where the pointer went down in it.
    fn field(&mut self) -> Option<&mut TextField> {
        None
    }

    fn edited(&mut self, _common: &mut Common, _cx: &mut Cx) {}

    fn changed(&mut self, _what: What, _common: &mut Common, _cx: &mut Cx) {}

    /// New pictures are there.
    fn drawn(&mut self, _common: &mut Common, _cx: &mut Cx) {}

    fn woke(&mut self, _common: &mut Common, _cx: &mut Cx) {}

    fn demo(&mut self, _step: &str, _common: &mut Common, _cx: &mut Cx) -> bool {
        false
    }
}

#[derive(Default)]
pub struct Resume {
    common: Common,
    desks: desks::Desks,
    day: day::Day,
    day_shown: bool,
    /// The layers of both parts, first those of the desks. Each part gets them when it is first shown.
    made: [Option<Layer>; 2],
    held: bool,
    open: bool,
    /// The layers are new and were not seen yet.
    fresh: bool,
}

impl Resume {
    fn both(&mut self) -> (&mut dyn Half, &mut Common) {
        let half: &mut dyn Half = if self.day_shown { &mut self.day } else { &mut self.desks };
        (half, &mut self.common)
    }

    /// Shows the part that is wanted, and makes its layers when they are not there yet.
    fn turn(&mut self, cx: &mut Cx) {
        let before = self.made[usize::from(self.day_shown)].clone();
        (self.common.hovered, self.common.pressed, self.common.focus) = (None, None, None);
        self.common.show_focus(cx);
        self.day_shown = cx.part == Part::Day;
        self.held = false;
        self.arrange(cx.canvas, &cx.view);
        let known = self.made[usize::from(self.day_shown)].clone();
        let over = known.clone().unwrap_or_else(|| cx.stage.group());
        self.common.over = Some(over.clone());
        if known.is_none() {
            self.made[usize::from(self.day_shown)] = Some(over.clone());
            cx.stage.above.add(&over);
            if let Some(ring) = &self.common.ring {
                // The outline lies above everything.
                cx.stage.above.remove(ring);
                cx.stage.above.add(ring);
            }
            let (half, common) = self.both();
            half.layers(common, cx);
        }
        if let Some(before) = before {
            before.fade_to(0.0, Motion::new(GOES, Curve::EVEN));
            over.fade_to(0.0, Motion::AT_ONCE);
            over.fade_to(1.0, Motion::new(COMES, Curve::EVEN));
        }
    }

    fn arrange(&mut self, canvas: &mut Canvas, view: &View) {
        self.common.begin(canvas, view);
        let (half, common) = self.both();
        half.arrange(common, canvas, view);
    }

    /// The two parts in the upper left corner, the open one like an open folder in Trellis.
    fn paint_tabs(&self, canvas: &mut Canvas, view: &View) {
        let (grid, desk, common) = (self.common.grid, view.desk, &self.common);
        for (spot, icon, words) in tabs() {
            let Some(place) = common.place(spot) else { continue };
            let is_open = (spot == Spot::Today) == self.day_shown;
            if is_open {
                canvas.round(place.area, place.radius, desk.theme.open);
                canvas.outline(place.area.inset(0.5, 0.5), place.radius - 0.5, 1.0, desk.theme.side_edge);
            } else {
                common.touch(canvas, spot, place.area, place.radius, view);
            }
            let ink = if is_open { desk.ink } else { desk.ink_soft };
            let (side, x) = (grid.long(TAB_ICON), place.area.x + grid.long(TAB.side));
            parts::sign(canvas, icon, Rect::new(x, place.area.center().y - side / 2.0, side, side), ink);
            let x = x + side + grid.long(ICON_GAP);
            let style = if is_open { grid.strong() } else { grid.body() };
            canvas.text(words, Rect::new(x, place.area.y, place.area.right() - x, place.area.h), style, ink);
        }
    }

    fn press(&mut self, spot: Spot, cx: &mut Cx) {
        let part = match spot {
            Spot::Desks => Part::Desks,
            Spot::Today => Part::Day,
            _ => {
                let (half, common) = self.both();
                return half.press(spot, common, cx);
            }
        };
        if part != cx.part {
            cx.send(Command::Open(crate::screens::Screen::Resume, part));
        }
    }

    /// What lies at a place now.
    fn find(&mut self, at: Point) -> Option<Spot> {
        let (half, common) = self.both();
        common.at(at).or_else(|| half.beyond(at, common))
    }

    fn hover(&mut self, spot: Option<Spot>, cx: &mut Cx) {
        if spot == self.common.hovered {
            return;
        }
        let before = std::mem::replace(&mut self.common.hovered, spot);
        self.common.repaint(before, cx);
        self.common.repaint(spot, cx);
        let (half, common) = self.both();
        half.touched(common, cx);
    }

    fn step(&mut self, back: bool, cx: &mut Cx) {
        let (half, _) = self.both();
        let far: Vec<Spot> = half.far();
        let around = |place: &&Place| !place.name.is_empty() && place.role != Role::Text && !far.contains(&place.spot);
        let mut stops: Vec<(Spot, Rect)> =
            self.common.places.iter().filter(around).map(|place| (place.spot, place.area)).collect();
        // From above to below and from left to right, with the two columns one after the other.
        let grid = self.common.grid;
        let row = |area: &Rect| (area.center().y / grid.long(24.0)) as i32;
        stops.sort_by_key(|(_, area)| (row(area), area.x as i32));
        let now = self.common.focus.and_then(|spot| stops.iter().position(|stop| stop.0 == spot));
        let count = stops.len().max(1);
        let next = match now {
            Some(now) if back => (now + count - 1) % count,
            Some(now) => (now + 1) % count,
            None if back => count - 1,
            None => 0,
        };
        self.common.focus = stops.get(next).map(|stop| stop.0);
        self.common.show_focus(cx);
    }
}

impl Panel for Resume {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        parts::around(pane_in(room))
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn holds(&self, at: Point) -> bool {
        self.common.grid.area(Rect::new(0.0, 0.0, WINDOW.0, WINDOW.1)).contains(at)
    }

    fn layers(&mut self, cx: &mut Cx) {
        // All earlier layers are gone.
        self.made = [None, None];
        self.common.pictures.begin(cx);
        self.common.ring = None;
        (self.fresh, self.common.first) = (!self.open, !self.open);
        self.turn(cx);
    }

    fn opened(&mut self, cx: &mut Cx) {
        let day = cx.part == Part::Day;
        if self.day_shown != day {
            let (half, common) = self.both();
            half.left(common, cx);
            self.turn(cx);
        }
        if std::mem::take(&mut self.fresh) {
            cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        }
        parts::appear(cx.stage);
        self.open = true;
        if self.common.first {
            cx.wake_in(Duration::from_millis(LATER));
        }
        let (half, common) = self.both();
        half.opened(common, cx);
        self.common.pictures.go(cx);
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.open = false;
        let (half, common) = self.both();
        half.left(common, cx);
        parts::vanish(cx.stage)
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        self.arrange(canvas, view);
        let pane = parts::inner(view.area);
        let within = pane.inset(RIM, RIM);
        if within.contains(Point { x: area.x, y: area.y }) && within.contains(Point { x: area.right(), y: area.bottom() }) {
            // A part within the pane needs neither its shadows nor its rim.
            canvas.pane_ground(pane, PANE_RADIUS, view.desk, view.state.ground);
        } else {
            parts::floating(canvas, view);
        }
        if area.y < self.common.grid.point(0.0, TOP).y {
            self.paint_tabs(canvas, view);
        }
        let (half, common) = self.both();
        half.paint(common, canvas, area, view);
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) if self.held => {
                let (half, common) = self.both();
                half.drag(at, common, cx);
            }
            Pointer::Move(at) => {
                let spot = self.find(at);
                self.hover(spot, cx);
                match spot {
                    Some(Spot::Handle) => cx.orders.cursor(Cursor::Sideways),
                    Some(_) => cx.orders.cursor(Cursor::Hand),
                    None => {}
                }
            }
            Pointer::Down(at, Button::Left, clicks) => {
                let spot = self.find(at);
                self.hover(spot, cx);
                self.common.focus = None;
                self.common.show_focus(cx);
                let (half, common) = self.both();
                if half.grab(at, spot, common, cx) {
                    self.held = true;
                    return;
                }
                if let (Some(spot), 2) = (spot, clicks) {
                    half.double(spot, common, cx);
                }
                self.common.pressed = spot;
                self.common.repaint(spot, cx);
            }
            Pointer::Up(at, Button::Left) => {
                self.held = false;
                let spot = self.find(at);
                let pressed = self.common.pressed.take();
                self.common.repaint(pressed, cx);
                if let Some(pressed) = pressed.filter(|pressed| spot == Some(*pressed)) {
                    self.press(pressed, cx);
                }
            }
            Pointer::Leave => {
                self.held = false;
                self.common.pressed = None;
                self.hover(None, cx);
            }
            Pointer::Wheel(at, by) => {
                let (half, common) = self.both();
                half.wheel(at, by, common, cx);
            }
            _ => {}
        }
        self.common.pictures.go(cx);
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let focus = self.common.focus;
        let (half, common) = self.both();
        let used = half.key(key, mods, common, cx);
        let used = used
            || match (key, focus) {
                (Key::Tab, _) if !mods.ctrl => {
                    self.step(mods.shift, cx);
                    true
                }
                (Key::Tab, _) => {
                    let other = if self.day_shown { Part::Desks } else { Part::Day };
                    cx.send(Command::Open(crate::screens::Screen::Resume, other));
                    true
                }
                (Key::Enter | Key::Space, Some(spot)) => {
                    self.press(spot, cx);
                    true
                }
                _ => false,
            };
        self.common.pictures.go(cx);
        used
    }

    fn field(&mut self) -> Option<&mut TextField> {
        self.both().0.field()
    }

    fn edited(&mut self, cx: &mut Cx) {
        let (half, common) = self.both();
        half.edited(common, cx);
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        let grew = match what {
            What::Files => self.common.pictures.photos_came(cx),
            What::Icons => {
                self.common.pictures.icons_came(cx);
                true
            }
            _ => false,
        };
        let (half, common) = self.both();
        half.changed(what, common, cx);
        if grew || matches!(what, What::Settings) {
            cx.orders.repaint();
        }
        self.common.pictures.go(cx);
    }

    fn woke(&mut self, cx: &mut Cx) {
        let was_first = std::mem::take(&mut self.common.first);
        let (half, common) = self.both();
        if was_first {
            half.drawn(common, cx);
        }
        half.woke(common, cx);
        self.common.pictures.go(cx);
    }

    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        if self.common.pictures.take(result, cx) {
            let (half, common) = self.both();
            half.drawn(common, cx);
        }
        self.common.pictures.go(cx);
    }

    fn names(&self, _: &View) -> Vec<Named> {
        let named = |place: &Place| Named { area: place.area, name: place.name.clone(), role: place.role.clone() };
        self.common.places.iter().filter(|place| !place.name.is_empty()).map(named).collect()
    }

    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        let state = cx.state;
        match step {
            "empty" => state.desks.iter().for_each(|desk| cx.send(Command::RemoveDesk(desk.id))),
            "off" => {
                cx.send(Command::Record(false));
                state.day.days.iter().for_each(|day| cx.send(Command::ForgetDay(*day)));
            }
            "many" => {
                for number in 1..=9 {
                    let title = crate::words::either(
                        "겨울 온실의 온도와 습도를 다시 정리한 아주 긴 이름의 책상",
                        "Temperature and humidity in the greenhouse over winter",
                    );
                    let name = format!("{number}. {title}");
                    let note = crate::words::either(
                        "센서 파일에서 비어 있는 날을 찾아 채우고 그래프를 다시 그린 다음 안내서에 옮기기.\n",
                        "Look up the missing days in the sensor log and redraw the chart for the guide.\n",
                    )
                    .repeat(number);
                    cx.send(Command::PutAway { name, note });
                }
            }
            _ => {
                let (half, common) = self.both();
                let known = half.demo(step, common, cx);
                self.common.pictures.go(cx);
                return known;
            }
        }
        true
    }
}

/// A text in the middle of its area.
pub fn centred(style: Style) -> Style {
    style.aligned(Align::Center)
}

fn tabs() -> [(Spot, Icon, &'static str); 2] {
    [(Spot::Desks, Icon::Desktops, phrases::desks()), (Spot::Today, Icon::Flow, phrases::today())]
}

/// The pane in the middle of the free part of the screen.
fn pane_in(room: &Room) -> Rect {
    let free = room.free();
    let part = ((free.w - FREE.0) / WINDOW.0).min((free.h - FREE.1) / WINDOW.1).clamp(0.3, 1.0);
    let (width, height) = (WINDOW.0 * part, WINDOW.1 * part);
    Rect::new((free.center().x - width / 2.0).round(), (free.center().y - height / 2.0).round(), width, height)
}

/// The whole screen in lengths of the window.
pub fn screen_in(room: &Room) -> Rect {
    let window = parts::around(pane_in(room));
    room.screen.moved(-window.x, -window.y)
}
