//! The parts that every screen of Tsuta Win is made of: panes of glass, the bar, switches and gauges.

use crate::canvas::Canvas;
use crate::geometry::{Color, Point, Rect};
use crate::icons::Icon;
use crate::theme::Desk;

/// Corners of panes, of rows and of buttons on them.
pub const PANE_RADIUS: f32 = 8.0;
pub const ROW_RADIUS: f32 = 8.0;
pub const BUTTON_RADIUS: f32 = 8.0;
/// The strip at the edge of the screen that belongs to the bar. The bar itself floats in it.
pub const BAR_HEIGHT: f32 = 38.0;
pub const BAR_RADIUS: f32 = 9.0;
/// Between this strip and what opens from it.
pub const BELOW_BAR: f32 = 4.0;
/// Rows with one line, and those with two.
pub const ROW_HEIGHT: f32 = 31.0;
pub const TALL_ROW_HEIGHT: f32 = 40.0;
pub const BUTTON_HEIGHT: f32 = 31.0;
/// The band between two open rows.
pub const STEM_WIDTH: f32 = 5.5;

/// What lies under the colours of a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// The blurred desktop shines through.
    Glass,
    /// Nothing does, because Windows shows no transparency.
    Solid,
}

/// The bar within its strip.
pub fn bar_in(strip: Rect) -> Rect {
    strip.inset(5.0, 2.0)
}

impl Canvas {
    /// A pane that floats above the desktop, with its shadows around it.
    pub fn pane(&mut self, area: Rect, desk: &Desk, ground: Ground) {
        self.pane_with_rail(area, None, desk, ground);
    }

    /// The same with a rail of this width at the left, where the glass is clearer. One colour goes over into the
    /// other without a line.
    pub fn pane_with_rail(&mut self, area: Rect, rail: Option<f32>, desk: &Desk, ground: Ground) {
        for shade in desk.shades {
            self.shade(area, PANE_RADIUS, shade);
        }
        self.tinted(area, PANE_RADIUS, rail, desk.glass_list, desk, ground);
        self.bevel_rim(area, PANE_RADIUS, desk);
    }

    /// The colours of a pane without its border, for windows that are one pane as a whole.
    pub fn pane_ground(&self, area: Rect, radius: f32, desk: &Desk, ground: Ground) {
        self.tinted(area, radius, None, desk.glass_list, desk, ground);
    }

    /// The edge of a pane of glass, as Trellis has it. The light comes from the upper left.
    pub fn bevel_rim(&self, area: Rect, radius: f32, desk: &Desk) {
        let rim = desk.theme.rim;
        let (from, to) = (Point { x: area.x, y: area.y }, Point { x: area.right(), y: area.bottom() });
        let (middle, far) = if desk.theme.dark { (0.55, 0.35) } else { (0.85, 0.7) };
        for (inset, width, strength) in [(0.0, 3.5, 0.3), (0.0, 1.0, 1.0), (3.0, 0.5, 0.6)] {
            let stops = [(0.0, rim.fade(strength)), (0.45, rim.fade(strength * middle)), (1.0, rim.fade(strength * far))];
            self.blend_outline(area.inset(inset, inset), radius - inset, width, from, to, &stops);
        }
    }

    /// The bar in the strip along an edge of the screen.
    pub fn bar_ground(&self, strip: Rect, desk: &Desk, ground: Ground) {
        let bar = bar_in(strip);
        self.tinted(bar, BAR_RADIUS, None, desk.glass_bar, desk, ground);
        self.outline(bar, BAR_RADIUS, 1.0, desk.theme.rim.fade(if desk.theme.dark { 0.34 } else { 0.7 }));
    }

    /// The tint of the glass with the light of sky and sun in it.
    fn tinted(&self, area: Rect, radius: f32, rail: Option<f32>, tint: Color, desk: &Desk, ground: Ground) {
        if ground == Ground::Solid {
            self.round(area, radius, desk.ground);
        }
        match rail {
            Some(rail) => {
                let from = Point { x: area.x + rail - 70.0, y: area.y };
                let to = Point { x: area.x + rail + 90.0, y: area.y + 40.0 };
                self.blend(area, radius, from, to, &[(0.0, desk.glass_side), (1.0, tint)]);
            }
            None => self.round(area, radius, tint),
        }
        let at = |x: f32, y: f32| Point { x: area.x + area.w * x, y: area.y + area.h * y };
        let reach = |x: f32, y: f32| Point { x: area.w * x, y: area.h * y };
        self.glow_in(area, radius, at(0.55, -0.08), reach(0.55, 0.5), desk.theme.sky.alpha(desk.sky_alpha));
        self.glow_in(area, radius, at(0.9, 1.06), reach(0.5, 0.55), desk.theme.sun.alpha(desk.sun_alpha));
        self.grain_in(area, radius, desk.grain);
    }

    /// The part is 0 when off and 1 when on, and lies between them on the way.
    pub fn switch(&self, area: Rect, part: f32, desk: &Desk) {
        let radius = area.h / 2.0;
        self.round(area, radius, desk.fill_strong.mix(desk.chosen, part));
        self.outline(area, radius, 1.0, desk.line.fade(1.0 - part));
        let knob = radius - 3.0;
        let x = area.x + 3.0 + knob + (area.w - 6.0 - knob * 2.0) * part;
        let ink = desk.ink_soft.mix(Color::rgb(0xFFFFFF), part);
        self.circle(Point { x, y: area.center().y }, knob, ink);
    }

    /// A slider with its value from 0 to 1.
    pub fn slider(&self, area: Rect, value: f32, desk: &Desk) {
        const HALF: f32 = 2.0;
        const KNOB: f32 = 7.0;
        let middle = area.center().y;
        let end = area.x + area.w * value.clamp(0.0, 1.0);
        self.round(Rect::new(area.x, middle - HALF, area.w, HALF * 2.0), HALF, desk.fill_strong);
        self.round(Rect::new(area.x, middle - HALF, end - area.x, HALF * 2.0), HALF, desk.accent);
        let knob = Rect::new(end - KNOB, middle - KNOB, KNOB * 2.0, KNOB * 2.0);
        self.shadow(knob, KNOB, 3.0, Color::rgb(0).alpha(0.34));
        self.outline(knob.inset(-1.0, -1.0), KNOB + 1.0, 1.0, Color::rgb(0x0A3222).alpha(0.22));
        self.circle(knob.center(), KNOB, Color::rgb(0xFFFFFF));
    }

    /// A small ring that fills up from the top.
    pub fn gauge(&self, center: Point, part: f32, desk: &Desk) {
        self.ring(center, 8.0, 3.0, part, desk.fill_strong, desk.accent);
    }

    /// A box that can be ticked.
    pub fn tick(&mut self, area: Rect, on: bool, desk: &Desk) {
        let radius = area.w * 0.3;
        if on {
            self.round(area, radius, desk.mark);
            self.icon(Icon::Check, area.inset(area.w * 0.18, area.h * 0.18), 1.9, desk.on_mark);
        } else {
            self.outline(area, radius, 1.7, desk.ink_soft);
        }
    }
}
