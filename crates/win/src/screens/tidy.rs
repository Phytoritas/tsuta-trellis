//! 창 정리. Layouts for the windows on the screen, and the frames in which they would land.
//!
//! Still to be drawn, this is a pane with its name.

use crate::panel::*;
use crate::parts::{self, SHADOW, bold};
use crate::state::State;
use crate::words;
use std::time::Duration;
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::geometry::Rect;
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

#[derive(Default)]
pub struct Tidy {}

/// The frames in which windows would land, over the whole screen. The pointer goes through it.
#[derive(Default)]
pub struct Landing {}

impl Panel for Landing {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        room.work
    }

    fn manners(&self) -> Manners {
        Manners { through: true, ..Manners::QUIET }
    }

    fn paint(&mut self, _: &mut Canvas, _: Rect, _: &View) {}
}

impl Panel for Tidy {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        room.free().centered(480.0, 200.0).inset(-SHADOW, -SHADOW)
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        cx.stage.all.fade_to(1.0, Motion::new(140, Curve::EVEN));
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        cx.stage.all.fade_to(0.0, Motion::new(100, Curve::EVEN));
        Duration::from_millis(100)
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        canvas.text(words::tidy(), parts::inner(view.area), bold(18.0).aligned(Align::Center), view.desk.ink);
    }
}
