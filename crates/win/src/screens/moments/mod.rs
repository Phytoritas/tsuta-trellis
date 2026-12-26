//! One quiet window for the front of the queue. Only the visible prompt owns a deadline.
mod layout;
mod paint;
pub(crate) use paint::ago;
#[cfg(test)]
mod tests;

use crate::{
    moments::{Id, Moment, Running},
    panel::*,
    parts,
    screens::Screen,
    state::{Command, State, What},
    words::{self, either},
};
use std::time::{Duration, Instant};
use trellis_files::api::{FileTime, ThumbnailKey};
use tsuta_shell::workspace::link::WorkState;
use tsuta_ui::{
    canvas::Canvas,
    geometry::{Point, Rect},
    icons::Icon,
    layers::Motion,
    motion::Curve,
};

const OFFER: Duration = Duration::from_secs(10);
const LAST: Duration = Duration::from_millis(1400);
const STEP: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Close,
    Move,
    Choose,
    Hold(Id, bool),
    Copy,
    Read,
    Undo(Id),
    Show(usize),
}

struct Control {
    action: Act,
    area: Rect,
    label: &'static str,
    icon: Option<Icon>,
    primary: bool,
}

fn ended(r: &Running) -> bool {
    matches!(r.work.state, WorkState::Failed | WorkState::Finished)
}

// Windows quiet hours suppress automatic offers, never a visit to Recent actions.
fn hidden(s: &State) -> bool {
    s.tidying.sharing || s.is_open(Screen::Select)
}

#[derive(Default)]
pub struct Moments {
    pane: Rect,
    dy: f32,
    current: Option<Moment>,
    pressed: Option<Act>,
    hover: Option<Act>,
    focus: Option<Act>,
    pending: Vec<Id>,
    scroll: f32,
    limit: f32,
    over: bool,
    expires: Option<Instant>,
    remaining: Duration,
    painted: Option<Instant>,
    next: Option<Instant>,
    photo: Option<ThumbnailKey>,
    begun: bool,
}

impl Moments {
    fn enabled(&self, a: Act) -> bool {
        !matches!(a,Act::Undo(id) if self.pending.contains(&id))
    }

    fn use_button(&mut self, a: Act, cx: &mut Cx) {
        let m = &cx.view.state.moments;
        if !self.enabled(a) || hidden(cx.state) || m.front() != self.current.as_ref() {
            return;
        }
        match (a, m.front()) {
            (Act::Close, _) => cx.send(Command::DismissMoment),
            (Act::Move | Act::Choose, Some(Moment::Download { file, folder })) => {
                let into = if a == Act::Move { folder.clone() } else { None };
                cx.send(Command::MoveDownload { path: file.path.clone(), into });
                // The picker can still be cancelled. A successful move retires the offer in moved().
                if a == Act::Move {
                    cx.send(Command::DismissMoment);
                }
            }
            (Act::Hold(id, hold), Some(Moment::Work(current))) if id == *current => cx.send(Command::HoldWork(id, hold)),
            (Act::Copy, Some(Moment::Reading(text))) => cx.send(Command::CopyText(text.clone())),
            (Act::Read, Some(Moment::Reading(_))) => cx.send(Command::ReadScreen),
            (Act::Undo(id), Some(Moment::Deeds)) if m.deeds.iter().any(|(key, _)| *key == id) => {
                self.focus = Some(a);
                self.pending.push(id);
                cx.send(Command::UndoDeed(id));
                cx.orders.repaint_area(self.pane);
            }
            (Act::Show(n), Some(Moment::Deeds)) => {
                if let Some(item) = m.missed.get(n) {
                    cx.send(Command::ShowMoment(item.clone()));
                }
            }
            _ => {}
        }
    }

    fn reset(&mut self, cx: &mut Cx) {
        self.current = cx.state.moments.front().cloned();
        self.hover = None;
        self.pressed = None;
        self.focus = None;
        self.scroll = 0.;
        self.expires = None;
        self.remaining = OFFER;
        self.next = None;
        self.painted = None;
        self.photo = None;
        if let Some(Moment::Download { file, .. }) = &self.current {
            if !self.over {
                self.expires = Some(cx.now + OFFER);
                cx.wake_in(OFFER);
            }
            // The sheet and its results share the list of thumbnail requests.
            if !cx.state.is_open(Screen::Sheet) {
                let key = ThumbnailKey {
                    path: file.path.clone(),
                    size: file.bytes,
                    modified: FileTime(0),
                    edge: (36. * cx.scale).ceil() as u32,
                };
                self.photo = Some(key.clone());
                cx.send(Command::Thumbnails(vec![key]));
            }
        }
    }

    fn over(&mut self, over: bool, cx: &mut Cx) {
        if over == self.over {
            return;
        }
        self.over = over;
        if !matches!(self.current, Some(Moment::Download { .. })) {
            return;
        }
        if over {
            if let Some(later) = self.expires.take() {
                self.remaining = later.saturating_duration_since(cx.now).max(Duration::from_secs(2));
            }
        } else {
            self.expires = Some(cx.now + self.remaining);
            cx.wake_in(self.remaining);
        }
    }

    fn update_work(&mut self, cx: &mut Cx) {
        let Some(Moment::Work(id)) = self.current else { return };
        let Some(r) = cx.view.state.moments.work(id) else {
            cx.send(Command::DismissMoment);
            return;
        };
        if !ended(r) {
            self.expires = None;
        }
        if ended(r) && self.expires.is_none() {
            self.expires = Some(cx.now + LAST);
            cx.wake_in(LAST);
        }
        if self.pane.is_empty() {
            self.next = None;
            return;
        }
        if let Some(last) = self.painted
            && cx.now < last + STEP
        {
            self.next = Some(last + STEP);
            cx.orders.wake_at(last + STEP);
            return;
        }
        self.next = None;
        self.painted = Some(cx.now);
        cx.orders.repaint_area(self.pane.inset(7., 6.));
    }

    fn scroll_to(&mut self, position: f32, cx: &mut Cx) {
        let next = position.clamp(0., self.limit);
        if next != self.scroll {
            self.scroll = next;
            self.pressed = None;
            self.hover = None;
            self.focus = None;
            cx.orders.repaint_area(self.pane);
        }
    }

    fn highlight(&mut self, hover: Option<Act>, press: Option<Act>, focus: Option<Act>, cx: &mut Cx) {
        let before = [self.hover, self.pressed, self.focus];
        let after = [hover, press, focus];
        if before != after {
            for c in self.controls(cx.state) {
                if before.contains(&Some(c.action)) || after.contains(&Some(c.action)) {
                    cx.orders.repaint_area(c.area.inset(-3., -3.));
                }
            }
            (self.hover, self.pressed, self.focus) = (hover, press, focus);
        }
    }
}

impl Panel for Moments {
    fn manners(&self) -> Manners {
        Manners::QUIET
    }

    fn place(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        self.layout(room, state, canvas)
    }

    fn holds(&self, at: Point) -> bool {
        self.pane.contains(at)
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        if hidden(view.state) || self.pane.is_empty() { Backdrop::None } else { parts::pane_backdrop(view) }
    }

    fn opened(&mut self, cx: &mut Cx) {
        if hidden(cx.state) || cx.state.moments.front().is_none() {
            cx.orders.close();
            return;
        }
        if !self.begun || cx.stage.all.opacity(cx.now) < 0.001 {
            cx.stage.all.move_to(Point { x: 0., y: self.dy }, Motion::AT_ONCE);
            cx.stage.all.fade_to(0., Motion::AT_ONCE);
        }
        self.begun = true;
        let arrive = Motion::new(180, Curve::SETTLE);
        cx.stage.all.move_to(Point::default(), arrive);
        cx.stage.all.fade_to(1., arrive);
        self.over = false;
        self.reset(cx);
        self.update_work(cx);
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.expires = None;
        self.next = None;
        self.pressed = None;
        self.over = false;
        if hidden(cx.state) {
            cx.stage.all.fade_to(0., Motion::AT_ONCE);
            return Duration::ZERO;
        }
        let leave = Motion::new(130, Curve::LEAVE);
        cx.stage.all.move_to(Point { x: 0., y: self.dy }, leave);
        cx.stage.all.fade_to(0., leave);
        Duration::from_millis(130)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if hidden(cx.state) {
            cx.orders.close();
            return;
        }
        match what {
            What::Screens => cx.orders.place_again(),
            What::Moments => {
                cx.orders.place_again();
                if cx.state.moments.front().is_none() {
                    cx.orders.close();
                    return;
                }
                self.pending.retain(|id| cx.state.moments.deeds.iter().any(|(key, _)| key == id));
                if self.current.as_ref() != cx.state.moments.front() {
                    self.reset(cx);
                    cx.orders.repaint();
                }
                if matches!(self.current, Some(Moment::Work(_))) {
                    self.update_work(cx);
                } else {
                    if matches!(self.pressed, Some(Act::Show(_))) {
                        self.pressed = None;
                    }
                    cx.orders.repaint_area(self.pane);
                }
            }
            What::Clock if matches!(self.current, Some(Moment::Deeds)) => cx.orders.repaint_area(self.pane),
            // A missing thumbnail leaves the download icon already in the first picture.
            What::Files if self.photo.as_ref().is_some_and(|key| matches!(cx.state.thumbnails.get(key), Some(Some(_)))) => {
                cx.orders.repaint_area(self.pane)
            }
            _ => {}
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        if hidden(cx.state) || cx.state.moments.front() != self.current.as_ref() {
            return;
        }
        if self.expires.is_some_and(|deadline| deadline <= cx.now) {
            self.expires = None;
            cx.send(Command::DismissMoment);
            return;
        }
        if self.next.is_some_and(|t| t <= cx.now) {
            self.next = None;
            self.update_work(cx)
        }
        for time in [self.expires, self.next].into_iter().flatten() {
            cx.orders.wake_at(time)
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        if !self.pane.is_empty() && !hidden(view.state) {
            self.draw(canvas, area, view)
        }
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let at = match pointer {
            Pointer::Down(at, ..) | Pointer::Move(at) | Pointer::Up(at, _) | Pointer::Wheel(at, _) => at,
            Pointer::Leave => {
                self.over(false, cx);
                self.highlight(None, None, self.focus, cx);
                return;
            }
        };
        self.over(self.holds(at), cx);
        let hit = self.controls(cx.state).iter().find(|c| c.area.contains(at) && self.enabled(c.action)).map(|c| c.action);
        if hit.is_some() {
            cx.orders.cursor(Cursor::Hand)
        }
        match pointer {
            Pointer::Move(_) => self.highlight(hit, self.pressed, self.focus, cx),
            Pointer::Down(_, Button::Left, _) => {
                if self.holds(at) {
                    cx.orders.take_keyboard();
                }
                self.highlight(hit, hit, None, cx)
            }
            Pointer::Up(_, Button::Left) => {
                let was = self.pressed;
                self.highlight(hit, None, None, cx);
                if let Some(a) = hit
                    && Some(a) == was
                {
                    self.use_button(a, cx)
                }
            }
            Pointer::Wheel(_, amount) => {
                let step = if matches!(self.current, Some(Moment::Deeds)) { 1. } else { 38. };
                self.scroll_to(self.scroll - amount * step, cx)
            }
            _ => {}
        }
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let history = matches!(self.current, Some(Moment::Deeds));
        let controls = self.controls(cx.state);
        let enabled: Vec<Act> = controls.iter().map(|c| c.action).filter(|a| self.enabled(*a)).collect();
        if enabled.is_empty() {
            return false;
        }
        let at = enabled.iter().position(|a| Some(*a) == self.focus);
        match key {
            Key::Escape => self.use_button(Act::Close, cx),
            Key::Enter | Key::Space if self.focus.is_some() && at.is_none() => {}
            Key::Enter | Key::Space => self.use_button(enabled[at.unwrap_or(0)], cx),
            Key::Letter('C') if mods.ctrl && enabled.contains(&Act::Copy) => self.use_button(Act::Copy, cx),
            Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End if self.limit > 0. => {
                let line = if history { 1. } else { 20. };
                let page = if history { layout::rows(self.pane) as f32 } else { layout::reading_body(self.pane).h };
                self.scroll_to(
                    match key {
                        Key::Up => self.scroll - line,
                        Key::Down => self.scroll + line,
                        Key::PageUp => self.scroll - page,
                        Key::PageDown => self.scroll + page,
                        Key::Home => 0.,
                        _ => self.limit,
                    },
                    cx,
                )
            }
            Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down => {
                let back = matches!(key, Key::Left | Key::Up) || key == Key::Tab && mods.shift;
                let n = enabled.len();
                let index = if back { (at.unwrap_or(0) + n - 1) % n } else { at.map_or(0, |i| (i + 1) % n) };
                self.highlight(None, None, Some(enabled[index]), cx);
            }
            _ => return false,
        }
        true
    }

    fn names(&self, view: &View) -> Vec<Named> {
        self.descriptions(view)
    }
}
