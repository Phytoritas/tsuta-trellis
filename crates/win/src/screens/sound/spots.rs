//! The sounds in the picture. Each has a ring whose size is its volume, a name on the lower end of the ring, and
//! ripples that are as strong as it is loud right now.

use super::layout::rings::{ICON, KNOB, KNOB_DOT, LINE, NAME, NAME_RADIUS, NAME_SPACES, NAME_TEXT, NEAR, RIPPLE};
use super::map::Map;
use super::{snapped, whole};
use crate::panel::Cx;
use crate::parts;
use crate::scenery::{Place, Spot};
use crate::words::either;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Canvas, Shade, Style, Weight};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion, Ring};
use tsuta_ui::motion::Curve;
use tsuta_ui::theme::{DESK_LIGHT, Desk};

const WHITE: Color = Color::rgb(0xFFFFFF);
/// The dark green of lines and shadows around the white rings.
const DEEP: Color = Color::rgb(0x042C22);
/// The knob lies up and to the right.
const DIAGONAL: f32 = 0.708;
/// Around the knob and the name, for their shadows.
const KNOB_ROOM: f32 = 8.0;
const NAME_ROOM: f32 = 30.0;

/// A ripple needs this long, and the next one sets out in the middle of it.
const WAVE: Duration = Duration::from_millis(4200);
const RIPPLE_CURVE: Curve = Curve::new(0.2, 0.6, 0.4, 1.0);
/// How often the loudness is asked for.
const LISTEN: Duration = Duration::from_millis(100);
/// The sounds have a level near 0.04, and this makes the usual range fill the scale from 0 to 1.
const LOUD: f32 = 9.0;

/// What of a sound lies under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name,
    Ring,
}

struct Sound {
    place: Place,
    now: Spot,
    at: Point,
    most: f32,
    radius: f32,
    layer: Layer,
    /// Only one of these can be seen.
    on: Layer,
    off: Layer,
    glow: Layer,
    dark: Layer,
    /// Whether the shade and the light are there.
    lit: [bool; 2],
    halo: Layer,
    rim: Layer,
    hair: Layer,
    dashes: Layer,
    knob: Layer,
    /// Painted with the width of the words that are on it.
    name: Layer,
    width: f32,
    /// Width of the layer, whatever the volume is.
    room: f32,
    touched: Layer,
    /// Both ripples together, as bright as the sound is loud.
    waves: Layer,
    ripples: [Layer; 2],
    /// When the next ripple sets out and which one it is. None while it is silent.
    next: Option<(Instant, usize)>,
    level: f32,
    shown_level: f32,
}

pub struct Spots {
    pub layer: Layer,
    list: Vec<Sound>,
    /// The shade of a silent sound and the light of one that plays, made when they are needed.
    lights: [Option<Arc<Picture>>; 2],
    desk: &'static Desk,
    scale: f32,
    /// Ripples stand still, for pictures.
    pub still: bool,
}

impl Spots {
    pub fn new(map: &Map, places: Vec<Place>, desk: &'static Desk, cx: &mut Cx) -> Spots {
        let layer = cx.stage.group();
        let volumes = cx.state.scenery.spots();
        let known = places.into_iter().zip(&map.spots).zip(volumes);
        let list = known
            .map(|((place, at), now)| {
                let sound = Sound::new(place, *at, *now, map, desk, cx);
                layer.add(&sound.layer);
                sound
            })
            .collect();
        let mut spots = Spots { layer, list, lights: [None, None], desk, scale: cx.scale, still: false };
        for index in 0..spots.list.len() {
            spots.list[index].stretch(Motion::AT_ONCE, cx.scale);
            spots.light(index, cx);
        }
        spots
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Paints the name and the volume anew.
    fn write(&mut self, index: usize, cx: &mut Cx) {
        let (desk, scale) = (self.desk, self.scale);
        let sound = &mut self.list[index];
        let (words, room) = (volume_words(sound.now), sound.room);
        let width = whole(name_width(cx.canvas, sound.place.name(), &words), scale);
        sound.width = width;
        sound.touched.size_to(width, NAME, Motion::AT_ONCE);
        let (place, on) = (&sound.place, sound.now.on);
        cx.stage.paint_again(&sound.name, cx.canvas, |canvas| paint_name(canvas, room, width, place, &words, on, desk));
    }

    /// The light or the shade around a ring, from the first moment in which it can be seen.
    fn light(&mut self, index: usize, cx: &Cx) {
        let (sound, desk) = (&mut self.list[index], self.desk);
        let on = usize::from(sound.now.on);
        if std::mem::replace(&mut sound.lit[on], true) {
            return;
        }
        let picture = self.lights[on].get_or_insert_with(|| if on == 1 { glow() } else { dark(desk) });
        let side = sound.most * LIGHT_SIDE;
        let light = cx.stage.photo(picture, side, side);
        light.move_to(Point { x: -side / 2.0, y: -side / 2.0 }, Motion::AT_ONCE);
        [&sound.dark, &sound.glow][on].add(&light);
    }

    /// Goes to the volumes of the state.
    pub fn follow(&mut self, map: &Map, motion: Motion, cx: &mut Cx) {
        for index in 0..self.list.len() {
            let Some(now) = cx.state.scenery.spots().get(index).copied() else { continue };
            let before = std::mem::replace(&mut self.list[index].now, now);
            if before == now {
                continue;
            }
            if before.on != now.on {
                self.light(index, cx);
                let sound = &self.list[index];
                let motion = Motion::new(180, Curve::EVEN);
                sound.on.fade_to(f32::from(now.on), motion);
                sound.off.fade_to(f32::from(!now.on), motion);
            }
            let sound = &mut self.list[index];
            sound.radius = map.radius(&sound.place, now.volume);
            self.write(index, cx);
            self.list[index].stretch(motion, cx.scale);
        }
        self.listen(map, cx);
    }

    /// Sends out ripples and asks how loud everything is. Runs while something can be heard.
    pub fn listen(&mut self, map: &Map, cx: &mut Cx) {
        if self.still {
            return;
        }
        let playing = cx.state.scenery.playing;
        let mut next: Option<Instant> = None;
        for (index, sound) in self.list.iter_mut().enumerate() {
            if !playing || !sound.now.on {
                if sound.next.take().is_some() {
                    (sound.level, sound.shown_level) = (0.0, 0.0);
                    sound.waves.fade_to(0.0, Motion::new(260, Curve::EVEN));
                }
                continue;
            }
            // The level does not know the volume, so a ring at nothing would still send out ripples.
            let loud = if sound.now.volume == 0 { 0.0 } else { ((cx.state.level)(index) * LOUD).clamp(0.0, 1.0) };
            let (at, ripple) = sound.next.unwrap_or_else(|| {
                sound.ripples.iter().for_each(|ripple| ripple.fade_to(0.0, Motion::AT_ONCE));
                (cx.now, 0)
            });
            sound.level += (loud - sound.level) * 0.55;
            let bright = if sound.level < 0.01 { 0.0 } else { 0.4 + 0.6 * sound.level };
            if (bright - sound.shown_level).abs() > 0.015 {
                sound.shown_level = bright;
                sound.waves.fade_to(bright, Motion::new(120, Curve::STEADY));
            }
            sound.next = Some(if cx.now >= at {
                sound.send_out(ripple, map.reach(index, sound.radius));
                (cx.now + WAVE / 2, 1 - ripple)
            } else {
                (at, ripple)
            });
            next = Some(cx.now + LISTEN);
        }
        if let Some(next) = next {
            cx.orders.wake_at(next);
        }
    }

    /// Ripples as they stand on the approved picture.
    pub fn stand_still(&mut self, map: &Map) {
        self.still = true;
        for (index, sound) in self.list.iter().enumerate() {
            let reach = map.reach(index, sound.radius);
            for (ripple, (grown, bright)) in sound.ripples.iter().zip([(1.17, 0.62), (1.36, 0.3)]) {
                ripple.radius_to((sound.radius + 0.9) * reach.min(grown), Motion::AT_ONCE);
                ripple.fade_to(bright, Motion::AT_ONCE);
            }
            sound.waves.fade_to(f32::from(sound.now.on), Motion::AT_ONCE);
        }
    }

    /// The rings grow into their places.
    pub fn arrive(&self) {
        for sound in &self.list {
            sound.layer.scale_to(0.9, Motion::AT_ONCE);
            sound.layer.scale_to(1.0, Motion::new(360, Curve::SETTLE));
        }
    }

    pub fn at(&self, at: Point) -> Option<(usize, Part)> {
        let name = (0..self.list.len()).rev().find(|index| self.name_area(*index).contains(at));
        if let Some(index) = name {
            return Some((index, Part::Name));
        }
        let beside = |index: &usize| self.distance(*index, at) - self.list[*index].radius;
        let near = (0..self.list.len()).filter(|index| beside(index) <= NEAR);
        near.min_by(|one, other| beside(one).abs().total_cmp(&beside(other).abs())).map(|index| (index, Part::Ring))
    }

    pub fn distance(&self, index: usize, at: Point) -> f32 {
        let middle = self.list[index].at;
        (at.x - middle.x).hypot(at.y - middle.y)
    }

    pub fn radius(&self, index: usize) -> f32 {
        self.list[index].radius
    }

    pub fn place(&self, index: usize) -> &Place {
        &self.list[index].place
    }

    /// The name with the volume as it is seen.
    pub fn name_area(&self, index: usize) -> Rect {
        let sound = &self.list[index];
        let place = sound.name_place(self.scale);
        Rect::new(sound.at.x + place.x, sound.at.y + place.y, sound.width, NAME)
    }

    pub fn knob_area(&self, index: usize) -> Rect {
        let sound = &self.list[index];
        let far = sound.radius * DIAGONAL;
        Rect::new(sound.at.x + far - KNOB, sound.at.y - far - KNOB, KNOB * 2.0, KNOB * 2.0)
    }

    /// The name under the pointer is a little lighter.
    pub fn touch(&self, over: Option<usize>, pressed: bool) {
        for (index, sound) in self.list.iter().enumerate() {
            let light = if over != Some(index) {
                0.0
            } else if pressed {
                0.22
            } else {
                0.14
            };
            sound.touched.fade_to(light, Motion::new(110, Curve::EVEN));
        }
    }
}

impl Sound {
    fn new(place: Place, at: Point, now: Spot, map: &Map, desk: &Desk, cx: &mut Cx) -> Sound {
        let scale = cx.scale;
        let at = Point { x: snapped(at.x, scale), y: snapped(at.y, scale) };
        let (most, radius) = (map.most(&place), map.radius(&place, now.volume));
        let stage = cx.stage;
        let ring = |most: f32, width: f32, color: Color| stage.ring(Ring { most, ..Ring::new(radius, width, color) });
        let (layer, on, off, waves) = (stage.group(), stage.group(), stage.group(), stage.group());
        let ripples = [(); 2].map(|()| ring(most * 1.8, RIPPLE, WHITE.alpha(0.95)));
        for ripple in &ripples {
            ripple.fade_to(0.0, Motion::AT_ONCE);
            waves.add(ripple);
        }
        waves.fade_to(0.0, Motion::AT_ONCE);
        let (glow, dark) = (stage.group(), stage.group());
        let halo = ring(most + LINE, LINE, WHITE);
        let rim = ring(most + LINE * 2.0, 1.5, DEEP.alpha(0.3));
        let hair = ring(most, 1.0, DEEP.alpha(0.14));
        let dashes = stage.ring(Ring { most, dashes: Some((1.25, 1.75)), ..Ring::new(radius, LINE, WHITE) });
        let side = whole((KNOB + KNOB_ROOM) * 2.0, scale);
        let knob = stage.painted(cx.canvas, side, side, |canvas| paint_knob(canvas, side));
        [&glow, &rim, &halo, &hair, &knob].into_iter().for_each(|part| on.add(part));
        [&dark, &dashes].into_iter().for_each(|part| off.add(part));
        let room = name_room(cx.canvas, place.name(), scale);
        let words = volume_words(now);
        let width = whole(name_width(cx.canvas, place.name(), &words), scale);
        let name = stage.painted(cx.canvas, room, whole(NAME + NAME_ROOM * 2.0, scale), |canvas| {
            paint_name(canvas, room, width, &place, &words, now.on, desk);
        });
        let touched = stage.plate(width, NAME, NAME_RADIUS, WHITE);
        touched.fade_to(0.0, Motion::AT_ONCE);
        on.fade_to(f32::from(now.on), Motion::AT_ONCE);
        off.fade_to(f32::from(!now.on), Motion::AT_ONCE);
        [&waves, &off, &on, &name, &touched].into_iter().for_each(|part| layer.add(part));
        layer.move_to(at, Motion::AT_ONCE);
        Sound {
            place,
            now,
            at,
            most,
            radius,
            layer,
            on,
            off,
            glow,
            dark,
            lit: [false; 2],
            halo,
            rim,
            hair,
            dashes,
            knob,
            name,
            width,
            room,
            touched,
            waves,
            ripples,
            next: None,
            level: 0.0,
            shown_level: 0.0,
        }
    }

    /// Where the name lies, counted from the middle of the ring.
    fn name_place(&self, scale: f32) -> Point {
        Point { x: snapped(-self.width / 2.0, scale), y: snapped(self.radius - NAME / 2.0, scale) }
    }

    /// Everything that depends on the radius goes there together.
    fn stretch(&self, motion: Motion, scale: f32) {
        let radius = self.radius;
        self.glow.scale_to(radius / self.most, motion);
        self.dark.scale_to(radius / self.most, motion);
        self.halo.radius_to(radius + LINE / 2.0, motion);
        self.rim.radius_to(radius + LINE + 0.75, motion);
        self.hair.radius_to(radius - 0.5, motion);
        self.dashes.radius_to(radius - LINE / 2.0, motion);
        let (knob, half) = (radius * DIAGONAL, whole((KNOB + KNOB_ROOM) * 2.0, scale) / 2.0);
        self.knob.move_to(Point { x: knob - half, y: -knob - half }, motion);
        let name = self.name_place(scale);
        self.touched.move_to(name, motion);
        let left = snapped(-self.room / 2.0, scale);
        self.name.move_to(Point { x: left, y: name.y - NAME_ROOM }, motion);
    }

    fn send_out(&self, ripple: usize, reach: f32) {
        let ripple = &self.ripples[ripple];
        let motion = Motion::new(WAVE.as_millis() as u64, RIPPLE_CURVE);
        let from = self.radius + 0.9;
        ripple.radius_to(from, Motion::AT_ONCE);
        ripple.radius_to(from * reach.min(1.34 + 0.3 * self.level), motion);
        ripple.fade_to(1.0, Motion::AT_ONCE);
        ripple.fade_to(0.0, motion);
    }
}

const LETTERS: Style = Style::new(NAME_TEXT, Weight::Bold).tracked(-0.025);
const VOLUME: Style = Style::new(NAME_TEXT, Weight::Medium).tracked(-0.025).tabular();

fn volume_words(spot: Spot) -> String {
    if spot.on { format!("{}%", spot.volume) } else { either("꺼짐", "Off").to_owned() }
}

fn name_width(canvas: &mut Canvas, name: &str, words: &str) -> f32 {
    let (before, between, after) = NAME_SPACES;
    before + ICON + between * 2.0 + canvas.width(name, LETTERS) + canvas.width(words, VOLUME) + after
}

/// Width of the layer for a name, whatever its volume is.
fn name_room(canvas: &mut Canvas, name: &str, scale: f32) -> f32 {
    let widest = name_width(canvas, name, "100%").max(name_width(canvas, name, either("꺼짐", "Off")));
    whole(widest + NAME_ROOM * 2.0, scale)
}

fn paint_name(canvas: &mut Canvas, room: f32, width: f32, place: &Place, words: &str, on: bool, desk: &Desk) {
    let area = canvas.snapped(Rect::new((room - width) / 2.0, NAME_ROOM, width, NAME));
    // A sound that plays has the light green of the theme on every picture.
    let (ground, ink, soft, mark) = if on {
        (DESK_LIGHT.band, DESK_LIGHT.ink, DESK_LIGHT.ink_soft, DESK_LIGHT.chosen)
    } else {
        (desk.sheet, desk.ink_soft, desk.ink_soft, desk.ink_soft)
    };
    let shade = Shade { down: 8.0, blur: 20.0, grow: -4.0, color: Color::rgb(0x041E16).alpha(0.42) };
    canvas.shade(area, NAME_RADIUS, shade);
    canvas.outline(area.inset(-1.0, -1.0), NAME_RADIUS + 1.0, 1.0, DEEP.alpha(0.12));
    canvas.round(area, NAME_RADIUS, ground);
    let (before, between, _) = NAME_SPACES;
    let icon = Rect::new(area.x + before, area.y + (NAME - ICON) / 2.0, ICON, ICON);
    parts::sign(canvas, place.icon, icon, mark);
    let (name, left) = (place.name(), icon.right() + between);
    let wide = canvas.width(name, LETTERS);
    canvas.text(name, Rect::new(left, area.y, wide + 4.0, NAME), LETTERS, ink);
    let left = left + wide + between;
    canvas.text(words, Rect::new(left, area.y, area.right() - left, NAME), VOLUME, soft);
}

fn paint_knob(canvas: &mut Canvas, side: f32) {
    let knob = Rect::new(0.0, 0.0, side, side).centered(KNOB * 2.0, KNOB * 2.0);
    let shade = Shade { down: 2.0, blur: 6.0, grow: 0.0, color: Color::rgb(0x041E16).alpha(0.4) };
    canvas.shade(knob, KNOB, shade);
    canvas.outline(knob.inset(-1.5, -1.5), KNOB + 1.5, 1.5, DEEP.alpha(0.3));
    canvas.circle(knob.center(), KNOB, WHITE);
    canvas.circle(knob.center(), KNOB_DOT, DESK_LIGHT.accent);
}

/// Side of the light around a ring, in radii.
const LIGHT_SIDE: f32 = 2.8;
/// So soft a picture needs few pixels.
const LIGHT_PIXELS: u32 = 150;

/// A round picture from a colour for every place, which is counted in radii.
fn round_light(color: impl Fn(f32, f32) -> Color) -> Arc<Picture> {
    let place = |pixel: u32| ((pixel as f32 + 0.5) / LIGHT_PIXELS as f32 - 0.5) * LIGHT_SIDE;
    let mut pixels = Vec::with_capacity((LIGHT_PIXELS * LIGHT_PIXELS * 4) as usize);
    for y in 0..LIGHT_PIXELS {
        for x in 0..LIGHT_PIXELS {
            let color = color(place(x), place(y));
            pixels.extend([color.b, color.g, color.r, 1.0].map(|part| (part * color.a * 255.0).round() as u8));
        }
    }
    Arc::new(Picture { width: LIGHT_PIXELS, height: LIGHT_PIXELS, pixels })
}

/// How much of a shadow is there, so far beside its border.
fn soft_edge(beside: f32, spread: f32) -> f32 {
    1.0 / (1.0 + (beside / spread * 1.7).exp())
}

/// A little light at the inner side of a ring, and its shadow outside.
fn glow() -> Arc<Picture> {
    round_light(|x, y| {
        let distance = x.hypot(y);
        if distance < 1.01 {
            WHITE.alpha(((distance / std::f32::consts::SQRT_2 - 0.58) / 0.42).max(0.0) * 0.26)
        } else {
            DEEP.alpha(0.2 * soft_edge(x.hypot(y - 0.055) - 1.0, 0.12))
        }
    })
}

/// A silent sound lies in the shade, so that its dashes are seen on bright pictures too.
fn dark(desk: &Desk) -> Arc<Picture> {
    let night = desk.theme.dark;
    let shade = Color::rgb(0x022018);
    round_light(move |x, y| {
        let distance = x.hypot(y);
        if distance > 1.0 {
            shade.alpha(0.5 * soft_edge(distance - 1.075, 0.1))
        } else if night {
            shade.alpha(0.0)
        } else {
            shade.alpha(0.28 + 0.14 * (distance / 0.88).min(1.0))
        }
    })
}
