//! A short message in the middle of the lower edge. It comes with [crate::state::Command::Say] and goes by itself.

use crate::panel::*;
use crate::parts::{self, strong};
use crate::state::State;
use std::time::{Duration, Instant};
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

const HEIGHT: f32 = 36.0;
/// Between it and the lower edge of the free room.
const ABOVE: f32 = 16.0;
const STAYS: Duration = Duration::from_millis(2_600);

#[derive(Default)]
pub struct Notice {
    until: Option<Instant>,
}

impl Panel for Notice {
    fn place(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        let width = (canvas.width(&state.notice, strong()) + 36.0).min(room.work.w - 40.0);
        let free = room.free();
        let pane = Rect::new(free.center().x - width / 2.0, free.bottom() - ABOVE - HEIGHT, width, HEIGHT);
        parts::around(pane)
    }

    fn manners(&self) -> Manners {
        Manners { through: true, ..Manners::QUIET }
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        cx.stage.all.move_to(Point { x: 0.0, y: 10.0 }, Motion::AT_ONCE);
        cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        cx.stage.all.move_to(Point::default(), Motion::new(220, Curve::SETTLE));
        cx.stage.all.fade_to(1.0, Motion::new(160, Curve::EVEN));
        self.until = Some(cx.now + STAYS);
        cx.wake_in(STAYS);
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        cx.stage.all.fade_to(0.0, Motion::new(200, Curve::EVEN));
        Duration::from_millis(200)
    }

    fn woke(&mut self, cx: &mut Cx) {
        match self.until {
            // Another message came in the meantime.
            Some(until) if until > cx.now => cx.orders.wake_at(until),
            _ => cx.orders.close(),
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let area = parts::inner(view.area).inset(16.0, 0.0);
        canvas.text(&view.state.notice, area, strong().aligned(Align::Center), view.desk.ink);
    }

    fn names(&self, view: &View) -> Vec<Named> {
        vec![Named { area: parts::inner(view.area), name: view.state.notice.clone(), role: Role::Text }]
    }
}
