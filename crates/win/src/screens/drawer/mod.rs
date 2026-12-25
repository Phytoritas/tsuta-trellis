//! A simple view of the drawer. The host takes drops and starts outbound drags.
use crate::{
    panel::*,
    parts,
    state::{Command, State, What},
    words,
};
use tsuta_ui::{
    canvas::Canvas,
    geometry::{Point, Rect},
};

#[derive(Default)]
pub struct Drawer {
    drag: Option<(Point, u64)>,
}

impl Panel for Drawer {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        let w = 365.0_f32.min(free.w - 24.0);
        let h = 430.0_f32.min(free.h - 24.0);
        parts::around(Rect::new(free.right() - w - 12.0, free.center().y - h / 2.0, w, h))
    }
    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }
    fn opened(&mut self, cx: &mut Cx) {
        self.drag = None;
        cx.send(Command::RefreshDrawer);
        cx.orders.repaint();
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        if what == What::Drawer {
            cx.orders.repaint();
        }
    }
    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let pane = parts::inner(view.area).inset(14.0, 10.0);
        let line = |y| Rect::new(pane.x, pane.y + y, pane.w, 26.0);
        canvas.text(words::drawer(), line(0.0), parts::bold(16.0), view.desk.ink);
        canvas.text("×", Rect::new(pane.right() - 18.0, pane.y, 18.0, 26.0), parts::bold(18.0), view.desk.ink);
        for (i, item) in view.state.drawer.iter().enumerate() {
            let y = 36.0 + i as f32 * 52.0;
            if y + 52.0 > pane.h - 36.0 {
                break;
            }
            canvas.text(&item.title, line(y), parts::strong(), view.desk.ink);
            canvas.text(
                if item.missing { words::missing_item() } else { &item.source },
                line(y + 22.0),
                parts::fact(view.desk.theme.dark),
                view.desk.ink_soft,
            );
        }
        for (i, name) in [words::collect(), words::pack(), words::empty_drawer()].iter().enumerate() {
            canvas.text(
                name,
                Rect::new(pane.x + i as f32 * pane.w / 3.0, pane.bottom() - 28.0, pane.w / 3.0, 28.0),
                parts::strong(),
                view.desk.accent,
            );
        }
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let pane = parts::inner(cx.area).inset(14.0, 10.0);
        match pointer {
            Pointer::Down(at, Button::Left, _) if at.y >= pane.y + 36.0 && at.y < pane.bottom() - 36.0 => {
                let i = ((at.y - pane.y - 36.0) / 52.0) as usize;
                self.drag = cx.state.drawer.get(i).map(|t| (at, t.id));
            }
            Pointer::Move(at) => {
                if let Some((from, id)) = self.drag
                    && (from.x - at.x).hypot(from.y - at.y) > 6.0
                {
                    self.drag = None;
                    cx.send(Command::DragThings(vec![id]));
                }
            }
            Pointer::Up(at, Button::Left) => {
                self.drag = None;
                if at.y < pane.y + 28.0 && at.x > pane.right() - 28.0 {
                    cx.orders.close()
                } else if pane.contains(at) && at.y >= pane.bottom() - 28.0 {
                    cx.send(match ((at.x - pane.x) * 3.0 / pane.w) as usize {
                        0 => Command::Collect(None),
                        1 => Command::Pack(None),
                        _ => Command::ClearDrawer,
                    });
                }
            }
            _ => {}
        }
    }
}
