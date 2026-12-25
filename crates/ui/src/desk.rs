//! The parts that every screen of Tsuta Win is made of: panes of glass, the bar, switches and gauges.

use crate::canvas::Canvas;
use crate::geometry::{Color, Point, Rect};
use crate::icons::Icon;
use crate::theme::Desk;

/// Corners of panes, and of rows and buttons on them.
pub const PANE_RADIUS: f32 = 10.0;
pub const ROW_RADIUS: f32 = 8.0;
pub const BAR_HEIGHT: f32 = 44.0;

/// What lies under the colours of a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// The blurred desktop shines through.
    Glass,
    /// Nothing does, because Windows shows no transparency.
    Solid,
}

impl Canvas {
    /// A pane that floats above the desktop, with its shadows around it.
    pub fn pane(&mut self, area: Rect, desk: &Desk, ground: Ground) {
        for shade in desk.shades {
            self.shade(area, PANE_RADIUS, shade);
        }
        self.outline(area.inset(-1.0, -1.0), PANE_RADIUS + 1.0, 1.0, desk.rim);
        self.pane_ground(area, PANE_RADIUS, desk, ground);
        let pixel = 1.0 / self.scale();
        // The light from above catches the upper edge only.
        let top = Rect::new(area.x, area.y, area.w, PANE_RADIUS);
        self.clipped(top, |canvas| {
            let ends = (Point { x: 0.0, y: area.y }, Point { x: 0.0, y: area.y + PANE_RADIUS });
            canvas.blend_outline(
                area,
                PANE_RADIUS,
                pixel.max(1.0),
                ends.0,
                ends.1,
                &[(0.0, desk.edge), (0.45, desk.edge.fade(0.25)), (1.0, desk.edge.alpha(0.0))],
            );
        });
    }

    /// The colours of a pane without its border, for windows that are one pane as a whole.
    pub fn pane_ground(&self, area: Rect, radius: f32, desk: &Desk, ground: Ground) {
        let base = if ground == Ground::Glass { desk.pane } else { desk.ground };
        self.washed(area, radius, desk, base);
    }

    /// The bar along the upper edge of the screen. The line below it is left out where a sheet hangs from it.
    pub fn bar_ground(&self, area: Rect, desk: &Desk, ground: Ground, line: bool) {
        let base = if ground == Ground::Glass { desk.bar } else { desk.ground };
        self.washed(area, 0.0, desk, base);
        if line {
            let height = (1.0f32).max(1.0 / self.scale());
            self.fill(Rect::new(area.x, area.bottom() - height, area.w, height), desk.line);
        }
    }

    fn washed(&self, area: Rect, radius: f32, desk: &Desk, base: Color) {
        self.round(area, radius, base);
        // The first one lies on top.
        for wash in desk.washes.iter().rev() {
            self.wash(area, radius, wash);
        }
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
