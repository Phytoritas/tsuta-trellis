//! The rows as layers that Windows moves. At both ends the list is cut into thin strips, each fainter than the one
//! before, so rows go away softly while they are only moved.

use super::rows::{Face, List};
use super::{L, paint_row};
use crate::panel::Cx;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Instant;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion, Stage};
use tsuta_ui::motion::Curve;
use tsuta_ui::theme::Desk;

/// The strips of a soft end and the height of each.
const STRIPS: usize = 4;
const STRIP: f32 = 5.0;
/// A screen of recent rows plus the next and previous selection.
const SPARES: usize = 14;
/// Height of a soft end. What is chosen never rests in it.
pub const EDGE: f32 = STRIPS as f32 * STRIP;

/// A part of the list that is cut off above and below.
struct Slice {
    frame: Layer,
    rows: Layer,
    chosen: Layer,
    over: Layer,
    top: f32,
    height: f32,
}

impl Slice {
    fn new(stage: &Stage, list: Rect, top: f32, height: f32, desk: &Desk) -> Slice {
        let frame = stage.plate(list.w, height, 0.0, Color::rgb(0).alpha(0.0));
        frame.move_to(Point { x: list.x, y: list.y + top }, Motion::AT_ONCE);
        frame.cut_to([0.0; 4], Motion::AT_ONCE);
        let rows = stage.group();
        let over = stage.plate(list.w, L.row, L.row_radius, desk.fill);
        over.fade_to(0.0, Motion::AT_ONCE);
        let chosen = stage.plate(list.w, L.row, L.row_radius, desk.chosen);
        rows.add(&over);
        rows.add(&chosen);
        frame.add(&rows);
        stage.above.add(&frame);
        Slice { frame, rows, chosen, over, top, height }
    }

    fn move_to(&self, scroll: f32, motion: Motion) {
        self.rows.move_to(Point { x: 0.0, y: -scroll - self.top }, motion);
    }

    /// The motion for something between two places in the list. What cannot be seen here needs no animation, each of
    /// which costs time at its beginning.
    fn motion(&self, (from, to): (f32, f32), scroll: f32, motion: Motion) -> Motion {
        let seen = from < scroll + self.top + self.height && to > scroll + self.top;
        if seen { motion } else { Motion::AT_ONCE }
    }
}

/// A strip of a soft end with its own copies of the rows that touch it.
struct Strip {
    slice: Slice,
    /// How much of the rows is taken away when more of them is hidden behind this end.
    loss: f32,
    upper: bool,
    strength: Cell<f32>,
    rows: BTreeMap<usize, Layer>,
}

pub struct Band {
    width: f32,
    middle: Slice,
    ends: Vec<Strip>,
    bar: Layer,
    pub rows: BTreeMap<usize, (Layer, Face)>,
    /// Recent pictures for rows that moved or return with Backspace.
    spare: Vec<(Layer, Face)>,
}

impl Band {
    pub fn new(list: Rect, cx: &mut Cx) -> Band {
        let (stage, desk) = (cx.stage, cx.view.desk);
        let step = cx.canvas.snap(STRIP);
        let edge = step * STRIPS as f32;
        let middle = Slice::new(stage, list, edge, (list.h - 2.0 * edge).max(0.0), desk);
        let strip = |index: usize, upper: bool| {
            let top = if upper { index as f32 * step } else { list.h - (index + 1) as f32 * step };
            let loss = 1.0 - (index as f32 + 0.5) / STRIPS as f32;
            Strip {
                slice: Slice::new(stage, list, top, step, desk),
                loss,
                upper,
                strength: Cell::new(1.0),
                rows: BTreeMap::new(),
            }
        };
        let ends = (0..2 * STRIPS).map(|index| strip(index % STRIPS, index < STRIPS)).collect();
        let bar = stage.plate(3.0, 28.0, 1.5, desk.ink_faint.fade(0.6));
        stage.above.add(&bar);
        Band { width: list.w, middle, ends, bar, rows: BTreeMap::new(), spare: Vec::new() }
    }

    fn slices(&self) -> impl Iterator<Item = &Slice> {
        std::iter::once(&self.middle).chain(self.ends.iter().map(|end| &end.slice))
    }

    pub fn remove(self, stage: &Stage) {
        for slice in self.slices() {
            stage.above.remove(&slice.frame);
        }
        stage.above.remove(&self.bar);
    }

    /// How far the list is scrolled at this moment.
    pub fn at(&self, now: Instant) -> f32 {
        -self.middle.rows.place(now).y - self.middle.top
    }

    /// Moves the list. The furthest place tells whether anything is hidden below.
    pub fn scroll_to(&self, scroll: f32, furthest: f32, motion: Motion) {
        self.slices().for_each(|slice| slice.move_to(scroll, motion));
        for end in &self.ends {
            let hidden = if end.upper { scroll } else { furthest - scroll };
            let strength = 1.0 - end.loss * (hidden / EDGE).clamp(0.0, 1.0);
            if end.strength.replace(strength) != strength {
                end.slice.frame.fade_to(strength, motion);
            }
        }
    }

    pub fn show_bar(&self, area: Rect, shown: bool, motion: Motion) {
        self.bar.size_to(area.w, area.h, Motion::AT_ONCE);
        self.bar.move_to(Point { x: area.x, y: area.y }, motion);
        self.bar.fade_to(f32::from(shown), Motion::AT_ONCE);
    }

    /// Puts the ground of the chosen row there.
    pub fn choose(&self, top: f32, shown: bool, motion: Motion, now: Instant) {
        let (from, scroll) = (self.middle.chosen.place(now).y, self.at(now));
        let way = (from.min(top), from.max(top) + L.row);
        for slice in self.slices() {
            slice.chosen.move_to(Point { x: 0.0, y: top }, slice.motion(way, scroll, motion));
            slice.chosen.fade_to(f32::from(shown), Motion::AT_ONCE);
        }
    }

    /// Puts the ground of the row under the pointer there, or takes it away.
    pub fn point_at(&self, top: Option<f32>, strength: f32, now: Instant) {
        let (top, scroll) = (top.unwrap_or(self.middle.over.place(now).y), self.at(now));
        for slice in self.slices() {
            slice.over.move_to(Point { x: 0.0, y: top }, Motion::AT_ONCE);
            let motion = slice.motion((top, top + L.row), scroll, Motion::new(70, Curve::EVEN));
            slice.over.fade_to(strength, motion);
        }
    }

    /// Paints the rows that came into sight or changed, and lets go of the others. The list is moved between the
    /// two places.
    pub fn show(&mut self, list: &List, height: f32, (from, to): (f32, f32), face: impl Fn(usize) -> Face, cx: &mut Cx) {
        let (view, stage) = (cx.view, cx.stage);
        let seen = list.between(from, to + height);
        let faces = seen.clone().map(face).collect::<Vec<_>>();
        let gone: Vec<usize> = self
            .rows
            .iter()
            .filter_map(|(&index, (_, before))| {
                let now = index.checked_sub(seen.start).and_then(|at| faces.get(at));
                (now != Some(before)).then_some(index)
            })
            .collect();
        for index in gone {
            self.forget(index);
        }
        for (index, face) in seen.zip(faces) {
            let place = Point { x: 0.0, y: cx.canvas.snap(list.span(index).0) };
            if let Some((layer, _)) = self.rows.get(&index) {
                put(layer, place, cx.now);
                continue;
            }
            let layer = if let Some(at) = self.spare.iter().position(|(_, known)| *known == face) {
                self.spare.remove(at).0
            } else {
                stage.painted(cx.canvas, self.width, face.height, |canvas| paint_row(canvas, self.width, &face, &view))
            };
            layer.move_to(place, Motion::AT_ONCE);
            self.middle.rows.add(&layer);
            self.rows.insert(index, (layer, face));
        }
        self.spare.drain(..self.spare.len().saturating_sub(SPARES));
        for end in &mut self.ends {
            end.show(list, from..to, &self.rows, cx);
        }
    }

    /// When browsing stops long enough for a preview, prepare the two possible
    /// single steps. Only visible rows need another ink colour.
    pub fn prepare(&mut self, list: &List, at: usize, cx: &mut Cx) {
        for index in [Some(at), list.step(at, -1), list.step(at, 1)].into_iter().flatten() {
            let Some((_, shown)) = self.rows.get(&index) else { continue };
            let face = Face { chosen: !shown.chosen, ..shown.clone() };
            if self.spare.iter().any(|(_, known)| *known == face) {
                continue;
            }
            let layer =
                cx.stage.painted(cx.canvas, self.width, face.height, |canvas| paint_row(canvas, self.width, &face, &cx.view));
            self.spare.push((layer, face));
        }
        self.spare.drain(..self.spare.len().saturating_sub(SPARES));
    }

    fn forget(&mut self, index: usize) {
        if let Some((layer, face)) = self.rows.remove(&index) {
            self.middle.rows.remove(&layer);
            self.spare.push((layer, face));
        }
        self.ends.iter_mut().for_each(|end| end.forget(index));
    }
}

impl Strip {
    fn show(&mut self, list: &List, way: Range<f32>, rows: &BTreeMap<usize, (Layer, Face)>, cx: &mut Cx) {
        let (top, height) = (self.slice.top, self.slice.height);
        let seen = list.between(way.start + top, way.end + top + height);
        let gone: Vec<usize> = self.rows.keys().copied().filter(|index| !seen.contains(index)).collect();
        gone.into_iter().for_each(|index| self.forget(index));
        for index in seen {
            let Some((row, _)) = rows.get(&index) else { continue };
            let copy = self.rows.entry(index).or_insert_with(|| {
                let copy = cx.stage.twin(row);
                self.slice.rows.add(&copy);
                copy
            });
            put(copy, Point { x: 0.0, y: cx.canvas.snap(list.span(index).0) }, cx.now);
        }
    }

    fn forget(&mut self, index: usize) {
        if let Some(copy) = self.rows.remove(&index) {
            self.slice.rows.remove(&copy);
        }
    }
}

fn put(layer: &Layer, place: Point, now: Instant) {
    if layer.place(now) != place {
        layer.move_to(place, Motion::AT_ONCE);
    }
}
