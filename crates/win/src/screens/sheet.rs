//! 가득 펼침. The sheet that unfolds from the bar with weather, music, clipboard, notes and calendar.
//!
//! The frame is here: ground, wavy edge, movement and handle. What stands on it is still to be drawn.

use crate::panel::*;
use crate::parts;
use crate::state::{Command, State, What};
use std::time::Duration;
use tsuta_ui::canvas::{Canvas, Shade};
use tsuta_ui::desk::BAR_HEIGHT;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::wave::Wave;

/// Lowest place of the edge in the design, and the space below it for the shadow.
const LOWEST: f32 = 566.0;
const BELOW: f32 = 62.0;
const OPENS: u64 = 760;
const CLOSES: u64 = 460;
const HANDLE: (f32, f32) = (64.0, 30.0);
/// Around the handle, for its shadow.
const ROOM: f32 = 26.0;
const LIGHT: f32 = 1.8;

#[derive(Default)]
pub struct Sheet {
    handle: Option<Layer>,
    pressed: bool,
}

impl Sheet {
    fn wave(&self, area: Rect) -> Wave {
        Wave { width: area.w, bar: BAR_HEIGHT, lowest: area.h - BELOW }
    }

    fn handle_area(&self, area: Rect) -> Rect {
        let middle = self.wave(area).handle(1.0, 0.0);
        Rect::new(middle.x - HANDLE.0 / 2.0, middle.y - HANDLE.1 / 2.0, HANDLE.0, HANDLE.1)
    }
}

impl Panel for Sheet {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        let height = (LOWEST + BELOW).min(room.screen.h - 80.0);
        Rect::new(room.bar.x, room.bar.y, room.bar.w, height)
    }

    fn manners(&self) -> Manners {
        Manners::SHEET
    }

    fn backdrop(&self, _: &View) -> Backdrop {
        // The wave cuts the whole body, the blurred desktop with it.
        Backdrop::Whole
    }

    fn layers(&mut self, cx: &mut Cx) {
        let desk = cx.desk;
        let dark = desk.theme.dark;
        let light = if dark { Color::rgb(0xBEF6DA).alpha(0.62) } else { desk.edge };
        let shade = if dark { Color::rgb(0x021012).alpha(0.62) } else { Color::rgb(0x0C3A2A).alpha(0.34) };
        cx.stage.hang(self.wave(cx.area), Some((LIGHT, light)));
        cx.stage.shade_edge(16.0, 22.0, shade);
        let size = (HANDLE.0 + ROOM * 2.0, HANDLE.1 + ROOM * 2.0);
        let handle = cx.stage.painted(cx.canvas, size.0, size.1, |canvas| {
            let area = Rect::new(ROOM, ROOM, HANDLE.0, HANDLE.1);
            let around = area.inset(-LIGHT, -LIGHT);
            let color = Color::rgb(0).alpha(if dark { 0.6 } else { 0.45 });
            canvas.shade(area, 10.0, Shade { down: 8.0, blur: 18.0, grow: -4.0, color });
            canvas.round(area, 10.0, desk.band);
            canvas.outline(around, 10.0 + LIGHT, LIGHT, light);
            parts::sign(canvas, Icon::Up, area.centered(17.0, 17.0), if dark { desk.accent } else { desk.ink });
        });
        cx.stage.above.add(&handle);
        self.handle = Some(handle);
    }

    fn opened(&mut self, cx: &mut Cx) {
        cx.stage.unfold(true, Duration::from_millis(OPENS), self.handle.as_ref());
        cx.stage.content.move_to(Point { x: 0.0, y: -36.0 }, Motion::AT_ONCE);
        cx.stage.content.move_to(Point::default(), Motion::new(OPENS, Curve::SETTLE));
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        cx.stage.unfold(false, Duration::from_millis(CLOSES), self.handle.as_ref());
        cx.stage.content.move_to(Point { x: 0.0, y: -36.0 }, Motion::new(CLOSES, Curve::LEAVE));
        Duration::from_millis(CLOSES)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if what == What::Settings {
            cx.orders.repaint();
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        canvas.pane_ground(view.area, 0.0, view.desk, view.state.ground);
    }

    fn holds(&self, at: Point) -> bool {
        at.y < LOWEST
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Down(at, Button::Left, _) => self.pressed = self.handle_area(cx.area).contains(at),
            Pointer::Up(at, Button::Left) if self.pressed => {
                self.pressed = false;
                if self.handle_area(cx.area).contains(at) {
                    cx.send(Command::Close(crate::screens::Screen::Sheet));
                }
            }
            _ => {}
        }
    }
}
