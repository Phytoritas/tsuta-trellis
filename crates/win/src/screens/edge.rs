//! The drop target at the edge stays registered while the drawer is folded.
use crate::{
    panel::*,
    parts,
    screens::Screen,
    state::{Command, Part, State, What},
    words,
};
use tsuta_ui::{
    canvas::{Align, Canvas},
    geometry::{Point, Rect},
};

// Screen::panel constructs the handle by value.
pub use INITIAL as Handle;
pub const INITIAL: Edge = Edge { hidden: false, count: 0, pressed: false, reading: false, saved: None };

pub struct Edge {
    hidden: bool,
    count: usize,
    pressed: bool,
    reading: bool,
    saved: Option<usize>,
}

impl Panel for Edge {
    fn manners(&self) -> Manners {
        Manners::QUIET
    }
    fn place(&mut self, room: &Room, state: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        self.hidden = state.is_open(Screen::Drawer);
        self.count = self.saved.unwrap_or(state.drawer.len());
        let w = if self.count == 0 { 10.0 } else { 24.0 };
        Rect::new(free.right() - w, free.center().y - 34.0, w, 68.0)
    }
    fn opened(&mut self, cx: &mut Cx) {
        self.pressed = false;
        if cx.state.drawer.is_empty() && !self.hidden && self.saved.is_none() && !self.reading {
            // The handle only needs a count. Let the open drawer check the
            // originals and ask for pictures, especially on network drives.
            self.reading = true;
            cx.orders.work(|| crate::drawer::saved_count(&crate::settings::home()));
        }
        cx.orders.repaint();
    }
    fn done(&mut self, result: Box<dyn std::any::Any + Send>, cx: &mut Cx) {
        if self.reading
            && let Ok(count) = result.downcast::<usize>()
        {
            self.reading = false;
            self.saved = Some(*count);
            if !self.hidden && *count != self.count {
                cx.orders.place_again();
                cx.orders.repaint();
            }
        }
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        if !matches!(what, What::Drawer | What::Screens) {
            return;
        }
        let hidden = cx.state.is_open(Screen::Drawer);
        if what == What::Drawer {
            self.reading = false;
            self.saved = None;
        }
        let count = self.saved.unwrap_or(cx.state.drawer.len());
        if self.hidden != hidden || (!hidden && self.count != count) {
            self.hidden = hidden;
            self.pressed = false;
            if !hidden && self.count != count {
                cx.orders.place_again();
            }
            cx.orders.repaint();
        }
    }
    fn holds(&self, _: Point) -> bool {
        !self.hidden
    }
    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        if self.hidden {
            return;
        }
        canvas.round(Rect { w: view.area.w + 6.0, ..view.area }, 6.0, view.desk.accent);
        if self.count != 0 {
            canvas.text(&self.count.to_string(), view.area, parts::bold(11.0).aligned(Align::Center), view.desk.chosen_ink);
        }
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        if self.hidden {
            return;
        }
        match pointer {
            Pointer::Move(_) => cx.orders.cursor(Cursor::Hand),
            Pointer::Down(_, Button::Left, _) => self.pressed = true,
            Pointer::Up(at, Button::Left) => {
                if std::mem::take(&mut self.pressed) && cx.area.contains(at) {
                    cx.send(Command::Toggle(Screen::Drawer, Part::Usual));
                }
            }
            Pointer::Leave => self.pressed = false,
            _ => {}
        }
    }
    fn names(&self, view: &View) -> Vec<Named> {
        if self.hidden {
            return vec![];
        }
        vec![Named {
            area: view.area,
            name: format!("{} {}", words::drawer(), super::drawer::count(self.count)),
            role: Role::Button,
        }]
    }
}
