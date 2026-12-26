//! Account setup and calendar visibility. Keep the entered keys only in this pane.

mod layout;
mod paint;
#[cfg(test)]
mod tests;

use crate::calendars::{Action, Private};
use crate::panel::*;
use crate::parts;
use crate::state::{Command, State, What};
use crate::words::{self, either};
use layout::{Act, HEAD, Layout};
use std::time::Duration;
use tsuta_agenda::{Keys, Service, Status};
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::text_field::TextField;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Id,
    Secret,
}

#[derive(Default)]
pub struct Pane {
    pane: Rect,
    layout: Layout,
    setup: Option<Service>,
    fields: [[TextField; 2]; 2],
    message: Option<(Service, &'static str)>,
    confirm: Option<Act>,
    focus: Option<Act>,
    by_keys: bool,
    hover: Option<Act>,
    down: Option<Act>,
    scroll: f32,
    follow: bool,
}

impl Pane {
    fn close_button(&self) -> Rect {
        Rect::new(self.pane.right() - 38., self.pane.y + 7., 30., 30.)
    }

    fn body(&self) -> Rect {
        Rect { y: self.pane.y + HEAD, h: (self.pane.h - HEAD).max(0.), ..self.pane }
    }

    fn at(&self, area: Rect) -> Rect {
        area.moved(self.pane.x, self.body().y - self.scroll)
    }

    fn limit(&self) -> f32 {
        (self.layout.height - self.body().h).max(0.)
    }

    fn hit(&self, p: Point) -> Option<Act> {
        if self.close_button().contains(p) {
            return Some(Act::Close);
        }
        if !self.body().contains(p) {
            return None;
        }
        self.layout.rows.iter().find(|row| self.at(row.area).contains(p)).and_then(|row| row.act.clone())
    }

    fn reveal(&mut self) {
        if self.focus.is_some()
            && let Some(row) = self.layout.rows.iter().find(|row| row.act == self.focus)
        {
            self.scroll = self.scroll.max(row.area.bottom() + 7. - self.body().h).min(row.area.y - 7.);
        }
        self.scroll = self.scroll.clamp(0., self.limit());
    }

    fn take_keys(&mut self, service: Option<Service>, cx: &mut Cx) {
        if self.setup.is_some() != service.is_some() {
            cx.send(Command::Calendar(Action::TakingKeys(service.is_some())));
        }
        self.setup = service;
        self.fields = Default::default();
    }

    fn sync(&mut self, cx: &mut Cx) {
        if let Some(service) = self.setup
            && cx.state.calendars.account(service).has_keys
        {
            self.take_keys(None, cx);
        }
        self.down = None;
        cx.orders.place_again();
        cx.orders.repaint();
    }

    fn register(&mut self, s: Service, cx: &mut Cx) {
        let [id, secret] = &mut self.fields[s as usize];
        let keys = Keys { id: id.text().trim().into(), secret: secret.text().trim().into() };
        if keys.id.is_empty() || (s == Service::Google && keys.secret.is_empty()) {
            let field = if keys.id.is_empty() { Field::Id } else { Field::Secret };
            self.focus = Some(Act::Field(s, field));
            self.message = Some((s, either("비어 있는 키를 입력해 주세요", "Fill in the missing key.")));
            return;
        }
        self.fields[s as usize] = Default::default();
        cx.send(Command::Calendar(Action::Register(s, Private(keys))));
    }

    fn activate(&mut self, act: Act, cx: &mut Cx) {
        let confirmed = self.confirm.take() == Some(act.clone());
        self.message = None;
        match act {
            Act::Close => return cx.orders.close(),
            Act::Setup(s) => {
                self.take_keys((self.setup != Some(s)).then_some(s), cx);
                self.focus = Some(Act::Setup(s));
            }
            Act::Developer(s) => {
                let page = match s {
                    Service::Google => "https://console.cloud.google.com",
                    Service::Kakao => "https://developers.kakao.com",
                };
                cx.send(Command::OpenFile(page.into()));
            }
            Act::Copy => {
                cx.send(Command::CopyText(tsuta_agenda::KAKAO_RETURN.into()));
                cx.send(Command::Say(words::copied().into()));
            }
            Act::Field(s, field) | Act::Paste(s, field) => {
                self.focus = Some(Act::Field(s, field));
                if matches!(act, Act::Paste(..)) {
                    self.fields[s as usize][field as usize].select_all();
                    cx.orders.paste = true;
                }
            }
            Act::Register(s) => self.register(s, cx),
            Act::Forget(_) | Act::Disconnect(_) if !confirmed => self.confirm = Some(act),
            Act::Forget(s) => {
                self.take_keys(Some(s), cx);
                cx.send(Command::Calendar(Action::Forget(s)));
            }
            Act::Connect(s) => cx.send(Command::Calendar(Action::Connect(s))),
            Act::Cancel(s) => cx.send(Command::Calendar(Action::Cancel(s))),
            Act::Disconnect(s) => cx.send(Command::Calendar(Action::Disconnect(s))),
            Act::Show(s, id) => {
                if let Some(calendar) = cx.state.calendars.list(s).iter().find(|c| c.id == id) {
                    let shown = !calendar.shown;
                    cx.send(Command::Calendar(Action::Show(s, id, shown)));
                }
            }
            Act::Ask(_) => cx.send(Command::Calendar(Action::Refresh)),
        }
        self.follow = true;
        cx.orders.place_again();
        cx.orders.repaint();
    }
}

impl Panel for Pane {
    fn manners(&self) -> Manners {
        // Getting an ID and a secret from the browser takes more than one trip.
        Manners { leaves: false, ..Manners::SCREEN }
    }

    fn place(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        let free = room.free();
        let width = (free.w - 16.).clamp(1., 406.);
        self.layout = Layout::new(self, state, canvas, width);
        let height = (HEAD + self.layout.height).min((free.h - 16.).clamp(1., 684.));
        let place = room.beside_bar(width, height, tsuta_ui::desk::BELOW_BAR);
        let window = parts::around(place);
        self.pane = parts::inner(Rect { x: 0., y: 0., ..window });
        if !matches!(self.focus, None | Some(Act::Close)) && !self.layout.rows.iter().any(|r| r.act == self.focus) {
            self.focus = None;
        }
        if self.follow {
            self.reveal();
            self.follow = false;
        }
        self.scroll = self.scroll.clamp(0., self.limit());
        window
    }

    fn holds(&self, at: Point) -> bool {
        self.pane.contains(at)
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        self.scroll = 0.;
        if !Service::ALL.into_iter().any(|s| cx.state.calendars.account(s).has_keys) {
            self.take_keys(Some(Service::Google), cx);
        }
        parts::appear(cx.stage);
        self.sync(cx);
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.take_keys(None, cx);
        self.message = None;
        self.confirm = None;
        self.focus = None;
        self.hover = None;
        self.down = None;
        parts::vanish(cx.stage)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if matches!(what, What::Calendars | What::Language) {
            self.sync(cx);
        }
    }

    fn field(&mut self) -> Option<&mut TextField> {
        let Some(Act::Field(s, field)) = self.focus else { return None };
        Some(&mut self.fields[s as usize][field as usize])
    }

    fn pasted(&mut self, text: &str, cx: &mut Cx) {
        cx.send(Command::Calendar(Action::KeyPasted(Private(text.into()))));
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        self.draw(canvas, view);
    }

    fn names(&self, _: &View) -> Vec<Named> {
        let mut names = vec![Named { area: self.close_button(), role: Role::Button, name: either("닫기", "Close").into() }];
        for row in &self.layout.rows {
            let area = self.at(row.area).overlap(self.body());
            if !area.is_empty() {
                names.push(row.name(area));
            }
        }
        names
    }

    fn pointer(&mut self, ptr: Pointer, _: Mods, cx: &mut Cx) {
        let hit = match ptr {
            Pointer::Move(at) | Pointer::Down(at, ..) | Pointer::Up(at, _) => self.hit(at),
            Pointer::Leave => {
                self.down = None;
                None
            }
            Pointer::Wheel(_, change) => {
                let next = (self.scroll - 44. * change).clamp(0., self.limit());
                if next != self.scroll {
                    self.scroll = next;
                    self.down = None;
                    self.hover = None;
                    cx.orders.repaint();
                }
                return;
            }
        };
        if hit.is_some() {
            cx.orders.cursor(if matches!(hit, Some(Act::Field(..))) { Cursor::Text } else { Cursor::Hand });
        }
        if hit != self.hover {
            self.hover = hit.clone();
            cx.orders.repaint();
        }
        match ptr {
            Pointer::Down(_, Button::Left, _) => {
                self.down = hit.clone();
                self.focus = hit;
                self.by_keys = false;
                cx.orders.repaint();
            }
            Pointer::Up(_, Button::Left) => {
                if self.down.take() == hit
                    && let Some(act) = hit
                {
                    self.activate(act, cx);
                }
                cx.orders.repaint();
            }
            _ => {}
        }
    }

    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        if step == "kakao" {
            self.activate(Act::Setup(Service::Kakao), cx);
            return true;
        }
        false
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        if let Some(Act::Field(s, which)) = self.focus {
            match key {
                Key::Enter => {
                    if self.fields[s as usize][which as usize].composing().is_some() {
                        return false;
                    }
                    let act = match which {
                        Field::Id => Act::Field(s, Field::Secret),
                        Field::Secret => Act::Register(s),
                    };
                    self.activate(act, cx);
                    return true;
                }
                Key::Letter('C' | 'X') if mods.ctrl => return true,
                Key::Tab | Key::Up | Key::Down => {}
                _ => return false,
            }
        }
        self.by_keys = true;
        let mut order: Vec<_> = self.layout.rows.iter().filter_map(|r| r.act.clone()).collect();
        order.push(Act::Close);
        let index = order.iter().position(|a| Some(a) == self.focus.as_ref());
        let last = order.len() - 1;
        let next = match key {
            Key::Tab | Key::Up | Key::Down | Key::Left | Key::Right => {
                if matches!(key, Key::Up | Key::Left) || key == Key::Tab && mods.shift {
                    index.filter(|i| *i > 0).map_or(last, |i| i - 1)
                } else {
                    index.filter(|i| *i < last).map_or(0, |i| i + 1)
                }
            }
            Key::Home => 0,
            Key::End => last,
            Key::PageUp => index.unwrap_or(0).saturating_sub(5),
            Key::PageDown => (index.unwrap_or(0) + 5).min(last),
            Key::Enter | Key::Space => {
                if let Some(act) = self.focus.clone() {
                    self.activate(act, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.focus = Some(order[next].clone());
        self.reveal();
        cx.orders.repaint();
        true
    }
}
