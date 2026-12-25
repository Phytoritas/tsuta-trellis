//! 풍경 소리. A picture over the whole screen with sounds that live in it.
//!
//! All of it is made of layers that Windows moves. Only the ground of the bar is painted into the window itself,
//! because it has to be there from the first moment to the last.

mod layout;
mod map;
mod pane;
mod spots;
mod title;
mod walls;

use crate::assets;
use crate::panel::*;
use crate::scenery::{Scene, Scenery};
use crate::settings::ThemeChoice;
use crate::state::{Command, State, What};
use layout::rings::NEAR;
use layout::view::OUTLINE;
use map::Map;
use pane::{Covers, Pane};
use spots::Spots;
use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};
use title::Title;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Canvas, Shade};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::theme::{DESK_DARK, DESK_LIGHT, Desk};
use walls::{Sharp, Walls};

const OPENS: u64 = 240;
const CLOSES: u64 = 180;
/// The panel comes up by so much.
const RISE: f32 = 16.0;
/// What a notch of the wheel, a press on an arrow and one on Page Up add to a volume.
const NOTCH: f32 = 5.0;
const LEAP: f32 = 20.0;
/// The pointer has to go so far before a press on a ring becomes a drag.
const STILL: f32 = 3.0;
const SETTLES: Motion = Motion::new(180, Curve::SETTLE);

/// To whole pixels of the screen, where pictures are sharp.
fn snapped(length: f32, scale: f32) -> f32 {
    (length * scale).round() / scale
}

/// The next larger length of whole pixels.
fn whole(length: f32, scale: f32) -> f32 {
    (length * scale - 0.01).ceil() / scale
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Spot(usize),
    Pane(pane::Part),
}

/// What the pressed button holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Held {
    #[default]
    Nothing,
    Stop(Stop),
    /// With the distance from the middle and the radius at the beginning.
    Ring {
        index: usize,
        from: f32,
        radius: f32,
        moved: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// The layers are where they rest, and nobody has seen them.
    #[default]
    New,
    Open,
    Leaving,
}

/// Groups of layers in the order in which they lie above the landscape.
struct Floors {
    scrim: Layer,
    spots: Layer,
    title: Layer,
    pane: Layer,
}

#[derive(Default)]
pub struct Sound {
    phase: Phase,
    map: Map,
    /// The small pictures of the landscapes, for the panel and for the first moment.
    covers: Covers,
    walls: Walls,
    floors: Option<Floors>,
    spots: Option<Spots>,
    title: Option<Title>,
    /// The shade below the title, and how far it reaches.
    scrim: Option<(Layer, f32)>,
    pane: Option<Pane>,
    /// Layers on their way out, with the group they are in.
    going: Vec<(Layer, Layer, Instant)>,
    /// What the screen shows.
    shown: Scenery,
    /// It played since the screen was opened.
    begun: bool,
    held: Held,
    over: Option<Stop>,
    /// Chosen with the keyboard, with its outline.
    focus: Option<Stop>,
    outline: Option<Layer>,
    /// Parts of a volume that the wheel has left over.
    rest: f32,
}

/// The panel is as light or dark as the landscape, until the user has chosen a theme.
fn desk_of(state: &State) -> &'static Desk {
    match state.settings.theme {
        ThemeChoice::Follow if state.scenery.scene.is_dark() => &DESK_DARK,
        ThemeChoice::Follow => &DESK_LIGHT,
        _ => state.desk(),
    }
}

fn number(scene: Scene) -> usize {
    Scene::ALL.iter().position(|known| *known == scene).unwrap_or(0)
}

impl Sound {
    /// The small picture of a landscape. It is read here when it is needed before the others are there, which
    /// takes about a millisecond.
    fn small(&mut self, scene: Scene) -> Arc<Picture> {
        let cover = &mut self.covers[number(scene)];
        if cover.is_none() {
            *cover = assets::small(scene).ok();
        }
        cover.clone().unwrap_or_else(|| Arc::new(Picture { width: 1, height: 1, pixels: vec![24, 32, 12, 255] }))
    }

    /// The scene of the state takes the place of the one that is shown.
    fn turn(&mut self, cx: &mut Cx) {
        let scene = cx.state.scenery.scene;
        self.map = Map::new(&cx.room, cx.area, scene);
        let small = self.small(scene);
        self.walls.turn(&self.map, &small, cx);
        (self.held, self.over) = (Held::Nothing, None);
        let Some(floors) = &self.floors else { return };
        let until = cx.now + title::CHANGES.time;
        cx.orders.wake_at(until);
        if let Some(old) = self.spots.take() {
            old.layer.fade_to(0.0, title::CHANGES);
            self.going.push((floors.spots.clone(), old.layer, until));
        }
        let spots = Spots::new(&self.map, scene.places(), desk_of(cx.state), cx);
        floors.spots.add(&spots.layer);
        come(&spots.layer);
        spots.arrive();
        self.spots = Some(spots);
        if let Some(old) = self.title.take() {
            old.layer.fade_to(0.0, title::CHANGES);
            self.going.push((floors.title.clone(), old.layer, until));
        }
        let title = Title::new(&self.map, self.begun, cx);
        floors.title.add(&title.layer);
        come(&title.layer);
        let reach = title.shade_width(cx.area);
        if let Some((old, _)) = self.scrim.take_if(|scrim| scrim.1 != reach) {
            old.fade_to(0.0, title::CHANGES);
            self.going.push((floors.scrim.clone(), old, until));
            let scrim = title::scrim(cx.stage, cx.area, reach);
            floors.scrim.add(&scrim);
            scrim.fade_to(0.0, Motion::AT_ONCE);
            scrim.fade_to(1.0, title::CHANGES);
            self.scrim = Some((scrim, reach));
        }
        self.title = Some(title);
        if matches!(self.focus, Some(Stop::Spot(_))) {
            self.point_out(None, cx);
        }
    }

    /// Puts the sounds, the title and the panel over the landscape. The landscape is seen a moment before them, so
    /// that the first picture does not wait for letters.
    fn furnish(&mut self, cx: &mut Cx) {
        let Some(floors) = self.floors.as_ref().filter(|_| self.spots.is_none()) else { return };
        let desk = desk_of(cx.state);
        let spots = Spots::new(&self.map, cx.state.scenery.scene.places(), desk, cx);
        floors.spots.add(&spots.layer);
        let title = Title::new(&self.map, self.begun, cx);
        floors.title.add(&title.layer);
        let reach = title.shade_width(cx.area);
        let scrim = title::scrim(cx.stage, cx.area, reach);
        floors.scrim.add(&scrim);
        self.scrim = Some((scrim, reach));
        let pane = Pane::new(&self.map, desk, &self.covers, cx);
        floors.pane.add(&pane.layer);
        (self.spots, self.title, self.pane) = (Some(spots), Some(title), Some(pane));
        if self.focus.is_some() {
            self.point_out(self.focus, cx);
        }
    }

    /// Another panel in the colours that belong to the landscape fades in over the one before it.
    fn dress(&mut self, cx: &mut Cx) {
        let desk = desk_of(cx.state);
        let Some(floors) = self.floors.as_ref().filter(|_| self.pane.as_ref().is_none_or(|pane| pane.desk != desk)) else {
            return;
        };
        let pane = Pane::new(&self.map, desk, &self.covers, cx);
        floors.pane.add(&pane.layer);
        let motion = Motion::new(420, Curve::EVEN);
        pane.layer.fade_to(0.0, Motion::AT_ONCE);
        pane.layer.fade_to(1.0, motion);
        if let Some(old) = self.pane.replace(pane) {
            let until = cx.now + motion.time;
            self.going.push((floors.pane.clone(), old.layer, until));
            cx.orders.wake_at(until);
        }
    }

    /// Shows what the state says.
    fn follow(&mut self, cx: &mut Cx) {
        self.begun |= cx.state.scenery.playing;
        let dragged = matches!(self.held, Held::Ring { .. } | Held::Stop(Stop::Pane(pane::Part::Volume)));
        let motion = if dragged { Motion::AT_ONCE } else { SETTLES };
        let turns = cx.state.scenery.scene != self.shown.scene;
        self.shown = cx.state.scenery.clone();
        if turns {
            self.turn(cx);
            self.dress(cx);
        } else {
            if let Some(spots) = &mut self.spots {
                spots.follow(&self.map, motion, cx);
            }
            if let Some(title) = &mut self.title {
                title.follow(self.begun, cx);
            }
        }
        if let Some(pane) = &mut self.pane {
            pane.follow(&self.covers, motion, cx);
        }
        self.place_outline(motion);
    }

    // What can be used.

    fn at(&self, at: Point) -> Option<(Stop, bool)> {
        if let Some(pane) = self.pane.as_ref().filter(|pane| pane.holds(at)) {
            return pane.at(at).map(|part| (Stop::Pane(part), false));
        }
        let (index, part) = self.spots.as_ref()?.at(at)?;
        Some((Stop::Spot(index), part == spots::Part::Ring))
    }

    fn use_stop(&mut self, stop: Stop, cx: &mut Cx) {
        let scenery = &cx.state.scenery;
        match stop {
            Stop::Spot(index) => {
                let on = scenery.spots().get(index).is_some_and(|spot| spot.on);
                if scenery.playing {
                    cx.send(Command::SpotOn(index, !on));
                } else {
                    // Whoever presses a sound wants to hear it.
                    cx.send(Command::SpotOn(index, true));
                    cx.send(Command::PlayScenery(true));
                }
            }
            Stop::Pane(pane::Part::Scene(index)) => {
                let scene = Scene::ALL[index];
                if scene != scenery.scene {
                    cx.send(Command::Scene(scene));
                    if !self.begun {
                        cx.send(Command::PlayScenery(true));
                    }
                }
            }
            Stop::Pane(pane::Part::Play) => cx.send(Command::PlayScenery(!scenery.playing)),
            Stop::Pane(pane::Part::Sleep) => cx.send(Command::Sleep(!scenery.sleep)),
            Stop::Pane(pane::Part::Duck) => cx.send(Command::Duck(!scenery.duck)),
            Stop::Pane(pane::Part::Volume) => {}
        }
    }

    /// The volume a part stands for. None when it has none.
    fn volume(&self, stop: Stop, state: &State) -> Option<u8> {
        match stop {
            Stop::Spot(index) => state.scenery.spots().get(index).map(|spot| spot.volume),
            Stop::Pane(pane::Part::Volume) => Some(state.scenery.volume),
            Stop::Pane(_) => None,
        }
    }

    fn set_volume(&self, stop: Stop, volume: f32, cx: &mut Cx) {
        let volume = volume.round().clamp(0.0, 100.0) as u8;
        if self.volume(stop, cx.state) == Some(volume) {
            return;
        }
        match stop {
            Stop::Spot(index) => cx.send(Command::SpotVolume(index, volume)),
            Stop::Pane(_) => cx.send(Command::SceneryVolume(volume)),
        }
    }

    fn change_volume(&mut self, stop: Stop, by: f32, cx: &mut Cx) {
        if let Some(volume) = self.volume(stop, cx.state) {
            // A touch pad sends small parts of a notch.
            let whole = (self.rest + by).trunc();
            self.rest += by - whole;
            if whole != 0.0 {
                self.set_volume(stop, f32::from(volume) + whole, cx);
            }
        }
    }

    fn touch(&mut self, over: Option<Stop>, pressed: bool) {
        self.over = over;
        if let Some(spots) = &self.spots {
            spots.touch(if let Some(Stop::Spot(index)) = over { Some(index) } else { None }, pressed);
        }
        if let Some(pane) = &self.pane {
            pane.touch(if let Some(Stop::Pane(part)) = over { Some(part) } else { None }, pressed);
        }
    }

    /// Whether a place is on the line of a ring or on its knob.
    fn on_line(&self, stop: Stop, at: Point) -> bool {
        let Stop::Spot(index) = stop else { return false };
        self.spots.as_ref().is_some_and(|spots| (spots.distance(index, at) - spots.radius(index)).abs() <= NEAR)
    }

    fn drag(&mut self, at: Point, cx: &mut Cx) {
        match &mut self.held {
            Held::Ring { index, from, radius, moved } => {
                let Some(spots) = &self.spots else { return };
                let (index, by) = (*index, spots.distance(*index, at) - *from);
                cx.orders.cursor(Cursor::Move);
                if !*moved && by.abs() < STILL {
                    return;
                }
                let volume = self.map.volume(spots.place(index), *radius + by);
                if !std::mem::replace(moved, true) && !cx.state.scenery.playing {
                    cx.send(Command::PlayScenery(true));
                }
                let on = cx.state.scenery.spots().get(index).is_some_and(|spot| spot.on);
                if !on || self.volume(Stop::Spot(index), cx.state) != Some(volume) {
                    cx.send(Command::SpotVolume(index, volume));
                }
            }
            Held::Stop(stop @ Stop::Pane(pane::Part::Volume)) => {
                let stop = *stop;
                cx.orders.cursor(Cursor::Hand);
                if let Some(pane) = &self.pane {
                    self.set_volume(stop, f32::from(pane.volume_at(at.x)), cx);
                }
            }
            Held::Stop(_) => cx.orders.cursor(Cursor::Hand),
            Held::Nothing => {}
        }
    }

    // Keyboard.

    fn stops(&self) -> Vec<Stop> {
        let spots = self.spots.as_ref().map_or(0, Spots::len);
        (0..spots).map(Stop::Spot).chain(pane::Part::ALL.map(Stop::Pane)).collect()
    }

    fn step(&mut self, by: isize, cx: &mut Cx) {
        let stops = self.stops();
        let now = self.focus.and_then(|focus| stops.iter().position(|stop| *stop == focus));
        let next = match now {
            Some(now) => (now as isize + by).rem_euclid(stops.len() as isize) as usize,
            None if by < 0 => stops.len() - 1,
            None => 0,
        };
        self.point_out(Some(stops[next]), cx);
    }

    /// The area of a part and the radius of its corners.
    fn stop_area(&self, stop: Stop) -> Option<(Rect, f32)> {
        match stop {
            Stop::Spot(index) => Some((self.spots.as_ref()?.name_area(index), layout::rings::NAME_RADIUS)),
            Stop::Pane(part) => {
                let area = self.pane.as_ref()?.area_of(part);
                Some(match part {
                    pane::Part::Play => (area, area.w / 2.0),
                    pane::Part::Scene(_) => (area.inset(-6.0, -4.0), layout::panel::COVER_RADIUS + 2.0),
                    _ => (area.inset(-6.0, 0.0), layout::panel::ROW_RADIUS),
                })
            }
        }
    }

    /// Draws an outline around what the keyboard has chosen.
    fn point_out(&mut self, stop: Option<Stop>, cx: &mut Cx) {
        if let Some(old) = self.outline.take() {
            cx.stage.above.remove(&old);
        }
        self.focus = stop;
        self.rest = 0.0;
        let Some((area, radius)) = stop.and_then(|stop| self.stop_area(stop)) else { return };
        let in_pane = matches!(stop, Some(Stop::Pane(_)));
        let accent = desk_of(cx.state).accent;
        let (wide, high) = (area.w + OUTLINE * 2.0, area.h + OUTLINE * 2.0);
        let outline = cx.stage.painted(cx.canvas, whole(wide, cx.scale), whole(high, cx.scale), |canvas| {
            let area = Rect::new(OUTLINE, OUTLINE, area.w, area.h);
            if in_pane {
                canvas.outline(area.inset(-3.0, -3.0), radius + 3.0, 2.0, accent);
            } else {
                // Light and dark together are seen on every picture.
                canvas.outline(area.inset(-6.0, -6.0), radius + 6.0, 5.0, Color::rgb(0x042C22).alpha(0.7));
                canvas.outline(area.inset(-4.5, -4.5), radius + 4.5, 2.5, Color::rgb(0xFFFFFF));
            }
        });
        cx.stage.above.add(&outline);
        self.outline = Some(outline);
        self.place_outline(Motion::AT_ONCE);
    }

    fn place_outline(&self, motion: Motion) {
        if let (Some(outline), Some(stop)) = (&self.outline, self.focus)
            && let Some((area, _)) = self.stop_area(stop)
        {
            outline.move_to(Point { x: area.x - OUTLINE, y: area.y - OUTLINE }, motion);
        }
    }

    /// Everything except the bar is this much there.
    fn fade(&self, opacity: f32, motion: Motion, cx: &Cx) {
        self.walls.fade(opacity, motion);
        cx.stage.above.fade_to(opacity, motion);
        if let Some(floors) = &self.floors {
            let all = [&floors.scrim, &floors.spots, &floors.title, &floors.pane];
            all.into_iter().for_each(|floor| floor.fade_to(opacity, motion));
        }
    }
}

fn come(layer: &Layer) {
    layer.fade_to(0.0, Motion::AT_ONCE);
    layer.fade_to(1.0, title::CHANGES.after(120));
}

impl Panel for Sound {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        map::window(room)
    }

    fn manners(&self) -> Manners {
        Manners::SHEET
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        // The landscape hides it, except while it comes and goes.
        let window = map::window(&view.room);
        Backdrop::Rounds(vec![(view.room.bar.moved(-window.x, -window.y), 0.0)])
    }

    fn layers(&mut self, cx: &mut Cx) {
        let scene = cx.state.scenery.scene;
        self.shown = cx.state.scenery.clone();
        self.begun |= self.shown.playing;
        self.map = Map::new(&cx.room, cx.area, scene);
        let small = self.small(scene);
        self.walls.layers(&self.map, &small, cx);
        let group = || {
            let group = cx.stage.group();
            cx.stage.below.add(&group);
            group
        };
        self.floors = Some(Floors { scrim: group(), spots: group(), title: group(), pane: group() });
        (self.spots, self.title, self.pane, self.scrim, self.outline) = (None, None, None, None, None);
        self.going.clear();
        if self.phase == Phase::Open {
            self.furnish(cx);
            cx.wake_in(Duration::ZERO);
        } else {
            self.phase = Phase::New;
        }
    }

    fn opened(&mut self, cx: &mut Cx) {
        if self.phase == Phase::Open {
            return;
        }
        if self.phase == Phase::New {
            self.fade(0.0, Motion::AT_ONCE, cx);
            if let Some(floors) = &self.floors {
                floors.pane.move_to(Point { x: 0.0, y: RISE }, Motion::AT_ONCE);
            }
        }
        self.phase = Phase::Open;
        self.fade(1.0, Motion::new(OPENS, Curve::EVEN), cx);
        if let Some(floors) = &self.floors {
            floors.pane.move_to(Point::default(), Motion::new(OPENS + 80, Curve::SETTLE));
        }
        if let Some(spots) = &self.spots {
            spots.arrive();
        }
        self.held = Held::Nothing;
        self.touch(None, false);
        // The state went on while nobody looked.
        self.follow(cx);
        self.walls.ask(cx);
        if self.covers.iter().any(Option::is_none) {
            cx.orders.work(|| Scene::ALL.map(|scene| assets::small(scene).ok()));
        }
        cx.orders.repaint();
        cx.wake_in(Duration::ZERO);
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        let motion = Motion::new(CLOSES, Curve::EVEN);
        self.phase = Phase::Leaving;
        self.fade(0.0, motion, cx);
        if let Some(floors) = &self.floors {
            floors.pane.move_to(Point { x: 0.0, y: RISE * 0.6 }, motion);
        }
        self.point_out(None, cx);
        motion.time
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        let bar = self.map.bar;
        let shade = Shade { down: 6.0, blur: 24.0, grow: 0.0, color: Color::rgb(0x041812).alpha(0.16) };
        canvas.shade(bar, 0.0, shade);
        // The words of the bar have the colours of the theme, so its ground has them too.
        canvas.bar_ground(bar, view.desk, view.state.ground, !view.room.at_bottom);
        if view.room.at_bottom {
            let height = 1.0f32.max(1.0 / canvas.scale());
            canvas.fill(Rect::new(bar.x, bar.y, bar.w, height), view.desk.line);
        }
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Down(at, Button::Left, _) => {
                self.point_out(None, cx);
                let found = self.at(at);
                self.held = match (found, &self.spots) {
                    (Some((Stop::Spot(index), true)), Some(spots)) => {
                        Held::Ring { index, from: spots.distance(index, at), radius: spots.radius(index), moved: false }
                    }
                    (Some((stop, _)), _) => Held::Stop(stop),
                    (None, _) => Held::Nothing,
                };
                if self.held == Held::Stop(Stop::Pane(pane::Part::Volume)) {
                    self.drag(at, cx);
                }
                self.touch(found.map(|found| found.0), true);
            }
            Pointer::Move(at) => {
                if self.held != Held::Nothing {
                    self.drag(at, cx);
                    return;
                }
                let found = self.at(at);
                if let Some((stop, ring)) = found {
                    cx.orders.cursor(if ring && self.on_line(stop, at) { Cursor::Move } else { Cursor::Hand });
                }
                let over = found.map(|found| found.0);
                if over != self.over {
                    self.touch(over, false);
                }
            }
            Pointer::Up(at, Button::Left) => {
                let found = self.at(at);
                match std::mem::take(&mut self.held) {
                    Held::Stop(stop) if found.is_some_and(|found| found.0 == stop) => self.use_stop(stop, cx),
                    Held::Ring { index, moved: false, .. } if !self.on_line(Stop::Spot(index), at) => {
                        self.use_stop(Stop::Spot(index), cx);
                    }
                    _ => {}
                }
                self.touch(found.map(|found| found.0), false);
            }
            Pointer::Leave => {
                self.held = Held::Nothing;
                self.touch(None, false);
            }
            Pointer::Wheel(at, notches) if self.held == Held::Nothing => {
                let over = self.at(at).map(|found| found.0);
                let in_pane = self.pane.as_ref().is_some_and(|pane| pane.holds(at));
                let stop = if in_pane { Some(Stop::Pane(pane::Part::Volume)) } else { over };
                if let Some(stop) = stop {
                    self.change_volume(stop, notches * NOTCH, cx);
                }
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        // Without a choice the keys belong to all sounds together.
        let stop = self.focus.unwrap_or(Stop::Pane(pane::Part::Volume));
        match key {
            Key::Tab => self.step(if mods.shift { -1 } else { 1 }, cx),
            Key::Enter | Key::Space => self.use_stop(self.focus.unwrap_or(Stop::Pane(pane::Part::Play)), cx),
            Key::Letter(digit @ '1'..='4') if mods.ctrl => {
                self.use_stop(Stop::Pane(pane::Part::Scene(digit as usize - '1' as usize)), cx);
            }
            Key::Left | Key::Right | Key::Up | Key::Down => {
                let more = matches!(key, Key::Right | Key::Up);
                if self.volume(stop, cx.state).is_some() {
                    self.change_volume(stop, if more { NOTCH } else { -NOTCH }, cx);
                } else {
                    self.step(if matches!(key, Key::Right | Key::Down) { 1 } else { -1 }, cx);
                }
            }
            Key::PageUp => self.change_volume(stop, LEAP, cx),
            Key::PageDown => self.change_volume(stop, -LEAP, cx),
            Key::Home if self.volume(stop, cx.state).is_some() => self.set_volume(stop, 0.0, cx),
            Key::End if self.volume(stop, cx.state).is_some() => self.set_volume(stop, 100.0, cx),
            _ => return false,
        }
        true
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Scenery => self.follow(cx),
            What::Settings if self.pane.as_ref().is_some_and(|pane| pane.desk != desk_of(cx.state)) => {
                self.dress(cx);
            }
            What::Song => {
                if let Some(title) = &mut self.title {
                    title.follow(self.begun, cx);
                }
            }
            _ => {}
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        let now = cx.now;
        if self.spots.is_none() {
            self.furnish(cx);
            if let Some(spots) = &self.spots {
                spots.arrive();
            }
        }
        self.walls.tidy(cx);
        self.going.retain(|(group, layer, until)| {
            if *until > now {
                cx.orders.wake_at(*until);
                return true;
            }
            group.remove(layer);
            false
        });
        if let Some(spots) = &mut self.spots {
            spots.listen(&self.map, cx);
        }
    }

    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        let result = match result.downcast::<Option<Sharp>>() {
            Ok(sharp) => {
                match *sharp {
                    Some(sharp) if self.phase == Phase::Open => self.walls.arrived(&sharp, cx),
                    _ => self.walls.missed(),
                }
                return;
            }
            Err(result) => result,
        };
        if let Ok(covers) = result.downcast::<Covers>() {
            for (known, new) in self.covers.iter_mut().zip(*covers) {
                *known = known.take().or(new);
            }
            if let Some(pane) = &self.pane {
                pane.paint_covers_again(&self.covers, cx);
            }
        }
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let (Some(spots), Some(pane)) = (&self.spots, &self.pane) else { return Vec::new() };
        let scenery = &view.state.scenery;
        let mut names = Vec::new();
        for (index, spot) in scenery.spots().iter().enumerate().take(spots.len()) {
            let name = spots.place(index).name();
            let volume = f32::from(spot.volume) / 100.0;
            names.push(Named { area: spots.name_area(index), name: name.to_owned(), role: Role::Switch(spot.on) });
            let name = format!("{name} {}", crate::words::either("음량", "volume"));
            names.push(Named { area: spots.knob_area(index), name, role: Role::Slider(volume) });
        }
        for part in pane::Part::ALL {
            let role = match part {
                pane::Part::Scene(index) => Role::Entry(Scene::ALL[index] == scenery.scene),
                pane::Part::Play => Role::Button,
                pane::Part::Volume => Role::Slider(f32::from(scenery.volume) / 100.0),
                pane::Part::Sleep => Role::Switch(scenery.sleep),
                pane::Part::Duck => Role::Switch(scenery.duck),
            };
            let playing = part == pane::Part::Play && scenery.playing;
            let name = if playing { crate::words::pause() } else { part.name() };
            names.push(Named { area: pane.area_of(part), name: name.to_owned(), role });
        }
        names
    }

    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        match step {
            // Ripples as on the approved pictures.
            "still" => {
                if let Some(spots) = &mut self.spots {
                    spots.stand_still(&self.map);
                }
            }
            "follow" => cx.send(Command::Theme(ThemeChoice::Follow)),
            "pause" => cx.send(Command::PlayScenery(false)),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use crate::screens::Screen;
    use crate::shown::Shown;
    use crate::state::Part;
    use tsuta_ui::graphics::Device;
    use tsuta_ui::layers::Stage;

    struct Trial {
        state: State,
        canvas: Canvas,
        shown: Shown,
    }

    impl Trial {
        fn new() -> Trial {
            let state = demo::state_of(Some(Screen::Sound), Part::Usual, false);
            let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
            let screen = Rect::new(0.0, 0.0, 1600.0, 900.0);
            let room = Room { screen, work: screen, bar: Rect::new(0.0, 0.0, 1600.0, 44.0), ..Room::default() };
            let stage = Stage::without_window(&canvas.device, 1.0);
            let mut shown = Shown::new(Some(Screen::Sound), Box::new(Sound::default()), stage, room, 1.0, Part::Usual);
            shown.place(&state, &mut canvas);
            shown.layers(&state, &mut canvas);
            shown.ask(&state, &mut canvas, |panel, cx| panel.opened(cx));
            shown.ask(&state, &mut canvas, |panel, cx| panel.woke(cx));
            Trial { state, canvas, shown }
        }

        /// Carries out what the panel asked for, and tells what it was.
        fn settle(&mut self) -> Vec<String> {
            let commands = std::mem::take(&mut self.shown.orders.commands);
            for command in &commands {
                if let Some(what) = self.state.apply(command) {
                    self.shown.ask(&self.state, &mut self.canvas, |panel, cx| panel.changed(what, cx));
                }
            }
            commands.iter().map(|command| format!("{command:?}")).collect()
        }

        fn point(&mut self, pointer: Pointer) -> Vec<String> {
            self.shown.pointer(&self.state, &mut self.canvas, pointer, Mods::default());
            self.settle()
        }

        fn press(&mut self, x: f32, y: f32) -> Vec<String> {
            let at = Point { x, y };
            let mut commands = self.point(Pointer::Down(at, Button::Left, 1));
            commands.extend(self.point(Pointer::Up(at, Button::Left)));
            commands
        }

        fn key(&mut self, key: Key) -> Vec<String> {
            self.shown.key(&self.state, &mut self.canvas, key, Mods::default());
            self.settle()
        }
    }

    #[test]
    fn sounds_are_pressed_and_dragged() {
        let mut trial = Trial::new();
        // The name of the birds, then the empty middle of their ring.
        assert_eq!(trial.press(706.0, 199.0), ["SpotOn(0, false)"]);
        assert_eq!(trial.press(706.0, 142.0), ["SpotOn(0, true)"]);
        // A press on the line of a ring that goes nowhere means nothing. The waves have a radius of 89.8.
        assert!(trial.press(263.0, 438.0).is_empty());
        trial.point(Pointer::Down(Point { x: 263.0, y: 438.0 }, Button::Left, 1));
        assert_eq!(trial.point(Pointer::Move(Point { x: 263.0, y: 459.0 })), ["SpotVolume(1, 44)"]);
        assert_eq!(trial.point(Pointer::Move(Point { x: 263.0, y: 528.0 })), ["SpotVolume(1, 0)"]);
        assert!(trial.point(Pointer::Up(Point { x: 263.0, y: 528.0 }, Button::Left)).is_empty());
        // Who presses a sound while all is silent wants to hear it.
        trial.press(1213.0, 764.0);
        assert!(!trial.state.scenery.playing);
        assert_eq!(trial.press(1396.0, 418.0), ["SpotOn(3, true)", "PlayScenery(true)"]);
        // The sky belongs to nobody.
        assert!(trial.press(1000.0, 90.0).is_empty());
    }

    #[test]
    fn everything_works_with_keys() {
        let mut trial = Trial::new();
        assert_eq!(trial.key(Key::Down), ["SceneryVolume(65)"]);
        assert_eq!(trial.key(Key::Space), ["PlayScenery(false)"]);
        assert_eq!(trial.key(Key::Space), ["PlayScenery(true)"]);
        trial.key(Key::Tab);
        assert_eq!(trial.key(Key::Up), ["SpotVolume(0, 41)"]);
        assert_eq!(trial.key(Key::Enter), ["SpotOn(0, false)"]);
        // Past the other sounds to the second landscape.
        (0..5).for_each(|_| drop(trial.key(Key::Tab)));
        assert_eq!(trial.key(Key::Enter), ["Scene(Greenhouse)"]);
        assert_eq!(trial.state.scenery.scene, Scene::Greenhouse);
        let names = trial.shown.panel.names(&trial.shown.view(&trial.state));
        assert_eq!(names.len(), 4 * 2 + pane::Part::ALL.len());
        assert!(names.iter().all(|named| !named.name.is_empty() && !named.area.is_empty()));
    }
}
