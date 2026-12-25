//! The panel at the lower right with the landscapes, the volume of all sounds together and three switches. It is made
//! of layers of its own, so that a light one and a dark one can fade into each other.

use super::layout::panel::*;
use super::map::Map;
use super::{snapped, whole};
use crate::panel::Cx;
use crate::parts;
use crate::scenery::{Scene, Scenery};
use crate::words::{self, either};
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::outline::Corner;
use tsuta_ui::theme::Desk;

/// Around the knob of the slider, for its shadow.
const KNOB_ROOM: f32 = 6.0;
/// Around the covers, for the outline of the chosen one.
const OUTLINE: f32 = CHOSEN.0 + CHOSEN.1 + 1.5;

const CHOSEN_NAME: Style = Style::new(COVER_TEXT, Weight::Bold);

pub type Covers = [Option<Arc<Picture>>; Scene::ALL.len()];

/// The parts that can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Scene(usize),
    Play,
    Volume,
    Sleep,
    Duck,
    Wallpaper,
}

impl Part {
    /// The scenes first, however many there are.
    pub const ALL: [Part; Scene::ALL.len() + 5] = {
        const SCENES: usize = Scene::ALL.len();
        let mut all = [Part::Play; SCENES + 5];
        let mut index = 0;
        while index < SCENES {
            all[index] = Part::Scene(index);
            index += 1;
        }
        (all[SCENES + 1], all[SCENES + 2], all[SCENES + 3]) = (Part::Volume, Part::Sleep, Part::Duck);
        all[SCENES + 4] = Part::Wallpaper;
        all
    };

    /// Counted from the corner of the panel.
    fn area(self, width: f32) -> Rect {
        let inner = width - SIDE * 2.0;
        match self {
            Part::Scene(index) => {
                let count = Scene::ALL.len() as f32;
                let cover = (inner - GAP * (count - 1.0)) / count;
                Rect::new(SIDE + index as f32 * (cover + GAP), TOP, cover, COVER + COVER_NAME.0 + COVER_NAME.1)
            }
            Part::Play => Rect::new(SIDE, PLAY, BUTTON, BUTTON),
            Part::Volume => {
                let left = BUTTON + BESIDE;
                Rect::new(SIDE + left, PLAY + BUTTON / 2.0, inner - left, SLIDER)
            }
            Part::Sleep => Rect::new(SIDE, ROWS, inner, ROW),
            Part::Duck => Rect::new(SIDE, ROWS + ROW, inner, ROW),
            Part::Wallpaper => Rect::new(SIDE, ROWS + ROW * 2.0, inner, ROW),
        }
    }

    fn switch(self, width: f32) -> Rect {
        let row = self.area(width);
        Rect::new(row.right() - SWITCH.0, row.y + (row.h - SWITCH.1) / 2.0, SWITCH.0, SWITCH.1)
    }

    pub fn name(self) -> &'static str {
        match self {
            Part::Scene(index) => Scene::ALL[index].name(),
            Part::Play => words::play(),
            Part::Volume => either("전체 음량", "All sounds"),
            Part::Sleep => either("한 시간 뒤 천천히 끄기", "Fade out after an hour"),
            Part::Wallpaper => words::wallpaper(),
            Part::Duck => either("노래가 나오면 작게", "Softer while music plays"),
        }
    }
}

struct Switch {
    ground: Layer,
    /// The knob in the colour of a switch that is off, and above it the white one.
    knobs: [Layer; 2],
    area: Rect,
}

impl Switch {
    fn new(area: Rect, on: bool, desk: &Desk, layer: &Layer, cx: &Cx) -> Switch {
        let side = area.h - SWITCH_EDGE * 2.0;
        let ground = cx.stage.plate(area.w, area.h, area.h / 2.0, desk.chosen);
        ground.move_to(Point { x: area.x, y: area.y }, Motion::AT_ONCE);
        let knobs = [desk.ink_soft, Color::rgb(0xFFFFFF)].map(|color| cx.stage.plate(side, side, side / 2.0, color));
        layer.add(&ground);
        knobs.iter().for_each(|knob| layer.add(knob));
        let switch = Switch { ground, knobs, area };
        switch.turn(on, Motion::AT_ONCE);
        switch
    }

    fn turn(&self, on: bool, motion: Motion) {
        let side = self.area.h - SWITCH_EDGE * 2.0;
        let x = if on { self.area.right() - SWITCH_EDGE - side } else { self.area.x + SWITCH_EDGE };
        self.ground.fade_to(f32::from(on), motion);
        self.knobs[1].fade_to(f32::from(on), motion);
        self.knobs.iter().for_each(|knob| knob.move_to(Point { x, y: self.area.y + SWITCH_EDGE }, motion));
    }
}

pub struct Pane {
    pub layer: Layer,
    pub desk: &'static Desk,
    at: Point,
    width: f32,
    shown: Scenery,
    covers: Layer,
    chosen: Layer,
    touched: Layer,
    button: Layer,
    words: Layer,
    number: Layer,
    fill: Layer,
    knob: Layer,
    switches: [Switch; 3],
}

/// The panel in whole pixels of the screen.
pub fn place(map: &Map, scale: f32) -> Rect {
    let pane = map.pane;
    Rect::new(snapped(pane.x, scale), snapped(pane.y, scale), whole(pane.w, scale), whole(pane.h, scale))
}

impl Pane {
    pub fn new(map: &Map, desk: &'static Desk, covers: &Covers, cx: &mut Cx) -> Pane {
        let (stage, scale, scenery) = (cx.stage, cx.scale, cx.state.scenery.clone());
        let place = place(map, scale);
        let (width, height, at) = (place.w, place.h, Point { x: place.x, y: place.y });
        let layer = stage.group();
        layer.move_to(at, Motion::AT_ONCE);
        let put = |part: &Layer, x: f32, y: f32| {
            part.move_to(Point { x: snapped(x, scale), y: snapped(y, scale) }, Motion::AT_ONCE);
            layer.add(part);
        };

        let ground = cx.state.ground;
        let around = parts::around(Rect::new(0.0, 0.0, width, height));
        let pane = stage.painted(cx.canvas, around.w, around.h, |canvas| {
            canvas.pane(Rect::new(-around.x, -around.y, width, height), desk, ground);
        });
        put(&pane, around.x, around.y);
        let touched = stage.plate(width, ROW, ROW_RADIUS, desk.fill);
        touched.fade_to(0.0, Motion::AT_ONCE);
        layer.add(&touched);

        let inner = whole(width - SIDE * 2.0 + OUTLINE * 2.0, scale);
        let pictures =
            stage.painted(cx.canvas, inner, whole(COVER + COVER_NAME.0 + COVER_NAME.1 + OUTLINE + 1.0, scale), |canvas| {
                paint_covers(canvas, width, covers, scenery.scene, desk);
            });
        put(&pictures, SIDE - OUTLINE, TOP - OUTLINE);
        let cover = Part::Scene(0).area(width);
        let (wide, high) = (whole(cover.w + OUTLINE * 2.0, scale), whole(COVER + OUTLINE * 2.0, scale));
        let chosen = stage.painted(cx.canvas, wide, high, |canvas| {
            let cover = Rect::new(OUTLINE, OUTLINE, cover.w, COVER);
            let (line, space) = CHOSEN;
            canvas.outline(cover.inset(-space, -space), COVER_RADIUS + space, space, desk.sheet);
            let out = line + space;
            canvas.outline(cover.inset(-out, -out), COVER_RADIUS + out, line, desk.accent);
        });
        layer.add(&chosen);

        let words = stage.painted(cx.canvas, whole(width, scale), whole(height, scale), |canvas| {
            paint_words(canvas, width, &scenery, desk);
        });
        put(&words, 0.0, 0.0);
        let number = stage.painted(cx.canvas, whole(NUMBER, scale), whole(SLIDER, scale), |canvas| {
            paint_number(canvas, scenery.volume, desk);
        });
        let slider = Part::Volume.area(width);
        put(&number, slider.right() - whole(NUMBER, scale), slider.y - SLIDER);
        let button = stage.painted(cx.canvas, whole(BUTTON, scale), whole(BUTTON, scale), |canvas| {
            paint_button(canvas, scenery.playing, desk);
        });
        let place = Part::Play.area(width);
        put(&button, place.x, place.y);
        let fill = stage.plate(TRACK, TRACK, TRACK / 2.0, desk.accent);
        fill.move_to(Point { x: slider.x, y: slider.center().y - TRACK / 2.0 }, Motion::AT_ONCE);
        layer.add(&fill);
        let side = (KNOB + KNOB_ROOM) * 2.0;
        let knob = stage.painted(cx.canvas, whole(side, scale), whole(side, scale), |canvas| paint_knob(canvas, side));
        layer.add(&knob);
        let switches = [(Part::Sleep, scenery.sleep), (Part::Duck, scenery.duck), (Part::Wallpaper, cx.state.settings.wallpaper)]
            .map(|(part, on)| Switch::new(part.switch(width), on, desk, &layer, cx));

        let shown = scenery;
        let pane = Pane {
            layer,
            desk,
            at,
            width,
            shown,
            covers: pictures,
            chosen,
            touched,
            button,
            words,
            number,
            fill,
            knob,
            switches,
        };
        pane.slide(Motion::AT_ONCE);
        pane.choose(Motion::AT_ONCE);
        pane
    }

    fn slide(&self, motion: Motion) {
        let track = Part::Volume.area(self.width);
        let long = track.w * f32::from(self.shown.volume) / 100.0;
        self.fill.size_to(long, TRACK, motion);
        let half = KNOB + KNOB_ROOM;
        self.knob.move_to(Point { x: track.x + long - half, y: track.center().y - half }, motion);
    }

    fn choose(&self, motion: Motion) {
        let index = Scene::ALL.iter().position(|scene| *scene == self.shown.scene).unwrap_or(0);
        let cover = Part::Scene(index).area(self.width);
        self.chosen.move_to(Point { x: cover.x - OUTLINE, y: cover.y - OUTLINE }, motion);
    }

    /// Goes to the state. A slider that is dragged moves at once.
    pub fn follow(&mut self, covers: &Covers, motion: Motion, cx: &mut Cx) {
        let now = cx.state.scenery.clone();
        let before = std::mem::replace(&mut self.shown, now);
        let (now, desk, width) = (&self.shown, self.desk, self.width);
        let calm = Motion::new(200, Curve::SETTLE);
        if now.scene != before.scene {
            self.choose(Motion::new(260, Curve::SETTLE));
            self.paint_covers_again(covers, cx);
        }
        if now.volume != before.volume {
            self.slide(motion);
            cx.stage.paint_again(&self.number, cx.canvas, |canvas| paint_number(canvas, now.volume, desk));
        }
        if now.playing != before.playing {
            cx.stage.paint_again(&self.button, cx.canvas, |canvas| paint_button(canvas, now.playing, desk));
        }
        if (now.sleep, now.sleeps_at) != (before.sleep, before.sleeps_at) {
            cx.stage.paint_again(&self.words, cx.canvas, |canvas| paint_words(canvas, width, now, desk));
        }
        self.switches[0].turn(now.sleep, calm);
        self.switches[1].turn(now.duck, calm);
        self.switches[2].turn(cx.state.settings.wallpaper, calm);
    }

    pub fn paint_covers_again(&self, covers: &Covers, cx: &mut Cx) {
        let (width, scene, desk) = (self.width, self.shown.scene, self.desk);
        cx.stage.paint_again(&self.covers, cx.canvas, |canvas| paint_covers(canvas, width, covers, scene, desk));
    }

    fn area(&self) -> Rect {
        Rect::new(self.at.x, self.at.y, self.width, HIGH)
    }

    pub fn holds(&self, at: Point) -> bool {
        self.area().contains(at)
    }

    /// Within the window.
    pub fn area_of(&self, part: Part) -> Rect {
        part.area(self.width).moved(self.at.x, self.at.y)
    }

    pub fn at(&self, at: Point) -> Option<Part> {
        // The knob of the slider sticks out at both ends.
        let wide = |part: Part| if part == Part::Volume { KNOB } else { 0.0 };
        Part::ALL.into_iter().find(|part| self.area_of(*part).inset(-wide(*part), 0.0).contains(at))
    }

    /// The volume from 0 to 100 that a place on the slider stands for.
    pub fn volume_at(&self, x: f32) -> u8 {
        let track = self.area_of(Part::Volume);
        ((x - track.x) / track.w * 100.0).round().clamp(0.0, 100.0) as u8
    }

    pub fn touch(&self, over: Option<Part>, pressed: bool) {
        let motion = Motion::new(110, Curve::EVEN);
        let row = over.filter(|part| matches!(part, Part::Scene(_) | Part::Sleep | Part::Duck | Part::Wallpaper));
        if let Some(part) = row {
            let area = part.area(self.width);
            let area = if matches!(part, Part::Scene(_)) { area.inset(-4.0, -4.0) } else { area.inset(-8.0, 0.0) };
            self.touched.size_to(area.w, area.h, Motion::AT_ONCE);
            self.touched.move_to(Point { x: area.x, y: area.y }, Motion::AT_ONCE);
        }
        self.touched.fade_to(f32::from(row.is_some()), motion);
        self.button.scale_to(if over == Some(Part::Play) && pressed { 0.94 } else { 1.0 }, motion);
    }
}

fn paint_covers(canvas: &mut Canvas, width: f32, covers: &Covers, chosen: Scene, desk: &Desk) {
    let dark = desk.theme.dark;
    for (index, (scene, cover)) in Scene::ALL.into_iter().zip(covers).enumerate() {
        let area = Part::Scene(index).area(width).moved(OUTLINE - SIDE, OUTLINE - TOP);
        let place = Rect::new(area.x, area.y, area.w, COVER);
        match cover {
            Some(cover) => canvas.picture(cover, place, COVER_RADIUS, 1.0),
            None => canvas.round(place, COVER_RADIUS, desk.fill_strong),
        }
        let (style, ink) =
            if scene == chosen { (CHOSEN_NAME, desk.ink) } else { (parts::plain(COVER_TEXT, dark), desk.ink_soft) };
        let line = Rect::new(area.x - 4.0, area.y + COVER + COVER_NAME.0, area.w + 8.0, COVER_NAME.1);
        canvas.text(scene.name(), line, style.aligned(Align::Center), ink);
    }
}

fn paint_words(canvas: &mut Canvas, width: f32, scenery: &Scenery, desk: &Desk) {
    let dark = desk.theme.dark;
    let track = Part::Volume.area(width);
    let above = Rect::new(track.x, track.y - SLIDER, track.w - NUMBER, SLIDER);
    canvas.text(Part::Volume.name(), above, parts::strong(), desk.ink);
    let line = Rect::new(track.x, track.center().y - TRACK / 2.0, track.w, TRACK);
    canvas.round(line, TRACK / 2.0, desk.fill_strong);
    for part in [Part::Sleep, Part::Duck, Part::Wallpaper] {
        let (row, switch) = (part.area(width), part.switch(width));
        let mut end = switch.x - BEFORE;
        if let Some(minute) = scenery.sleeps_at.filter(|_| part == Part::Sleep && scenery.sleep) {
            let clock = words::clock(minute);
            let wide = canvas.width(&clock, parts::fact(dark)) + 1.0;
            canvas.text(&clock, Rect::new(end - wide, row.y, wide, row.h), parts::fact(dark), desk.ink_soft);
            end -= wide + BEFORE;
        }
        canvas.text(part.name(), Rect::new(row.x, row.y, end - row.x, row.h), parts::body(dark), desk.ink);
        canvas.round(switch, SWITCH.1 / 2.0, desk.fill_strong);
        canvas.outline(switch, SWITCH.1 / 2.0, 1.0, desk.line);
    }
}

fn paint_number(canvas: &mut Canvas, volume: u8, desk: &Desk) {
    let area = Rect::new(0.0, 0.0, NUMBER, SLIDER);
    canvas.text(&format!("{volume}%"), area, parts::fact(desk.theme.dark).aligned(Align::Right), desk.ink_soft);
}

fn paint_button(canvas: &mut Canvas, playing: bool, desk: &Desk) {
    let area = Rect::new(0.0, 0.0, BUTTON, BUTTON);
    canvas.circle(area.center(), BUTTON / 2.0, desk.chosen);
    // Full and round, larger than the line icons of the bar.
    let sign = area.centered(SIGN, SIGN);
    let unit = sign.w / 24.0;
    if playing {
        for x in [8.0, 16.0] {
            let line = Rect::new(sign.x + (x - 1.5) * unit, sign.y + 3.5 * unit, 3.0 * unit, 17.0 * unit);
            canvas.round(line, 1.5 * unit, desk.chosen_ink);
        }
    } else {
        let corner = |(x, y)| Corner { at: Point { x: sign.x + x * unit, y: sign.y + y * unit }, radius: 1.2 };
        if let Some(shape) = canvas.shape_of(&[(7.0, 4.0), (20.0, 12.0), (7.0, 20.0)].map(corner)) {
            canvas.fill_shape(&shape, desk.chosen_ink);
        }
    }
}

fn paint_knob(canvas: &mut Canvas, side: f32) {
    let knob = Rect::new(0.0, 0.0, side, side).centered(KNOB * 2.0, KNOB * 2.0);
    canvas.shadow(knob, KNOB, 3.0, Color::rgb(0).alpha(0.34));
    canvas.outline(knob.inset(-1.0, -1.0), KNOB + 1.0, 1.0, Color::rgb(0x0A3222).alpha(0.22));
    canvas.circle(knob.center(), KNOB, Color::rgb(0xFFFFFF));
}
