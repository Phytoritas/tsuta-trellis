//! Only the explicitly requested selection overlay takes keys, so Escape can cancel it.
use crate::{
    panel::*,
    state::{Command, State},
};
use tsuta_ui::{
    canvas::Canvas,
    geometry::{Point, Rect},
};

#[derive(Default)]
pub struct Select {
    start: Option<Point>,
    area: Option<Rect>,
}

fn between(a: Point, b: Point) -> Rect {
    Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}

impl Panel for Select {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        room.screen
    }
    fn opened(&mut self, cx: &mut Cx) {
        *self = Self::default();
        cx.orders.repaint();
    }
    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        canvas.fill(view.area, view.desk.ink.alpha(0.14));
        if let Some(area) = self.area {
            canvas.fill(area, view.desk.accent.alpha(0.25));
        }
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Down(at, Button::Left, _) => self.start = Some(at),
            Pointer::Move(at) => {
                if let Some(start) = self.start {
                    let area = between(start, at);
                    if let Some(old) = self.area.replace(area) {
                        cx.orders.repaint_area(old)
                    }
                    cx.orders.repaint_area(area)
                }
            }
            Pointer::Up(at, Button::Left) => {
                if let Some(start) = self.start.take() {
                    let area = between(start, at);
                    if area.w >= 2.0 && area.h >= 2.0 {
                        cx.send(Command::ReadArea(area))
                    }
                }
                cx.orders.close();
            }
            Pointer::Down(_, Button::Right, _) => cx.orders.close(),
            _ => {}
        }
    }
}
