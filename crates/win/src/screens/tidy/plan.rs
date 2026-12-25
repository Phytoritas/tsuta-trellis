//! Where everything on the board lies. The numbers of the drawing count from the left upper corner of the pane, all
//! others from the corner of the window, which has some room around the pane for its shadow.

use super::layout::*;
use crate::panel::Room;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::outline::Corner;

/// How many layouts there are to choose from.
pub const COUNT: usize = 4;

/// Something that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// One of the layouts.
    Layout(usize),
    /// The main window goes to the other side.
    Swap(usize),
    /// The space beside the main window in the wide layout, which can be dragged.
    Share,
    Undo,
    /// Keeps the named window on top.
    Pin,
    /// Every window that can be kept on top.
    Pins,
    Hide,
    Fold,
}

impl Part {
    /// The layout this part belongs to.
    pub fn layout(self) -> Option<usize> {
        match self {
            Part::Layout(index) | Part::Swap(index) => Some(index),
            Part::Share => Some(1),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    area: Rect,
    /// The bar stands at the lower edge, so the board rises from it.
    up: bool,
}

/// The place of the window. It begins half a unit within the bar, whose lower line stays visible above it.
pub fn place(room: &Room) -> Rect {
    let width = WIDTH.min(room.screen.w - SIDE) + SIDE * 2.0;
    let height = HEIGHT + TONGUE + BELOW;
    let y = if room.at_bottom { room.bar.y + 0.5 - height } else { room.bar.bottom() - 0.5 };
    Rect::new(room.bar.center().x - width / 2.0, y, width, height)
}

impl Plan {
    pub fn new(area: Rect, up: bool) -> Plan {
        Plan { area, up }
    }

    fn width(&self) -> f32 {
        self.area.w - SIDE * 2.0
    }

    /// From the numbers of the drawing to the window.
    fn put(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let y = if self.up { self.area.h - (y - 0.5) - h } else { y - 0.5 };
        Rect::new(SIDE + x, y, w, h)
    }

    /// How far the window moves to hide the board behind the bar.
    pub fn folded(&self) -> Point {
        let way = HEIGHT + TONGUE + BELOW;
        Point { x: 0.0, y: if self.up { way } else { -way } }
    }

    pub fn tile(&self) -> (f32, f32) {
        let free = self.width() - LEFT - TOOLS - AROUND.0 - AROUND.1 - FLARE;
        ((free / COUNT as f32).clamp(NARROW, TILE.0), TILE.1)
    }

    pub fn entry(&self, index: usize) -> Rect {
        let (w, h) = self.tile();
        self.put(LEFT + index as f32 * w, (HEIGHT - h) / 2.0, w, h)
    }

    /// The small picture of the screen, within its entry.
    pub fn small(&self) -> Rect {
        Rect::new(SMALL.x, SMALL.y, self.tile().0 - SMALL.w, SMALL.h)
    }

    /// The line with the name, within its entry.
    pub fn name(&self) -> Rect {
        Rect::new(SMALL.x, SMALL.bottom() + NAME_SPACE, self.tile().0 - SMALL.w, NAME_HEIGHT)
    }

    /// The small buttons at both ends of the line with the name, within its entry.
    pub fn chip(&self, right: bool) -> Rect {
        let name = self.name();
        let x = if right { name.right() - CHIP + 3.0 } else { name.x - 3.0 };
        Rect::new(x, name.center().y - CHIP / 2.0, CHIP, CHIP)
    }

    fn tools(&self) -> f32 {
        self.width() - FLARE - AROUND.1 - TOOLS
    }

    /// Both rows together stand in the middle.
    fn first_row() -> f32 {
        (HEIGHT - ROW.0 - ROW.1) / 2.0
    }

    /// The line between the layouts and the switches.
    pub fn rule(&self) -> Rect {
        self.put(self.tools(), Self::first_row(), 1.0, ROW.0 + ROW.1)
    }

    pub fn row(&self, index: usize) -> Rect {
        // The first row stays the first one also when the board rises from below.
        let index = if self.up { 1 - index } else { index };
        let y = Self::first_row() + index as f32 * ROW.1;
        self.put(self.tools() + TOOLS_SPACE, y, TOOLS - TOOLS_SPACE, ROW.0)
    }

    pub fn switch(&self, row: usize) -> Rect {
        let row = self.row(row);
        Rect::new(row.right() - SWITCH.0, row.center().y - SWITCH.1 / 2.0, SWITCH.0, SWITCH.1)
    }

    pub fn tongue(&self) -> Rect {
        self.put(self.width() / 2.0 - TONGUE_HALF.1, HEIGHT - 1.0, TONGUE_HALF.1 * 2.0, TONGUE + 1.0)
    }

    pub fn body(&self) -> Rect {
        self.put(FLARE, 0.5, self.width() - FLARE * 2.0, HEIGHT - 0.5)
    }

    /// The area the colours of the pane spread over.
    pub fn ground(&self) -> Rect {
        self.put(0.0, 0.0, self.width(), HEIGHT + TONGUE + 3.0)
    }

    /// Where the line around the pane is drawn. The bar has one of its own at the other side.
    pub fn lined(&self) -> Rect {
        self.put(-SIDE, 1.0, self.area.w, self.area.h)
    }

    pub fn holds(&self, at: Point) -> bool {
        self.body().contains(at) || self.tongue().inset(12.0, 0.0).contains(at)
    }

    /// The outline of the pane. Its curves are taken apart into short lines. The side towards the bar gets no line, see
    /// [Plan::lined].
    pub fn outline(&self) -> Vec<Corner> {
        let (w, h, c) = (self.width(), HEIGHT, self.width() / 2.0);
        let mut points = vec![(w, 0.5)];
        let bend = |points: &mut Vec<(f32, f32)>, first: (f32, f32), second: (f32, f32), to: (f32, f32)| {
            const STEPS: usize = 14;
            let from = points[points.len() - 1];
            for step in 1..=STEPS {
                let part = step as f32 / STEPS as f32;
                let rest = 1.0 - part;
                let at = |from: f32, first: f32, second: f32, to: f32| {
                    let ends = rest * rest * rest * from + part * part * part * to;
                    ends + 3.0 * rest * part * (rest * first + part * second)
                };
                points.push((at(from.0, first.0, second.0, to.0), at(from.1, first.1, second.1, to.1)));
            }
        };
        // A bend with one pull is the same as one with two, each two thirds of the way there.
        let corner = |points: &mut Vec<(f32, f32)>, pull: (f32, f32), to: (f32, f32)| {
            let from = points[points.len() - 1];
            let near = |end: (f32, f32)| (end.0 + (pull.0 - end.0) * 2.0 / 3.0, end.1 + (pull.1 - end.1) * 2.0 / 3.0);
            bend(points, near(from), near(to), to);
        };
        corner(&mut points, (w - FLARE, 0.5), (w - FLARE, FLARE));
        points.push((w - FLARE, h - CORNER));
        corner(&mut points, (w - FLARE, h), (w - FLARE - CORNER, h));
        let (end, middle, begin) = TONGUE_HALF;
        points.push((c + begin, h));
        bend(&mut points, (c + middle, h), (c + middle, h + TONGUE), (c + end, h + TONGUE));
        points.push((c - end, h + TONGUE));
        bend(&mut points, (c - middle, h + TONGUE), (c - middle, h), (c - begin, h));
        points.push((FLARE + CORNER, h));
        corner(&mut points, (FLARE, h), (FLARE, h - CORNER));
        points.push((FLARE, FLARE));
        corner(&mut points, (FLARE, 0.5), (0.0, 0.5));
        let corner = |(x, y): (f32, f32)| {
            let place = self.put(x, y, 0.0, 0.0);
            Corner { at: Point { x: place.x, y: place.y }, radius: 0.0 }
        };
        points.into_iter().map(corner).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(width: f32) -> Room {
        let screen = Rect::new(0.0, 0.0, width, 900.0);
        Room { screen, work: screen, bar: Rect::new(0.0, 0.0, width, 44.0), ..Room::default() }
    }

    #[test]
    fn everything_has_its_own_place_on_the_board() {
        let place = place(&room(1600.0));
        let plan = Plan::new(Rect::new(0.0, 0.0, place.w, place.h), false);
        assert_eq!(place.center().x, 800.0);
        let body = plan.body();
        for index in 0..COUNT {
            let entry = plan.entry(index);
            assert!(body.y <= entry.y && entry.bottom() <= body.bottom());
            assert!(index == 0 || plan.entry(index - 1).right() <= entry.x);
        }
        assert!(plan.small().bottom() <= plan.name().y && plan.name().bottom() <= plan.tile().1);
        assert!(plan.row(0).bottom() <= plan.row(1).y);
        assert!(body.y <= plan.row(0).y && plan.row(1).bottom() <= body.bottom());
        assert!(plan.row(0).contains(plan.switch(0).center()) && plan.switch(0).h <= plan.row(0).h);
    }

    #[test]
    fn everything_stays_on_the_pane_of_a_narrow_screen() {
        for width in [720.0, 864.0, 1024.0, 1280.0, 2560.0] {
            for up in [false, true] {
                let place = place(&room(width));
                let plan = Plan::new(Rect::new(0.0, 0.0, place.w, place.h), up);
                assert!(place.x >= -SIDE && place.right() <= width + SIDE, "{width}");
                assert!(plan.entry(COUNT - 1).right() <= plan.rule().x, "{width}");
                assert!(plan.holds(plan.row(1).center()) && plan.holds(plan.tongue().center()), "{width} {up}");
                assert!(plan.row(1).y > plan.row(0).y, "{up}");
            }
        }
    }
}
