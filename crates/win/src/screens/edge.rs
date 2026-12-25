use crate::{
    panel::*,
    screens::Screen,
    state::{Command, Part, State},
    words,
};
use tsuta_ui::{canvas::Canvas, geometry::Rect};

pub struct Handle;
impl Panel for Handle {
    fn manners(&self) -> Manners {
        Manners::QUIET
    }
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        Rect::new(free.right() - 9.0, free.center().y - 32.0, 9.0, 64.0)
    }
    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        canvas.round(Rect::new(2.0, 0.0, 12.0, 64.0), 6.0, view.desk.accent);
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(_) => cx.orders.cursor(Cursor::Hand),
            Pointer::Up(_, Button::Left) => cx.send(Command::Toggle(Screen::Drawer, Part::Usual)),
            _ => {}
        }
    }
    fn names(&self, view: &View) -> Vec<Named> {
        vec![Named { area: view.area, name: words::drawer().into(), role: Role::Button }]
    }
}
