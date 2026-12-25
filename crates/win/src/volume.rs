//! The small display that appears while the wheel changes the volume.

use crate::panel::*;
use crate::parts;
use crate::state::{State, What};
use crate::words;
use std::time::{Duration, Instant};
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::desk::BELOW_BAR;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

const STAYS: Duration = Duration::from_millis(1_300);

#[derive(Default)]
pub struct Display {
    until: Option<Instant>,
}

impl Display {
    fn stay(&mut self, cx: &mut Cx) {
        self.until = Some(cx.now + STAYS);
        cx.wake_in(STAYS);
        cx.orders.repaint();
    }
}

impl Panel for Display {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        parts::around(room.beside_bar(220.0, 44.0, BELOW_BAR))
    }

    fn manners(&self) -> Manners {
        Manners { through: true, ..Manners::QUIET }
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        if self.until.is_none() {
            cx.stage.all.move_to(Point::default(), Motion::AT_ONCE);
            cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        }
        cx.stage.all.fade_to(1.0, Motion::new(100, Curve::EVEN));
        self.stay(cx);
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.until = None;
        cx.stage.all.fade_to(0.0, Motion::new(180, Curve::EVEN));
        Duration::from_millis(180)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if what == What::Sounds {
            cx.orders.repaint();
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        match self.until {
            Some(until) if until > cx.now => cx.orders.wake_at(until),
            _ => cx.orders.close(),
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let (sounds, desk) = (&view.state.sounds, view.desk);
        let pane = parts::inner(view.area);
        let icon = if sounds.muted { Icon::SpeakerOff } else { Icon::Speaker };
        parts::sign(canvas, icon, Rect::new(pane.x + 14.0, pane.y + 13.0, 18.0, 18.0), desk.ink);
        let track = Rect::new(pane.x + 42.0, pane.center().y - 2.0, 128.0, 4.0);
        canvas.round(track, 2.0, desk.fill_strong);
        let color = if sounds.muted { desk.ink_faint } else { desk.accent };
        canvas.round(Rect { w: track.w * sounds.volume.clamp(0.0, 1.0), ..track }, 2.0, color);
        let number = Rect::new(pane.right() - 48.0, pane.y, 34.0, pane.h);
        let style = Style::new(12.5, Weight::Bold).tabular().aligned(Align::Right);
        canvas.text(&words::percent(sounds.volume).to_string(), number, style, desk.ink);
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let sounds = &view.state.sounds;
        let name = words::volume(sounds.volume, sounds.muted);
        vec![Named { area: parts::inner(view.area), name, role: Role::Slider(sounds.volume) }]
    }
}
