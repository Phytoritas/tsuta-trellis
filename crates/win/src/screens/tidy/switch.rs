//! A switch whose knob is moved by Windows.

use super::layout::KNOB_SPACE;
use crate::panel::Cx;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion};

pub struct Switch {
    on: Layer,
    knobs: [Layer; 2],
    area: Rect,
}

impl Switch {
    pub fn new(area: Rect, cx: &mut Cx) -> Switch {
        let side = area.h - KNOB_SPACE * 2.0;
        let on = cx.stage.plate(area.w, area.h, area.h / 2.0, cx.desk.chosen);
        on.move_to(Point { x: area.x, y: area.y }, Motion::AT_ONCE);
        let knobs = [cx.desk.ink_soft, Color::rgb(0xFFFFFF)].map(|color| cx.stage.plate(side, side, side / 2.0, color));
        cx.stage.above.add(&on);
        knobs.iter().for_each(|knob| cx.stage.above.add(knob));
        Switch { on, knobs, area }
    }

    /// None when there is nothing to switch.
    pub fn turn(&self, on: Option<bool>, motion: Motion) {
        let area = self.area;
        let space = KNOB_SPACE;
        let x = if on == Some(true) { area.right() - area.h + space } else { area.x + space };
        self.on.fade_to(if on == Some(true) { 1.0 } else { 0.0 }, motion);
        self.knobs.iter().for_each(|knob| knob.move_to(Point { x, y: area.y + space }, motion));
        self.knobs[0].fade_to(
            if on == Some(false) {
                1.0
            } else if on.is_none() {
                0.35
            } else {
                0.0
            },
            motion,
        );
        self.knobs[1].fade_to(if on == Some(true) { 1.0 } else { 0.0 }, motion);
    }
}
