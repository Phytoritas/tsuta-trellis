//! 두고 간 책상 and 오늘의 덩굴 in one screen. Desks that were put away with a picture of their windows, and the day as a
//! vine of pieces of work. The window covers everything below the bar, and both parts change places in it.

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
use layout::{BUTTON_GROUND, FOCUS, FOCUS_GAP, ICON_GAP, LINE, TEXT_MOST, TEXT_PARTS, WINDOW};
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

const APPEARS: u64 = 170;
const LEAVES: u64 = 110;
/// What takes longest is made so many milliseconds after the first picture, which is still almost invisible then.
const LATER: u64 = 12;

/// Everything that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    // Desks.
    Today,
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
    // The day.
    Desks,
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

/// Turns lengths of the design into those of the window. Texts do not shrink as much as everything else.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    origin: Point,
    pub part: f32,
    /// Sizes of texts in the design are taken this many times.
    pub words: f32,
}

impl Grid {
    fn of(area: Rect) -> Grid {
        let part = (area.w / WINDOW.0).min(area.h / WINDOW.1).max(0.3);
        let origin = Point { x: (area.w - WINDOW.0 * part) / 2.0, y: (area.h - WINDOW.1 * part) / 2.0 };
        Grid { origin, part, words: (part.clamp(TEXT_PARTS.0, TEXT_PARTS.1) / part).min(TEXT_MOST) }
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

    pub fn text(&self, size: f32) -> Style {
        parts::text(size * self.part * self.words)
    }

    pub fn medium(&self, size: f32) -> Style {
        Style { weight: Weight::Medium, ..self.text(size) }
    }

    pub fn bold(&self, size: f32) -> Style {
        parts::bold(size * self.part * self.words)
    }

    pub fn heading(&self, size: f32) -> Style {
        Style { weight: Weight::Bold, ..self.text(size) }.tracked(-0.045)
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
    /// Below and above what is painted, for the layers of the part that is shown.
    under: Option<Layer>,
    over: Option<Layer>,
    ring: Option<Layer>,
}

impl Common {
    /// Puts a layer below everything painted.
    pub fn add_under(&self, layer: &Layer) {
        self.under.iter().for_each(|under| under.add(layer));
    }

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
        let Some(ring) = &self.ring else { return };
        let Some((area, radius)) = place else {
            self.focus = None;
            return ring.fade_to(0.0, Motion::new(90, Curve::EVEN));
        };
        let around = area.inset(-FOCUS_GAP, -FOCUS_GAP);
        ring.size_to(around.w, around.h, Motion::AT_ONCE);
        ring.move_to(Point { x: around.x, y: around.y }, Motion::AT_ONCE);
        let ink = cx.desk.accent;
        cx.stage.paint_again(ring, cx.canvas, |canvas| {
            canvas.outline(Rect::new(0.0, 0.0, around.w, around.h), radius + FOCUS_GAP, FOCUS, ink);
        });
        ring.fade_to(1.0, Motion::new(90, Curve::EVEN));
    }

    /// A button with words, and an icon in front of them. Its area is the whole of it.
    pub fn button(&self, canvas: &mut Canvas, spot: Spot, words: &str, look: Look, view: &View) {
        let Some(place) = self.place(spot) else { return };
        let desk = view.desk;
        let (hovered, pressed) = (self.hovered == Some(spot), self.pressed == Some(spot));
        let (ground, ink) = match look.main {
            true if hovered || pressed => (desk.chosen.mix(desk.chosen_ink, if pressed { 0.04 } else { 0.1 }), desk.chosen_ink),
            true => (desk.chosen, desk.chosen_ink),
            false if hovered || pressed => (desk.band, desk.ink),
            false if look.bare => (Color::rgb(0).alpha(0.0), desk.ink),
            false => (desk.fill_strong.fade(BUTTON_GROUND), desk.ink),
        };
        canvas.faded(place.area, if look.off { 0.45 } else { 1.0 }, |canvas| {
            canvas.round(place.area, place.radius, ground);
            let width = canvas.width(words, look.style);
            let side = look.icon.map_or(0.0, |(_, side)| self.grid.long(side));
            let gap = if side > 0.0 && !words.is_empty() { self.grid.long(look.gap) } else { 0.0 };
            let mut x = place.area.center().x - (width + side + gap) / 2.0;
            let sign = |canvas: &mut Canvas, x: f32| {
                if let Some((icon, _)) = look.icon {
                    parts::sign(canvas, icon, Rect::new(x, place.area.center().y - side / 2.0, side, side), ink);
                }
            };
            if !look.behind {
                sign(canvas, x);
                x += side + gap;
            }
            canvas.text(words, Rect::new(x, place.area.y, width + 3.0, place.area.h), look.style, ink);
            if look.behind {
                sign(canvas, x + width + gap);
            }
        });
    }
}

/// How a button is drawn.
#[derive(Clone, Copy)]
pub struct Look {
    pub style: Style,
    pub icon: Option<(Icon, f32)>,
    pub gap: f32,
    /// The icon stands behind the words.
    pub behind: bool,
    pub main: bool,
    pub bare: bool,
    pub off: bool,
}

impl Look {
    pub fn new(style: Style) -> Look {
        Look { style, icon: None, gap: ICON_GAP, behind: false, main: false, bare: false, off: false }
    }

    pub fn main(style: Style) -> Look {
        Look { main: true, ..Look::new(style) }
    }

    pub fn with(self, icon: Icon, side: f32) -> Look {
        Look { icon: Some((icon, side)), ..self }
    }
}

/// Second colour of texts on a ground that is not a pane.
pub fn soft(desk: &Desk) -> Color {
    if desk.theme.dark { desk.ink_soft.mix(desk.ink, 0.5) } else { desk.ink_soft }
}

/// A short message or a small round button that lies over pictures.
pub fn floating(canvas: &mut Canvas, area: Rect, radius: f32, desk: &Desk) {
    canvas.shade(area, radius, Shade { down: 6.0, blur: 18.0, grow: -4.0, color: Color::rgb(0).alpha(0.4) });
    canvas.outline(area.inset(-LINE, -LINE), radius + LINE, LINE, desk.rim);
    canvas.round(area, radius, desk.ground);
}

/// One of the two parts.
trait Half {
    /// Makes the layers with [Common::add_under] and [Common::add_over]. They stay while the other part is shown.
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
    /// The lower and the upper layers of both parts, first those of the desks. Each part gets them when it is first shown.
    made: [Option<(Layer, Layer)>; 2],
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
        let (under, over) = known.clone().unwrap_or_else(|| (cx.stage.group(), cx.stage.group()));
        (self.common.under, self.common.over) = (Some(under.clone()), Some(over.clone()));
        if known.is_none() {
            self.made[usize::from(self.day_shown)] = Some((under.clone(), over.clone()));
            cx.stage.below.add(&under);
            cx.stage.above.add(&over);
            if let Some(ring) = &self.common.ring {
                // The outline lies above everything.
                cx.stage.above.remove(ring);
                cx.stage.above.add(ring);
            }
            let (half, common) = self.both();
            half.layers(common, cx);
        }
        let Some((lower, upper)) = before else { return };
        for layer in [&lower, &upper] {
            layer.fade_to(0.0, Motion::new(LEAVES, Curve::EVEN));
        }
        for layer in [&under, &over] {
            layer.fade_to(0.0, Motion::AT_ONCE);
            layer.fade_to(1.0, Motion::new(APPEARS, Curve::EVEN));
        }
    }

    fn arrange(&mut self, canvas: &mut Canvas, view: &View) {
        self.common.grid = Grid::of(view.area);
        self.common.places.clear();
        let (half, common) = self.both();
        half.arrange(common, canvas, view);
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
        room.free()
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        if view.part == Part::Day {
            Backdrop::Rounds(vec![(day::pane(Grid::of(view.area)), PANE_RADIUS)])
        } else {
            Backdrop::Whole
        }
    }

    fn holds(&self, at: Point) -> bool {
        !self.day_shown || day::pane(self.common.grid).contains(at)
    }

    fn layers(&mut self, cx: &mut Cx) {
        // All earlier layers are gone.
        self.made = [None, None];
        self.common.pictures.begin(cx);
        let ring = cx.stage.painted(cx.canvas, 8.0, 8.0, |_| {});
        ring.fade_to(0.0, Motion::AT_ONCE);
        self.common.ring = Some(ring);
        (self.fresh, self.common.first) = (!self.open, !self.open);
        self.turn(cx);
    }

    fn opened(&mut self, cx: &mut Cx) {
        let day = cx.part == Part::Day;
        if self.day_shown != day {
            let (half, common) = self.both();
            half.left(common, cx);
            self.turn(cx);
            // What is painted changes at once and appears.
            cx.stage.content.fade_to(0.0, Motion::AT_ONCE);
            cx.stage.content.fade_to(1.0, Motion::new(APPEARS, Curve::EVEN));
        }
        if std::mem::take(&mut self.fresh) {
            cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
            for layer in [&cx.stage.content, &cx.stage.above] {
                layer.move_to(Point { x: 0.0, y: 8.0 }, Motion::AT_ONCE);
            }
        }
        self.open = true;
        if self.common.first {
            cx.wake_in(Duration::from_millis(LATER));
        }
        cx.stage.all.fade_to(1.0, Motion::new(APPEARS, Curve::EVEN));
        for layer in [&cx.stage.content, &cx.stage.above] {
            layer.move_to(Point::default(), Motion::new(APPEARS + 90, Curve::SETTLE));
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
        cx.stage.all.fade_to(0.0, Motion::new(LEAVES, Curve::EVEN));
        for layer in [&cx.stage.content, &cx.stage.above] {
            layer.move_to(Point { x: 0.0, y: 8.0 }, Motion::new(LEAVES, Curve::LEAVE));
        }
        Duration::from_millis(LEAVES)
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        self.arrange(canvas, view);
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
                    let (half, common) = self.both();
                    half.press(pressed, common, cx);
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
                    let (half, common) = self.both();
                    half.press(spot, common, cx);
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
                    let name = format!("{number}. 겨울 온실의 온도와 습도를 다시 정리한 아주 긴 이름의 책상");
                    let note =
                        "센서 파일에서 비어 있는 날을 찾아 채우고 그래프를 다시 그린 다음 안내서에 옮기기.\n".repeat(number);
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
