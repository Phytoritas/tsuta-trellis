//! The drawer stays open beside the other screens. Items are identified by
//! their IDs even while a drop or a file check changes the list underneath.
mod layout;
mod paint;
#[cfg(test)]
mod tests;

use crate::{
    drawer::{Kind, Thing},
    moments::Id,
    panel::*,
    parts,
    state::{Command, State, What},
    words::{self, either},
};
use layout::{Layout, Rows};
use std::{any::Any, path::PathBuf, time::Duration};
use tsuta_shell::workspace::link::WorkState;
use tsuta_ui::{
    canvas::Canvas,
    geometry::{Point, Rect},
    layers::Motion,
    motion::Curve,
};

const RIGHT: Point = Point { x: 14.0, y: 0.0 };

pub(super) fn count(n: usize) -> String {
    format!("{n}{}", either("개", if n == 1 { " item" } else { " items" }))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Spot {
    #[default]
    Close,
    Item(u64),
    Remove(u64),
    Result,
    Collect,
    Pack,
    Clear,
}

impl Spot {
    fn label(self) -> &'static str {
        match self {
            Self::Close => either("서랍 닫기", "Close drawer"),
            Self::Remove(_) => either("서랍에서 빼기", "Remove from drawer"),
            Self::Collect => words::collect(),
            Self::Pack => words::pack(),
            Self::Clear => words::empty_drawer(),
            Self::Result => either("결과 폴더 열기", "Open destination folder"),
            Self::Item(_) => "",
        }
    }
    fn id(self) -> Option<u64> {
        match self {
            Self::Item(id) | Self::Remove(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Default, PartialEq)]
struct Status {
    title: String,
    detail: String,
    folder: Option<PathBuf>,
}

impl Status {
    fn of(state: &State) -> Self {
        let moments = &state.moments;
        if let Some(running) = moments
            .works
            .iter()
            .rev()
            .find(|r| matches!(r.id, Id::Win(_)) && (r.work.title == words::copying() || r.work.title == words::packing()))
        {
            let mut title = running.work.title.clone();
            if running.work.state == WorkState::Held {
                title.push_str(either(" · 잠시 멈춤", " · Paused"));
            }
            if let Some(p) = running.fraction() {
                title.push_str(&format!("  {:.0}%", p * 100.0));
            }
            return Self { title, detail: running.work.text.clone(), folder: None };
        }
        let packed = either("ZIP으로 묶음", "Created ZIP");
        let copied = either("폴더에 모음", "Collected files");
        if let Some((_, deed)) = moments.deeds.iter().find(|(id, d)| {
            matches!(id, Id::Win(_)) && (d.title.starts_with(packed) || d.title.starts_with(copied)) && !d.text.is_empty()
        }) {
            let detail = if deed.title.starts_with(packed) {
                deed.files.first().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| deed.text.clone())
            } else {
                deed.text.clone()
            };
            let title = format!("{} · {}", either("최근 작업", "Last result"), deed.title);
            return Self { title, detail, folder: Some(PathBuf::from(&deed.text)) };
        }
        Self::default()
    }
}

#[derive(Default)]
pub struct Drawer {
    layout: Layout,
    rows: Rows,
    status: Status,
    focus: Option<Spot>,
    hot: Option<Spot>,
    down: Option<(Spot, Point)>,
    insert: Option<usize>,
    pointer: Option<Point>,
    over: bool,
    opened: bool,
    samples: Option<Vec<Thing>>,
}

impl Drawer {
    fn items<'a>(&'a self, state: &'a State) -> &'a [Thing] {
        self.samples.as_deref().unwrap_or(&state.drawer)
    }
    fn arrange(&mut self, pane: Rect, state: &State) {
        let height = if self.over {
            54.0
        } else if !self.status.title.is_empty() {
            46.0
        } else {
            0.0
        };
        self.layout = Layout::new(pane, height);
        self.rows.reset(self.samples.as_deref().unwrap_or(&state.drawer), self.layout.list);
        let gone = |spot: Spot| {
            spot.id().is_some_and(|id| self.index(id, state).is_none()) || (spot == Spot::Result && self.status.folder.is_none())
        };
        let missing = self.focus.is_some_and(gone);
        let lifted = self.down.is_some_and(|(spot, _)| gone(spot));
        if missing {
            self.focus = None;
        }
        if lifted {
            self.down = None;
        }
        self.insert = None;
        self.hot = self.pointer.and_then(|at| self.hit(at, state));
    }
    fn index(&self, id: u64, state: &State) -> Option<usize> {
        self.items(state).iter().position(|t| t.id == id)
    }
    fn remove_visible(&self, id: u64) -> bool {
        self.focus == Some(Spot::Item(id)) || self.hot.and_then(Spot::id) == Some(id)
    }
    fn hit(&self, at: Point, state: &State) -> Option<Spot> {
        let l = &self.layout;
        if l.edge().contains(at) {
            return Some(Spot::Close);
        }
        if l.band.contains(at) && !self.over && self.status.folder.is_some() {
            return Some(Spot::Result);
        }
        if let Some(i) = self.rows.hit(at, l.list) {
            let id = self.items(state)[i].id;
            let remove = Layout::remove(self.rows.row(i, l.list));
            return Some(if remove.contains(at) && self.remove_visible(id) { Spot::Remove(id) } else { Spot::Item(id) });
        }
        l.buttons
            .iter()
            .find(|(spot, area)| area.contains(at) && (*spot == Spot::Close || !self.items(state).is_empty()))
            .map(|p| p.0)
    }
    fn damage(&self, spot: Option<Spot>, cx: &mut Cx) {
        let Some(spot) = spot else { return };
        let l = &self.layout;
        let area = if let Some(id) = spot.id() {
            let Some(i) = self.index(id, cx.state) else { return };
            self.rows.row(i, l.list).inset(-3.0, -3.0).overlap(l.body())
        } else if spot == Spot::Result {
            l.band
        } else {
            let Some((_, area)) = l.buttons.iter().find(|p| p.0 == spot) else { return };
            area.inset(-3.0, -3.0)
        };
        if !area.is_empty() {
            cx.orders.repaint_area(area);
        }
    }
    fn focus(&mut self, spot: Option<Spot>, cx: &mut Cx) {
        let old = self.focus;
        self.focus = spot;
        if let Some(id) = spot.and_then(Spot::id)
            && let Some(i) = self.index(id, cx.state)
            && self.rows.reveal(i, self.layout.list)
        {
            cx.orders.repaint_area(self.layout.body());
        }
        if old != spot {
            self.damage(old, cx);
            self.damage(spot, cx);
        }
    }
    fn hover(&mut self, at: Option<Point>, cx: &mut Cx) {
        self.pointer = at;
        let next = at.and_then(|p| self.hit(p, cx.state));
        if self.hot != next {
            self.damage(self.hot, cx);
            self.hot = next;
            self.damage(next, cx);
        }
        if let Some(spot) = next {
            cx.orders.cursor(if matches!(spot, Spot::Item(_)) { Cursor::Move } else { Cursor::Hand });
        }
    }
    fn act(&mut self, spot: Spot, cx: &mut Cx) {
        if spot == Spot::Close {
            cx.orders.close();
            return;
        }
        if spot == Spot::Result {
            if let Some(folder) = &self.status.folder {
                cx.send(Command::OpenFile(folder.clone()));
            }
            return;
        }
        if self.items(cx.state).is_empty() {
            return;
        }
        match spot {
            Spot::Collect | Spot::Pack => {
                cx.send(Command::RefreshDrawer);
                cx.send(if spot == Spot::Collect { Command::Collect(None) } else { Command::Pack(None) });
            }
            Spot::Clear => cx.send(Command::ClearDrawer),
            Spot::Remove(id) => {
                if let Some(i) = self.index(id, cx.state) {
                    if self.focus == Some(Spot::Item(id)) {
                        let items = self.items(cx.state);
                        self.focus =
                            items.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| items.get(j))).map(|t| Spot::Item(t.id));
                    }
                    cx.send(Command::RemoveThing(id));
                }
            }
            _ => {}
        }
    }
    fn insertion(&mut self, gap: Option<usize>, cx: &mut Cx) {
        if self.insert != gap {
            for i in [self.insert, gap].into_iter().flatten() {
                cx.orders.repaint_area(self.rows.line(i, self.layout.list).inset(-1.0, -1.0));
            }
            self.insert = gap;
        }
    }
    fn drag(&mut self, at: Point, cx: &mut Cx) {
        let Some((Spot::Item(id), from)) = self.down else { return };
        if !self.layout.pane.contains(at) {
            self.down = None;
            self.insertion(None, cx);
            self.hover(None, cx);
            cx.send(Command::DragThings(vec![id]));
        } else if self.insert.is_some() || (at.y - from.y).abs() > 6.0 {
            let list = self.layout.list;
            self.insertion(Some(self.rows.gap(at, list)), cx);
            cx.orders.cursor(Cursor::Move);
            if self.auto_scroll(at) != 0.0 {
                cx.wake_in(Duration::from_millis(35));
            }
        }
    }
    fn auto_scroll(&self, at: Point) -> f32 {
        let list = self.layout.list;
        if at.y < list.y + 12.0 && self.rows.scroll > 0.0 {
            -20.0
        } else if at.y > list.bottom() - 12.0 && self.rows.scroll < self.rows.limit(list) {
            20.0
        } else {
            0.0
        }
    }
    fn tab(&mut self, back: bool, cx: &mut Cx) {
        let mut stops = vec![Spot::Close];
        if self.status.folder.is_some() && !self.over {
            stops.push(Spot::Result);
        }
        if let Some(item) = self.items(cx.state).first() {
            stops.push(self.focus.filter(|s| matches!(s, Spot::Item(_))).unwrap_or(Spot::Item(item.id)));
            stops.extend([Spot::Collect, Spot::Pack, Spot::Clear]);
        }
        let n = stops.len();
        let current = stops.iter().position(|&s| Some(s) == self.focus);
        let next = if back { (current.unwrap_or(0) + n - 1) % n } else { current.map_or(0, |i| (i + 1) % n) };
        self.focus(Some(stops[next]), cx);
    }
    fn choose(&mut self, key: Key, reorder: bool, cx: &mut Cx) {
        let items = self.items(cx.state);
        if items.is_empty() {
            return;
        }
        let selected = self.focus.and_then(Spot::id).and_then(|id| self.index(id, cx.state));
        let last = items.len() - 1;
        let list = self.layout.list;
        let i = match key {
            Key::Home => 0,
            Key::End => last,
            Key::PageUp | Key::PageDown => {
                let start = selected.unwrap_or_else(|| self.rows.visible(list).start);
                let d = if key == Key::PageUp { -list.h } else { list.h };
                let mut i = start;
                let y = self.rows.row(start, list).y + d;
                if d < 0.0 {
                    while i > 0 && self.rows.row(i, list).y > y {
                        i -= 1;
                    }
                } else {
                    while i < last && self.rows.row(i, list).y < y {
                        i += 1;
                    }
                }
                i
            }
            Key::Up => selected.map_or(last, |i| i.saturating_sub(1)),
            _ => selected.map_or(0, |i| (i + 1).min(last)),
        };
        if reorder && let Some(from) = selected {
            if i != from {
                cx.send(Command::OrderThing(items[from].id, i));
            }
        } else {
            self.focus(Some(Spot::Item(items[i].id)), cx);
        }
    }
}

impl Panel for Drawer {
    fn manners(&self) -> Manners {
        Manners { focus: true, ..Manners::QUIET }
    }
    fn place(&mut self, room: &Room, state: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        let w = (free.w - 24.0).clamp(1.0, 320.0);
        let h = (free.h - 24.0).clamp(1.0, 680.0);
        let area = parts::around(Rect::new(free.right() - w - 12.0, free.center().y - h / 2.0, w, h));
        self.arrange(parts::inner(Rect { x: 0.0, y: 0.0, ..area }), state);
        area
    }
    fn holds(&self, at: Point) -> bool {
        self.layout.pane.contains(at) || self.layout.edge().contains(at)
    }
    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }
    fn layers(&mut self, cx: &mut Cx) {
        self.arrange(parts::inner(cx.area), cx.state);
        if !self.opened {
            cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        }
    }
    fn opened(&mut self, cx: &mut Cx) {
        self.opened = true;
        self.focus = None;
        self.pointer = None;
        self.down = None;
        self.over = false;
        self.status = Status::of(cx.state);
        self.arrange(parts::inner(cx.area), cx.state);
        if cx.stage.all.opacity(cx.now) < 0.001 {
            cx.stage.all.move_to(RIGHT, Motion::AT_ONCE);
        }
        let motion = Motion::new(180, Curve::SETTLE);
        cx.stage.all.move_to(Point::default(), motion);
        cx.stage.all.fade_to(1.0, motion);
        cx.send(Command::RefreshDrawer);
        cx.orders.repaint();
    }
    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.opened = false;
        self.down = None;
        self.insert = None;
        let motion = Motion::new(130, Curve::LEAVE);
        cx.stage.all.move_to(RIGHT, motion);
        cx.stage.all.fade_to(0.0, motion);
        Duration::from_millis(130)
    }
    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        self.draw(canvas, area, view);
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Moments => {
                let next = Status::of(cx.state);
                if next == self.status {
                    return;
                }
                let same = self.status.title.is_empty() == next.title.is_empty();
                self.status = next;
                if same && (self.focus != Some(Spot::Result) || self.status.folder.is_some()) {
                    cx.orders.repaint_area(self.layout.band);
                    return;
                }
            }
            What::Drawer => {}
            _ => return,
        }
        self.arrange(parts::inner(cx.area), cx.state);
        if let Some(id) = self.focus.and_then(Spot::id)
            && let Some(i) = self.index(id, cx.state)
        {
            self.rows.reveal(i, self.layout.list);
        }
        cx.orders.repaint_area(self.layout.pane.inset(5.0, 5.0));
    }
    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        if let Ok(over) = result.downcast::<DragOver>()
            && self.opened
            && self.over != over.0
        {
            self.over = over.0;
            self.hover(None, cx);
            self.arrange(parts::inner(cx.area), cx.state);
            cx.orders.repaint_area(self.layout.pane.inset(5.0, 5.0));
        }
    }
    fn woke(&mut self, cx: &mut Cx) {
        if self.insert.is_some()
            && let Some(at) = self.pointer
            && self.rows.move_by(self.auto_scroll(at), self.layout.list)
        {
            cx.orders.repaint_area(self.layout.body());
            self.drag(at, cx);
        }
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) => {
                self.hover(Some(at), cx);
                self.drag(at, cx);
            }
            Pointer::Down(at, Button::Left, _) => {
                self.hover(Some(at), cx);
                self.down = self.hot.map(|spot| (spot, at));
                if !matches!(self.hot, Some(Spot::Remove(_))) {
                    self.focus(self.hot.filter(|spot| matches!(spot, Spot::Item(_))), cx);
                }
                self.damage(self.hot, cx);
            }
            Pointer::Up(at, Button::Left) => {
                let Some((spot, _)) = self.down.take() else { return };
                self.damage(Some(spot), cx);
                self.hover(Some(at), cx);
                if self.insert.is_some() {
                    self.insertion(None, cx);
                    if self.layout.pane.contains(at)
                        && let Spot::Item(id) = spot
                        && let Some(i) = self.index(id, cx.state)
                    {
                        let gap = self.rows.gap(at, self.layout.list);
                        let to = gap - usize::from(gap > i);
                        if to != i {
                            cx.send(Command::OrderThing(id, to));
                        }
                    }
                } else if self.hot == Some(spot) {
                    self.act(spot, cx);
                }
            }
            Pointer::Wheel(at, notches) => {
                if self.rows.move_by(-notches * 56.0, self.layout.list) {
                    self.hover(Some(at), cx);
                    cx.orders.repaint_area(self.layout.body());
                    self.drag(at, cx);
                }
            }
            Pointer::Leave => {
                self.down = None;
                self.insertion(None, cx);
                self.hover(None, cx);
            }
            _ => {}
        }
    }
    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        match key {
            Key::Escape => cx.orders.close(),
            Key::Tab => self.tab(mods.shift, cx),
            Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown => {
                self.hover(None, cx);
                self.choose(key, mods.alt && matches!(key, Key::Up | Key::Down), cx);
            }
            Key::Backspace | Key::Delete => {
                if let Some(id) = self.focus.and_then(Spot::id) {
                    self.act(Spot::Remove(id), cx);
                }
            }
            Key::Enter => self.act(self.focus.filter(|spot| spot.id().is_none()).unwrap_or(Spot::Collect), cx),
            Key::Space => {
                if let Some(spot) = self.focus {
                    self.act(spot, cx);
                }
            }
            Key::Letter('Z') if mods.ctrl && mods.shift && !mods.alt => self.act(Spot::Pack, cx),
            _ => return false,
        }
        true
    }
    fn names(&self, view: &View) -> Vec<Named> {
        self.accessible(view)
    }
    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        match step {
            "many" => {
                self.samples = Some(
                    cx.state
                        .drawer
                        .iter()
                        .cycle()
                        .take(200)
                        .enumerate()
                        .map(|(i, t)| {
                            let mut item = t.clone();
                            item.id = (i + 1) as u64;
                            item
                        })
                        .collect(),
                );
                self.arrange(parts::inner(cx.area), cx.state);
                cx.orders.repaint();
            }
            "over" | "away" => self.done(Box::new(DragOver(step == "over")), cx),
            _ => return false,
        }
        true
    }
}
