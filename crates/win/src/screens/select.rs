//! A single frame over the virtual desktop. The window has one scale even across monitor boundaries.
use crate::{
    panel::*,
    parts,
    screens::Screen,
    state::{Command, Part, State, What},
    words::either,
};
use tsuta_shell::Rect as Pixels;
use tsuta_ui::{
    canvas::{Align, Canvas},
    geometry::{Color, Point, Rect},
};

#[derive(Default)]
pub struct Select {
    /// Origin of this window relative to the monitor used by Command::ReadArea.
    desktop: Rect,
    start: Option<Point>,
    area: Option<Rect>,
}

fn span(origin: Pixels, screens: impl Iterator<Item = Pixels>, scale: f32) -> Rect {
    let all = screens.fold(origin, |a, b| Pixels {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    });
    Rect::new(
        (all.left - origin.left) as f32 / scale,
        (all.top - origin.top) as f32 / scale,
        all.width() as f32 / scale,
        all.height() as f32 / scale,
    )
}

fn between(a: Point, b: Point) -> Rect {
    Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}

fn snapped(at: Point, view: &View) -> Point {
    let snap = |n: f32, limit: f32| (n.clamp(0., limit) * view.scale).round() / view.scale;
    Point { x: snap(at.x, view.area.w), y: snap(at.y, view.area.h) }
}

fn size(area: Rect, scale: f32) -> String {
    format!("{} × {}", (area.w * scale).round() as u32, (area.h * scale).round() as u32)
}

fn pill(area: Rect, bounds: Rect) -> Rect {
    let y = if area.y >= 38. {
        area.y - 34.
    } else if area.bottom() + 38. <= bounds.h {
        area.bottom() + 10.
    } else {
        area.y + 10.
    };
    Rect::new((area.right() - 112.).clamp(4., (bounds.w - 116.).max(4.)), y, 112., 24.)
}

fn adjust(mut area: Rect, bounds: Rect, dx: f32, dy: f32, resize: bool) -> Rect {
    if resize {
        area.w = (area.w + dx).min(bounds.w - area.x).max(2.);
        area.h = (area.h + dy).min(bounds.h - area.y).max(2.);
    } else {
        area.x = (area.x + dx).clamp(0., (bounds.w - area.w).max(0.));
        area.y = (area.y + dy).clamp(0., (bounds.h - area.h).max(0.));
    }
    area
}

impl Select {
    fn change(&mut self, area: Rect, cx: &mut Cx) {
        if self.area == Some(area) {
            return;
        }
        for r in self.area.replace(area).into_iter().chain([area]) {
            cx.orders.repaint_area(r.inset(-6., -6.));
            cx.orders.repaint_area(pill(r, cx.view.area).inset(-1., -1.));
        }
    }

    fn cancel(&self, cx: &mut Cx) {
        cx.orders.close();
        // ReadScreen hid the previous prompt. On cancellation there will be no OCR reply to reopen it.
        if cx.state.moments.front().is_some() && !cx.state.tidying.sharing {
            cx.send(Command::Open(Screen::Moments, Part::Usual));
        }
    }

    fn take(&self, cx: &mut Cx) {
        if let Some(area) = self.area
            && area.w >= 2.
            && area.h >= 2.
            && !cx.state.tidying.sharing
        {
            cx.send(Command::ReadArea(area.moved(self.desktop.x, self.desktop.y)));
            cx.orders.close();
        } else {
            self.cancel(cx);
        }
    }
}

impl Panel for Select {
    fn place(&mut self, room: &Room, _: &State, canvas: &mut Canvas) -> Rect {
        let monitors = tsuta_shell::monitors();
        let desktop = monitors
            .iter()
            .find(|m| m.handle == room.monitor)
            .map_or(room.screen, |home| span(home.area, monitors.iter().map(|m| m.area), canvas.scale()));
        if desktop != self.desktop {
            *self = Self { desktop, ..Self::default() };
        }
        desktop
    }
    fn opened(&mut self, cx: &mut Cx) {
        self.start = None;
        self.area = None;
        if cx.state.tidying.sharing {
            cx.orders.close();
            return;
        }
        cx.orders.cursor(Cursor::Cross);
        cx.orders.repaint();
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        if what == What::Tidying && cx.state.tidying.sharing {
            cx.orders.close()
        }
    }
    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        let veil = Color::rgb(0).alpha(0.28);
        let b = view.area;
        let Some(r) = self.area else {
            canvas.fill(b, veil);
            return;
        };
        for strip in [
            Rect::new(0., 0., b.w, r.y),
            Rect::new(0., r.bottom(), b.w, b.h - r.bottom()),
            Rect::new(0., r.y, r.x, r.h),
            Rect::new(r.right(), r.y, b.w - r.right(), r.h),
        ] {
            canvas.fill(strip, veil);
        }
        let accent = view.desk.accent;
        canvas.outline(r, 0., 2., accent);
        for x in [r.x, r.right()] {
            for y in [r.y, r.bottom()] {
                let handle = Rect::new(x - 4., y - 4., 8., 8.);
                canvas.round(handle, 1.5, Color::rgb(0xffffff));
                canvas.outline(handle, 1.5, 1., accent);
            }
        }
        let label = pill(r, b);
        canvas.round(label, 12., view.desk.ground);
        canvas.outline(label, 12., 1., view.desk.line);
        canvas.text(&size(r, view.scale), label, parts::bold(12.5).aligned(Align::Center), view.desk.ink);
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        cx.orders.cursor(Cursor::Cross);
        match pointer {
            Pointer::Down(at, Button::Left, _) => self.start = Some(snapped(at, cx)),
            Pointer::Move(at) => {
                if let Some(start) = self.start {
                    self.change(between(start, snapped(at, cx)), cx)
                }
            }
            Pointer::Up(at, Button::Left) => {
                if let Some(start) = self.start.take() {
                    self.area = Some(between(start, snapped(at, cx)));
                    self.take(cx)
                }
            }
            Pointer::Down(_, Button::Right, _) => self.cancel(cx),
            _ => {}
        }
    }
    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let step = if mods.ctrl { 10. } else { 1. } / cx.scale;
        let (dx, dy) = match key {
            Key::Escape => {
                self.cancel(cx);
                return true;
            }
            Key::Enter => {
                self.take(cx);
                return true;
            }
            Key::Left => (-step, 0.),
            Key::Right => (step, 0.),
            Key::Up => (0., -step),
            Key::Down => (0., step),
            _ => return false,
        };
        self.start = None;
        let home = cx.room.screen.moved(-self.desktop.x, -self.desktop.y);
        let current = self.area.unwrap_or_else(|| {
            let r = home.fitted(240., 128.);
            between(snapped(Point { x: r.x, y: r.y }, cx), snapped(Point { x: r.right(), y: r.bottom() }, cx))
        });
        self.change(adjust(current, cx.area, dx, dy, mods.shift), cx);
        true
    }
    fn names(&self, view: &View) -> Vec<Named> {
        let help = either(
            "화살표로 이동, Shift와 화살표로 크기 조절, Enter로 선택, Esc로 취소",
            "Arrows move, Shift and arrows resize, Enter selects, Esc cancels",
        );
        let name = self.area.map_or_else(|| help.into(), |r| format!("{}   {help}", size(r, view.scale)));
        vec![Named { area: self.area.unwrap_or(view.area), name, role: Role::Text }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, shown::Shown};
    use tsuta_ui::{graphics::Device, layers::Stage};

    #[test]
    fn keyboard_moves_and_resizes_single_pixels_and_escape_sends_nothing() {
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let stage = Stage::without_window(&canvas.device, 1.5);
        let screen = Rect::new(0., 0., 1600., 900.);
        let room = Room { screen, work: screen, ..Room::default() };
        let desktop = Rect::new(-1280., -200., 2880., 1100.);
        let mut panel = Shown::new(None, Box::new(Select { desktop, ..Select::default() }), stage, room, 1.5, Part::Usual);
        panel.area = desktop;
        let state = demo::state(false);
        let shift = Mods { shift: true, ..Mods::default() };
        for key in [Key::Escape, Key::Enter] {
            panel.orders = Orders::default();
            panel.ask(&state, &mut canvas, |p, cx| p.opened(cx));
            panel.key(&state, &mut canvas, Key::Left, Mods::default());
            panel.key(&state, &mut canvas, Key::Down, shift);
            panel.key(&state, &mut canvas, key, Mods::default());
            assert!(panel.orders.close);
            if key == Key::Escape {
                assert!(panel.orders.commands.is_empty());
            } else {
                let [Command::ReadArea(area)] = &panel.orders.commands[..] else { panic!("one capture") };
                assert_eq!((area.x * 1.5).round(), 1019.);
                assert_eq!(size(*area, 1.5), "360 × 193");
            }
        }
    }

    #[test]
    fn pixel_edges_cross_above_and_left_of_the_launch_monitor() {
        let home = Pixels::new(1920, 0, 2560, 1440);
        let left = Pixels::new(0, -300, 1920, 1080);
        let all = span(home, [home, left].into_iter(), 1.5);
        let r = between(Point { x: 1400., y: 480. }, Point { x: 1200., y: 100. });
        let selection = r.moved(all.x, all.y);
        assert_eq!(size(r, 1.5), "300 × 570");
        assert_eq!((home.left + (selection.x * 1.5).round() as i32, home.top + (selection.y * 1.5).round() as i32), (1800, -150));
    }

    #[test]
    fn keyboard_keeps_both_edges_inside() {
        let bounds = Rect::new(0., 0., 240., 90.);
        let r = adjust(Rect::new(10., 10., 80., 40.), bounds, 300., -50., false);
        assert_eq!(r, Rect::new(160., 0., 80., 40.));
        assert_eq!(adjust(r, bounds, 1., -39., true), Rect::new(160., 0., 80., 2.));
    }
}
