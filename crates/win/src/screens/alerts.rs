//! A visit to Windows notifications. Geometry is shared by drawing, keyboard navigation and accessibility.
mod paint;
#[cfg(test)]
mod tests;

use super::moments::ago;
use crate::{
    panel::*,
    parts,
    state::{Command, State, What},
    words::{self, either},
};
use std::time::Duration;
use tsuta_shell::system::{
    alerts::{Alert, Key as Id, Problem, Wish},
    quiet::Quiet,
};
use tsuta_ui::{
    canvas::{Align, Canvas},
    desk::{BELOW_BAR, BUTTON_RADIUS},
    geometry::{Point, Rect},
    icons::Icon,
    layers::Motion,
    motion::Curve,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Quiet,
    Clear,
    Access,
    Retry,
    Open(Id),
    Remove(Id),
}

impl Act {
    fn row(self) -> Option<Id> {
        match self {
            Self::Open(id) | Self::Remove(id) => Some(id),
            _ => None,
        }
    }
    fn label(self, s: &State) -> &'static str {
        match self {
            Self::Quiet if s.quiet == Quiet::Off => either("방해 금지 꺼짐", "Do not disturb off"),
            Self::Quiet => either("방해 금지 켜짐", "Do not disturb on"),
            Self::Clear => either("모두 지우기", "Clear all"),
            Self::Access if s.alerts.problem == Some(Problem::Unspecified) => either("권한 요청", "Allow"),
            Self::Access => either("권한 설정", "Settings"),
            Self::Retry => either("다시 시도", "Try again"),
            Self::Remove(_) => either("알림 지우기", "Dismiss notification"),
            Self::Open(_) => either("앱 열기", "Open app"),
        }
    }
}

struct Row {
    key: Id,
    group: bool,
    y: f32,
    h: f32,
}

#[derive(Default)]
pub struct Alerts {
    pane: Rect,
    rows: Vec<Row>,
    dy: f32,
    scroll: f32,
    limit: f32,
    hover: Option<Act>,
    pressed: Option<Act>,
    focus: Option<Act>,
    begun: bool,
    sharing: bool,
}

fn app(a: &Alert) -> &str {
    if a.name.is_empty() { either("알림을 보낸 앱", "Sending app") } else { &a.name }
}

fn title(a: &Alert) -> &str {
    if a.title.is_empty() { either("새 알림", "New notification") } else { &a.title }
}

fn message(s: &State) -> Option<(&'static str, Option<Act>)> {
    let inbox = &s.alerts;
    if s.tidying.sharing {
        return Some((
            either("화면을 공유하는 동안 알림을 숨겨요.", "Notifications stay hidden while you share your screen."),
            None,
        ));
    }
    if !inbox.rows.is_empty() {
        return None;
    }
    Some(match inbox.problem {
        Some(Problem::Unspecified | Problem::Access) => {
            (either("Windows에서 알림을 읽을 권한이 필요해요.", "Allow notification access in Windows."), Some(Act::Access))
        }
        Some(Problem::Read) => (either("알림을 불러오지 못했어요.", "Couldn’t load notifications."), Some(Act::Retry)),
        _ if inbox.pending.is_some() => (either("알림을 불러오고 있어요.", "Loading notifications…"), None),
        _ if inbox.cleared => (either("알림을 모두 지웠어요.", "All notifications cleared."), None),
        _ => (either("지금은 알림이 없어요.", "You’re all caught up."), None),
    })
}

impl Alerts {
    fn list(&self) -> Rect {
        let p = self.pane;
        Rect::new(p.x + 8., p.y + 53., p.w - 16., p.h - 64.)
    }

    fn area(&self, row: &Row) -> Rect {
        let list = self.list();
        Rect::new(list.x, list.y + row.y - self.scroll, list.w, row.h)
    }

    fn dismiss(r: Rect) -> Rect {
        Rect::new(r.right() - 34., r.y + 1., 26., 26.)
    }

    fn header(&self, s: &State) -> Vec<(Act, Rect)> {
        let p = self.pane;
        let mut right = p.right() - 14.;
        let mut head = vec![];
        if let Some((_, action)) = message(s) {
            if let Some(a) = action {
                head.push((a, Rect::new(right - 80., p.y + 62., 80., 28.)))
            }
        } else {
            head.push((Act::Clear, Rect::new(right - 80., p.y + 10., 80., 28.)));
            right -= 88.;
        }
        let width = if words::is_korean() { 108. } else { 142. };
        head.insert(0, (Act::Quiet, Rect::new(right - width, p.y + 10., width, 28.)));
        head
    }

    fn hit(&self, s: &State, at: Point) -> Option<Act> {
        if let Some((a, _)) = self.header(s).into_iter().find(|(_, r)| r.contains(at)) {
            return Some(a);
        }
        if message(s).is_some() || !self.list().contains(at) {
            return None;
        }
        let row = self.rows.iter().find(|row| self.area(row).contains(at))?;
        if Self::dismiss(self.area(row)).contains(at) { Some(Act::Remove(row.key)) } else { Some(Act::Open(row.key)) }
    }

    fn invoke(&mut self, a: Act, cx: &mut Cx) {
        if a != Act::Quiet && (cx.state.tidying.sharing || cx.state.alerts.pending.is_some()) {
            return;
        }
        if let Some(key) = a.row()
            && !cx.state.alerts.rows.iter().any(|row| row.key == key)
        {
            return;
        }
        let command = match a {
            Act::Quiet => Command::AlertSettings,
            Act::Clear => Command::Alert(Wish::Clear),
            Act::Open(id) => Command::Alert(Wish::Open(id, None)),
            Act::Remove(id) => Command::Alert(Wish::Remove(id)),
            Act::Access => Command::AlertAccess,
            Act::Retry => Command::Alert(Wish::Read),
        };
        cx.send(command);
    }

    fn reveal(&mut self) {
        if let Some(key) = self.focus.and_then(Act::row)
            && let Some(row) = self.rows.iter().find(|r| r.key == key)
        {
            let top = row.y - if row.group { 37. } else { 0. };
            self.scroll = self.scroll.max(row.y + row.h - self.list().h).min(top).clamp(0., self.limit);
        }
    }
}

impl Panel for Alerts {
    fn place(&mut self, room: &Room, s: &State, c: &mut Canvas) -> Rect {
        let free = room.free();
        let w = 376f32.min(free.w - 16.);
        let mut y = 0.;
        self.rows.clear();
        if message(s).is_none() {
            let style = parts::fact(s.dark);
            for (i, a) in s.alerts.rows.iter().enumerate() {
                let group = i == 0 || {
                    let before = &s.alerts.rows[i - 1];
                    before.app != a.app || a.app.is_empty() && before.name != a.name
                };
                if group {
                    y += 37.;
                }
                let body = if a.body.is_empty() {
                    0.
                } else {
                    c.paragraph_height(&a.body, w - 68., style).min(2. * style.line_height()).ceil()
                };
                let h = 32. + body;
                self.rows.push(Row { key: a.key, group, y, h });
                y += h;
            }
        }
        let h = (y + 64.).clamp(106., 504.).min(free.h - 16.);
        let mut frame = room.beside_bar(w, h, BELOW_BAR);
        frame.x = (room.anchor.map_or(free.right(), |r| r.right()).min(free.right() - 8.) - w).max(free.x + 8.);
        self.dy = if room.at_bottom { 8. } else { -8. };
        let window = parts::around(frame);
        self.pane = parts::inner(Rect { x: 0., y: 0., ..window });
        self.limit = (y - self.list().h).max(0.);
        self.scroll = self.scroll.min(self.limit);
        self.reveal();
        window
    }
    fn holds(&self, at: Point) -> bool {
        self.pane.contains(at)
    }
    fn backdrop(&self, v: &View) -> Backdrop {
        parts::pane_backdrop(v)
    }
    fn opened(&mut self, cx: &mut Cx) {
        self.hover = None;
        self.pressed = None;
        self.focus = None;
        self.scroll = 0.;
        if !self.begun || cx.stage.all.opacity(cx.now) < 0.001 {
            cx.stage.all.move_to(Point { x: 0., y: self.dy }, Motion::AT_ONCE);
            cx.stage.all.fade_to(0., Motion::AT_ONCE);
        }
        self.begun = true;
        self.sharing = cx.state.tidying.sharing;
        let arrive = Motion::new(180, Curve::SETTLE);
        cx.stage.all.move_to(Point::default(), arrive);
        cx.stage.all.fade_to(1., arrive);
        cx.send(Command::VisitAlerts(true));
        cx.orders.repaint();
    }
    fn closing(&mut self, cx: &mut Cx) -> Duration {
        cx.send(Command::VisitAlerts(false));
        let leave = Motion::new(130, Curve::LEAVE);
        cx.stage.all.move_to(Point { x: 0., y: self.dy }, leave);
        cx.stage.all.fade_to(0., leave);
        Duration::from_millis(130)
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Tidying if self.sharing != cx.state.tidying.sharing => {
                self.sharing = cx.state.tidying.sharing;
                self.focus = None;
                self.hover = None;
                self.pressed = None;
                cx.send(Command::VisitAlerts(!self.sharing));
                cx.orders.place_again();
                cx.orders.repaint();
            }
            What::Alerts | What::Language => {
                self.hover = None;
                self.pressed = None;
                if let Some(id) = self.focus.and_then(Act::row)
                    && !cx.state.alerts.rows.iter().any(|a| a.key == id)
                {
                    let index = self.rows.iter().position(|r| r.key == id).unwrap_or_default();
                    self.focus =
                        cx.state.alerts.rows.get(index).or_else(|| cx.state.alerts.rows.last()).map(|a| Act::Open(a.key));
                }
                cx.orders.place_again();
                cx.orders.repaint();
            }
            What::Quiet | What::Icons | What::Clock => cx.orders.repaint(),
            _ => {}
        }
    }
    fn paint(&mut self, c: &mut Canvas, _: Rect, v: &View) {
        self.draw(c, v)
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let old = (self.hover, self.pressed, self.focus, self.scroll);
        self.hover = match pointer {
            Pointer::Leave => None,
            Pointer::Move(at) | Pointer::Down(at, ..) | Pointer::Up(at, _) | Pointer::Wheel(at, _) => self.hit(cx.state, at),
        };
        match pointer {
            Pointer::Down(_, Button::Left, _) => {
                self.pressed = self.hover;
                self.focus = None;
            }
            Pointer::Up(_, Button::Left) => {
                if let Some(a) = self.pressed.take()
                    && self.hover == Some(a)
                {
                    self.invoke(a, cx)
                }
            }
            Pointer::Leave => self.pressed = None,
            Pointer::Wheel(at, amount) => {
                self.focus = None;
                self.scroll = (self.scroll - amount * 50.).clamp(0., self.limit);
                self.hover = self.hit(cx.state, at);
            }
            _ => {}
        }
        if self.hover.is_some() {
            cx.orders.cursor(Cursor::Hand)
        }
        if old != (self.hover, self.pressed, self.focus, self.scroll) {
            cx.orders.repaint()
        }
    }
    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let mut controls: Vec<_> = self.header(cx.state).into_iter().map(|(a, _)| a).collect();
        let rows = message(cx.state).is_none() && !self.rows.is_empty();
        if rows {
            for row in &self.rows {
                controls.extend([Act::Open(row.key), Act::Remove(row.key)])
            }
        }
        let at = controls.iter().position(|a| Some(*a) == self.focus);
        let n = controls.len();
        let first = controls.iter().position(|a| a.row().is_some()).unwrap_or(0);
        match key {
            Key::Escape => cx.orders.close(),
            Key::Enter | Key::Space => {
                if let Some(i) = at {
                    self.invoke(controls[i], cx)
                } else if self.focus.is_none() && rows {
                    self.invoke(controls[first], cx)
                }
            }
            Key::Delete => {
                if let Some(id) = self.focus.and_then(Act::row) {
                    self.invoke(Act::Remove(id), cx)
                }
            }
            Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown => {
                let next = match key {
                    Key::Home => first,
                    Key::End if rows => n - 2,
                    Key::End => n - 1,
                    Key::PageUp | Key::PageDown if rows => {
                        let delta = if key == Key::PageDown { self.list().h } else { -self.list().h };
                        let y =
                            self.rows.iter().find(|r| Some(r.key) == self.focus.and_then(Act::row)).map_or(self.scroll, |r| r.y);
                        let i = self.rows.partition_point(|r| r.y < y + delta).min(self.rows.len() - 1);
                        first + 2 * i
                    }
                    Key::Up | Key::Down if rows => {
                        let step = if key == Key::Up { n - 2 } else { 2 };
                        at.filter(|i| *i >= first).map_or(first, |i| (i + step) % n)
                    }
                    _ if matches!(key, Key::Left | Key::Up) || key == Key::Tab && mods.shift => (at.unwrap_or(0) + n - 1) % n,
                    _ => at.map_or(0, |i| (i + 1) % n),
                };
                self.focus = Some(controls[next]);
                self.hover = None;
                self.pressed = None;
                self.reveal();
                cx.orders.repaint();
            }
            _ => return false,
        }
        true
    }
    fn names(&self, v: &View) -> Vec<Named> {
        self.descriptions(v)
    }
}
