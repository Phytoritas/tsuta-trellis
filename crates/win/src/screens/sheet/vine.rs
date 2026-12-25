//! The green outline that joins the open rows of all columns. It follows the choice, a little behind it, and stays
//! joined while a column scrolls. Bands are layers that only move. The stems between them change their form, so these
//! two narrow strips are painted again on the way.

use super::layout::*;
use crate::panel::{Cx, View};
use crate::parts;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::desk::{ROW_RADIUS, STEM_WIDTH};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;

const APPEAR: Motion = Motion::new(90, Curve::EVEN);
/// How quickly the bands follow. After a tenth of a second nine tenths of the way are done.
const PULL: f32 = 24.0;

/// Where a band should be. Those of the branches and the list count from the first row, however far it is scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Goal {
    /// In the window. None at a glance.
    pub rail: Option<Rect>,
    pub branch: Option<f32>,
    pub entry: Option<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    /// The row whose words stand on the band.
    pub key: Option<u64>,
    pub y: f32,
    pub h: f32,
}

/// How far the lists are scrolled, and where the rows of the second one are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lists {
    pub branches: f32,
    pub list: f32,
    pub room: Rect,
}

/// The upper edge and the height of a band on its way.
#[derive(Clone, Copy, Debug, Default)]
struct Band {
    at: (f32, f32),
    to: (f32, f32),
    shown: bool,
}

impl Band {
    /// A band that was away sets out from the given place, so that it grows out of the row before it.
    fn go(&mut self, to: Option<(f32, f32)>, from: f32) {
        if let Some(to) = to {
            if !self.shown {
                self.at = (from - to.1 / 2.0, to.1);
            }
            self.to = to;
        }
        self.shown = to.is_some();
    }

    fn step(&mut self, seconds: f32) -> bool {
        let part = 1.0 - (-seconds * PULL).exp();
        let near = |at: f32, to: f32| if (to - at).abs() < 0.3 { to } else { at + (to - at) * part };
        self.at = (near(self.at.0, self.to.0), near(self.at.1, self.to.1));
        self.is_moving()
    }

    fn is_moving(&self) -> bool {
        self.at != self.to
    }

    fn middle(&self) -> f32 {
        self.at.0 + self.at.1 / 2.0
    }
}

/// The words of a row in the colours of the band, seen only where the band is.
#[derive(Default)]
struct Words {
    layer: Option<Layer>,
    key: Option<u64>,
}

struct Layers {
    glass: Layer,
    /// The words and signs of the rail, its rows and the weather below them.
    rail: [Layer; 2],
    home: Layer,
    touch: Layer,
    first: Layer,
    branch: Layer,
    below: Layer,
    /// The band of a list whose first row is only open.
    open: Layer,
    stems: [Option<Layer>; 2],
    list: Layer,
    chosen: Layer,
    words: [Words; 2],
}

#[derive(Default)]
pub struct Vine {
    layers: Option<Layers>,
    frame: Frame,
    scale: f32,
    goal: Goal,
    rail: Band,
    branch: Band,
    entry: Band,
    /// The words that belong to the choice now.
    front: usize,
    /// The ends of the stems that were painted last.
    drawn: [Option<(f32, f32)>; 2],
    /// Stems whose rows can both be seen.
    joined: [bool; 2],
    touched: Option<Rect>,
    /// How the band of a list that comes in begins, and how it goes on.
    fresh: Option<(f32, Motion)>,
}

impl Vine {
    pub fn is_for(&self, frame: &Frame) -> bool {
        self.layers.is_some() && self.frame == *frame
    }

    /// Makes all layers anew. The bands stay where they are.
    pub fn make(&mut self, cx: &mut Cx, frame: Frame, rail_text: impl Fn(&mut Canvas, &View, usize)) {
        (self.frame, self.scale, self.drawn, self.touched) = (frame, cx.view.scale, [None; 2], None);
        self.joined = [false; 2];
        let (stage, view) = (cx.stage, cx.view);
        let theme = &view.desk.theme;
        stage.below.clear();
        stage.above.clear();
        let whole = |length: f32| (length * view.scale).ceil() / view.scale;

        let area = view.area;
        let glass = stage.painted(cx.canvas, area.w, area.h, |canvas| parts::floating_with_rail(canvas, frame.rail, &view));
        let home = frame.rail_row(0);
        let shine = stage.painted(cx.canvas, whole(home.w), whole(home.h), |canvas| {
            let row = Rect::new(0.0, 0.0, home.w, home.h);
            canvas.round(row, ROW_RADIUS, theme.side_chosen);
            canvas.outline(row, ROW_RADIUS, 1.0, theme.side_edge);
        });
        shine.move_to(corner(home), Motion::AT_ONCE);
        let plate = |w: f32, h: f32, color| stage.plate(w, h, ROW_RADIUS, color);
        let first = plate(home.w, home.h, theme.open);
        let hidden = |room: Rect| {
            let group = stage.group();
            group.size_to(room.w, room.h, Motion::AT_ONCE);
            group.move_to(corner(room), Motion::AT_ONCE);
            group.cut_to([0.0; 4], Motion::AT_ONCE);
            group
        };
        let branches = hidden(frame.branches);
        let branch = plate(frame.branches.w, BRANCH - INSET * 2.0, theme.open);
        branches.add(&branch);
        let below = hidden(frame.list);
        let open = plate(frame.list.w, SOUND, theme.open);
        below.add(&open);
        let touch = stage.plate(10.0, 10.0, ROW_RADIUS, view.desk.fill_strong);
        touch.fade_to(0.0, Motion::AT_ONCE);
        let rail = [0, 1].map(|half| {
            let area = frame.rail_halves()[half];
            let layer = stage.painted(cx.canvas, whole(area.w), whole(area.h), |canvas| {
                canvas.moved(-area.x, -area.y, |canvas| rail_text(canvas, &view, half));
            });
            layer.move_to(corner(area), Motion::AT_ONCE);
            layer
        });
        for layer in [&glass, &shine, &first, &branches, &below, &touch, &rail[0], &rail[1]] {
            stage.below.add(layer);
        }

        let list = hidden(frame.list);
        let chosen = plate(frame.list.w, 30.0, theme.chosen);
        list.add(&chosen);
        let words = Default::default();
        let stems = Default::default();
        stage.above.add(&list);
        let home = shine;
        self.layers = Some(Layers { glass, rail, home, touch, first, branch, below, open, stems, list, chosen, words });
        self.show_bands(Motion::AT_ONCE);
    }

    /// The narrow strips between the columns.
    fn strips(&self) -> [Rect; 2] {
        let frame = &self.frame;
        let from = frame.pane.x + frame.rail - RAIL_SIDE;
        let (top, bottom) = (frame.pane.y + RAIL_SIDE, frame.branches.bottom());
        [
            Rect::new(from, top, frame.branches.x - from, bottom - top),
            Rect::new(frame.branches.right(), frame.list.y, frame.list.x - frame.branches.right(), frame.list.h),
        ]
    }

    pub fn paint_glass(&self, cx: &mut Cx) {
        if let Some(layers) = &self.layers {
            let (view, rail) = (cx.view, self.frame.rail);
            cx.stage.paint_again(&layers.glass, cx.canvas, |canvas| parts::floating_with_rail(canvas, rail, &view));
        }
    }

    /// Paints the words of a half of the rail, in the places of the window.
    pub fn paint_rail(&self, cx: &mut Cx, half: usize, paint: impl FnOnce(&mut Canvas, &View)) {
        let Some(layers) = &self.layers else { return };
        let (view, area) = (cx.view, self.frame.rail_halves()[half]);
        cx.stage.paint_again(&layers.rail[half], cx.canvas, |canvas| {
            canvas.moved(-area.x, -area.y, |canvas| paint(canvas, &view));
        });
    }

    /// Lets the bands go to new places. Without a way there they are at once where they belong.
    pub fn aim(&mut self, goal: Goal, at_once: bool) {
        let usual = self.frame.rail_row(0).center().y;
        let before = (self.rail.shown, self.branch.shown, self.entry.shown);
        self.rail.go(goal.rail.map(|row| (row.y, row.h)), usual);
        let from = if goal.rail.is_some() { self.rail.middle() } else { usual };
        self.branch.go(goal.branch.map(|y| (y + INSET, BRANCH - INSET * 2.0)), from - self.frame.branches.y);
        let from = self.branch.middle();
        self.entry.go(goal.entry.map(|row| (row.y + INSET, row.h - INSET * 2.0)), from);
        self.goal = goal;
        if at_once {
            for band in [&mut self.rail, &mut self.branch, &mut self.entry] {
                band.at = band.to;
            }
        }
        if before != (self.rail.shown, self.branch.shown, self.entry.shown) || at_once {
            self.show_bands(if at_once { Motion::AT_ONCE } else { APPEAR });
        }
        self.show_kind();
        let Some((from, motion)) = self.fresh.take() else { return };
        self.entry.at = self.entry.to;
        if let Some(layers) = self.layers.as_ref().filter(|_| self.entry.shown) {
            let is_row = goal.entry.is_some_and(|entry| entry.key.is_some());
            let band = if is_row { &layers.list } else { &layers.open };
            band.fade_to(from, Motion::AT_ONCE);
            band.fade_to(1.0, motion);
        }
    }

    /// Another list comes in with the next goal. Its band is where it belongs from the beginning and appears
    /// together with the words.
    pub fn come_in(&mut self, from: f32, motion: Motion) {
        self.forget();
        self.fresh = Some((from, motion));
    }

    fn show_bands(&self, motion: Motion) {
        let Some(layers) = &self.layers else { return };
        let on = |shown: bool| if shown { 1.0 } else { 0.0 };
        layers.home.fade_to(on(!self.rail.shown), motion);
        layers.first.fade_to(on(self.rail.shown), motion);
        // At a glance other words stand where the columns were.
        let leaves = if self.rail.shown { motion } else { Motion::AT_ONCE };
        layers.branch.fade_to(on(self.branch.shown), leaves);
        self.show_kind();
    }

    /// The band in the list is dark under a chosen row and light under an open one.
    fn show_kind(&self) {
        let Some(layers) = &self.layers else { return };
        let is_row = self.goal.entry.is_some_and(|entry| entry.key.is_some());
        let on = |shown: bool| if shown { 1.0 } else { 0.0 };
        layers.list.fade_to(on(self.entry.shown && is_row), Motion::AT_ONCE);
        layers.open.fade_to(on(self.entry.shown && !is_row), Motion::AT_ONCE);
    }

    /// Paints the words on the band when it went to another row, or in any case when they are others now. The corner
    /// of the row is that of the layer.
    pub fn write(&mut self, cx: &mut Cx, anew: bool, paint: impl FnOnce(&mut Canvas, &View, u64)) {
        let Some(layers) = &mut self.layers else { return };
        let Some(key) = self.goal.entry.and_then(|entry| entry.key) else { return };
        if layers.words[self.front].key != Some(key) {
            // The other words stay until the band has left them.
            self.front = 1 - self.front;
        } else if !anew {
            return;
        }
        let words = &mut layers.words[self.front];
        words.key = Some(key);
        let view = cx.view;
        let draw = |canvas: &mut Canvas| paint(canvas, &view, key);
        if let Some(layer) = &words.layer {
            cx.stage.paint_again(layer, cx.canvas, draw);
        } else {
            let layer = cx.stage.painted(cx.canvas, self.frame.list.w, 42.0, draw);
            layers.list.add(&layer);
            words.layer = Some(layer);
        }
    }

    /// Forgets the words of rows, because another list is shown.
    pub fn forget(&mut self) {
        if let Some(layers) = &mut self.layers {
            layers.words.iter_mut().for_each(|words| words.key = None);
        }
    }

    pub fn step(&mut self, seconds: f32) -> bool {
        let moving = [&mut self.rail, &mut self.branch, &mut self.entry].map(|band| band.step(seconds));
        moving.contains(&true)
    }

    pub fn is_moving(&self) -> bool {
        self.rail.is_moving() || self.branch.is_moving() || self.entry.is_moving()
    }

    /// Puts everything where it is at this moment. The place of the words before is asked from the list.
    pub fn place(&mut self, cx: &mut Cx, lists: Lists, row_of: impl Fn(u64) -> Option<f32>) {
        let snap = |length: f32| (length * self.scale).round() / self.scale;
        let resting = |band: &Band, y: f32| if band.is_moving() { y } else { snap(y) };
        let strips = self.strips();
        let Some(layers) = &mut self.layers else { return };
        let frame = &self.frame;
        let room = lists.room;
        let side = frame.pane.x + RAIL_SIDE;
        layers.first.move_to(Point { x: side, y: resting(&self.rail, self.rail.at.0) }, Motion::AT_ONCE);
        layers.first.size_to(frame.rail - RAIL_SIDE * 2.0, self.rail.at.1, Motion::AT_ONCE);
        let y = resting(&self.branch, frame.branches.y + self.branch.at.0 - lists.branches) - frame.branches.y;
        layers.branch.move_to(Point { x: 0.0, y }, Motion::AT_ONCE);

        for group in [&layers.list, &layers.below] {
            group.move_to(corner(room), Motion::AT_ONCE);
            group.size_to(room.w, room.h, Motion::AT_ONCE);
        }
        let y = resting(&self.entry, room.y + self.entry.at.0 - lists.list) - room.y;
        let high = self.entry.at.1;
        for band in [&layers.chosen, &layers.open] {
            band.move_to(Point { x: 0.0, y }, Motion::AT_ONCE);
            band.size_to(frame.list.w, high, Motion::AT_ONCE);
        }
        for (index, words) in layers.words.iter().enumerate() {
            let Some(layer) = &words.layer else { continue };
            let row = if index == self.front { self.goal.entry.map(|entry| entry.y) } else { words.key.and_then(&row_of) };
            let Some(row) = row.filter(|_| words.key.is_some()) else {
                layer.fade_to(0.0, Motion::AT_ONCE);
                continue;
            };
            let top = snap(room.y + row - lists.list) - room.y;
            // Only the part on the band. A row that the band has left shows nothing.
            let above = (y - top).max(0.0);
            let below = (top + 42.0 - y - high).max(0.0);
            let seen = above + below < 42.0;
            layer.fade_to(if seen { 1.0 } else { 0.0 }, Motion::AT_ONCE);
            layer.move_to(Point { x: 0.0, y: top }, Motion::AT_ONCE);
            layer.cut_to([0.0, above, 0.0, below], Motion::AT_ONCE);
        }

        let first = self.rail.middle();
        let second = frame.branches.y + self.branch.middle() - lists.branches;
        let third = room.y + self.entry.middle() - lists.list;
        let seen = |area: Rect, y: f32| (area.y..area.bottom()).contains(&y);
        let second_seen = self.branch.shown && seen(frame.branches, second);
        let ends = [
            (self.rail.shown && second_seen).then_some((first, second)),
            (second_seen && self.entry.shown && seen(room, third)).then_some((second, third)),
        ];
        let color = cx.view.desk.theme.open;
        for (index, area) in strips.into_iter().enumerate() {
            let joined = ends[index].is_some();
            if std::mem::replace(&mut self.joined[index], joined) != joined
                && let Some(stem) = &layers.stems[index]
            {
                let motion = if self.rail.shown { APPEAR } else { Motion::AT_ONCE };
                stem.fade_to(if joined { 1.0 } else { 0.0 }, motion);
            }
            let Some((from, to)) = ends[index] else { continue };
            let still = |known: (f32, f32)| (known.0 - from).abs() < 0.05 && (known.1 - to).abs() < 0.05;
            if self.drawn[index].is_some_and(still) {
                continue;
            }
            self.drawn[index] = Some((from, to));
            let draw = |canvas: &mut Canvas| {
                let end = |x: f32, y: f32| Point { x, y: y - area.y };
                canvas.branch(end(0.0, from), end(area.w, to), STEM_WIDTH, color);
            };
            if let Some(stem) = &layers.stems[index] {
                cx.stage.paint_again(stem, cx.canvas, draw);
            } else {
                let stem = cx.stage.painted(cx.canvas, area.w, area.h, draw);
                stem.move_to(corner(area), Motion::AT_ONCE);
                cx.stage.below.add(&stem);
                layers.stems[index] = Some(stem);
            }
        }
    }

    /// The light ground of what is under the pointer. It slides to a neighbour and appears elsewhere.
    pub fn touch(&mut self, area: Option<Rect>, held: bool) {
        let Some(layers) = &self.layers else { return };
        if let Some(area) = area {
            let near = self
                .touched
                .is_some_and(|known| known.w == area.w && known.x == area.x && (known.y - area.y).abs() < known.h + area.h);
            let motion = if near { Motion::new(80, Curve::SETTLE) } else { Motion::AT_ONCE };
            layers.touch.move_to(corner(area), motion);
            layers.touch.size_to(area.w, area.h, motion);
            if !near {
                layers.touch.fade_to(0.0, Motion::AT_ONCE);
            }
            layers.touch.fade_to(if held { 1.0 } else { 0.55 }, Motion::new(70, Curve::EVEN));
        } else if self.touched.is_some() {
            layers.touch.fade_to(0.0, Motion::new(90, Curve::EVEN));
        }
        self.touched = area;
    }

    /// Where the band in the list is, for tests.
    #[cfg(test)]
    pub fn entry_band(&self) -> Option<(f32, f32)> {
        self.entry.shown.then_some(self.entry.at)
    }
}

fn corner(area: Rect) -> Point {
    Point { x: area.x, y: area.y }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_grows_out_of_the_row_before_it_and_arrives() {
        let mut band = Band::default();
        band.go(Some((100.0, 30.0)), 40.0);
        assert_eq!((band.at, band.middle()), ((25.0, 30.0), 40.0));
        (0..6).for_each(|_| {
            band.step(0.016);
        });
        assert!(band.at.0 > 85.0 && band.is_moving());
        // A new goal on the way starts from where the band is.
        let here = band.at;
        band.go(Some((20.0, 38.0)), 0.0);
        assert_eq!(band.at, here);
        (0..40).for_each(|_| {
            band.step(0.016);
        });
        assert_eq!(band.at, (20.0, 38.0));
    }
}
