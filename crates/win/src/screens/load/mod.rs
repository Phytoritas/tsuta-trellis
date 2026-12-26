//! The rings and the programs using the machine, or those starting with it.
mod layout;
mod model;
mod paint;
#[cfg(test)]
mod tests;
use crate::panel::*;
use crate::state::{Command, Part, State, What};
use crate::{parts, words::either};
use layout::{Act, CHART, COLUMNS, FOOT, Face, HEAD, Layout, ROW};
use model::{Metric, Order};
pub use model::{Page, Programs, Wish};
use std::time::Duration;
use tsuta_shell::system::{autorun, programs::Id};
use tsuta_ui::{
    canvas::Canvas,
    geometry::{Point, Rect},
    icons::Icon,
};

struct Expanded {
    key: String,
    members: Vec<Id>,
}

const MAX_HEIGHT: f32 = 642.;

#[derive(Default)]
pub struct Pane {
    page: Page,
    pane: Rect,
    layout: Layout,
    order: Order,
    expanded: Option<Expanded>,
    confirm: Option<Vec<Id>>,
    focus: Option<Act>,
    by_keys: bool,
    hover: Option<Act>,
    pressed: Option<Act>,
    scroll: f32,
    over_list: bool,
}

impl Pane {
    fn body(&self) -> Rect {
        let p = self.pane;
        let top = HEAD + if self.page == Page::Running { CHART + COLUMNS } else { 0. };
        Rect::new(p.x, p.y + top, p.w, (p.h - top - FOOT).max(0.))
    }
    fn at(&self, item: Rect) -> Rect {
        item.moved(self.pane.x, self.body().y - self.scroll)
    }
    fn limit(&self) -> f32 {
        (self.layout.height - self.body().h).max(0.)
    }
    fn windows(&self) -> Rect {
        let p = self.pane;
        Rect::new(p.x + 8., p.bottom() - FOOT + 5., p.w - 16., FOOT - 10.)
    }
    fn footer(&self) -> &'static str {
        if self.page == Page::Running {
            either("작업 관리자 열기", "Open Task Manager")
        } else {
            either("Windows 시작 앱 설정", "Startup apps in Settings")
        }
    }
    fn close(&self) -> Rect {
        Rect::new(self.pane.right() - 40., self.pane.y + 9., 32., 32.)
    }
    fn tab(&self, page: Page) -> Rect {
        let p = self.pane;
        let width = (p.w - 66.) * 0.5;
        Rect::new(p.x + 10. + if page == Page::Running { 0. } else { width + 4. }, p.y + 8., width, 34.)
    }
    fn dial(&self, m: Metric) -> Rect {
        let p = self.pane;
        let pitch = (p.w - 24.) / 3.;
        Rect::new(p.x + 12. + m as usize as f32 * pitch, p.y + HEAD, pitch, CHART - 4.)
    }
    fn column(&self, m: Metric, y: f32, h: f32) -> Rect {
        let p = self.pane;
        let width = (p.w * 0.146).min(72.);
        Rect::new(p.right() - 17. - (3 - m as usize) as f32 * width, y, width, h)
    }
    fn controls(&self, state: &State) -> Vec<(Act, Named)> {
        let mut out = vec![];
        let mut button = |a: Act, area: Rect, name: String| out.push((a, Named { area, name, role: Role::Button }));
        for page in [Page::Running, Page::Startup] {
            button(Act::Tab(page), self.tab(page), page.title().into());
        }
        button(Act::Close, self.close(), either("닫기", "Close").into());
        if self.page == Page::Running {
            for m in Metric::ALL {
                let value = self.total(m, state);
                button(Act::Dial(m), self.dial(m), format!("{}  {value}", m.name()));
                let sort = if self.order.metric == m {
                    if self.order.ascending { either("오름차순", "Ascending") } else { either("내림차순", "Descending") }
                } else {
                    either("정렬", "Sort")
                };
                button(Act::Column(m), self.column(m, self.body().y - COLUMNS, COLUMNS), format!("{}  {sort}", m.name()));
            }
        }
        button(Act::Windows, self.windows(), self.footer().into());
        out
    }
    fn hit(&self, at: Point, state: &State) -> Option<Act> {
        if self.body().contains(at) {
            return self.layout.items.iter().find(|i| self.at(i.area).contains(at)).and_then(|i| i.action.clone());
        }
        self.controls(state).into_iter().find(|(_, n)| n.area.contains(at)).map(|(a, _)| a)
    }
    fn reveal(&mut self) {
        if self.focus.is_some()
            && let Some(i) = self.layout.items.iter().find(|i| i.action == self.focus)
        {
            let extra = if matches!(&i.action,Some(Act::Group(key)) if self.expanded.as_ref().is_some_and(|e|e.key==*key)) {
                72.
            } else {
                0.
            };
            self.scroll = self.scroll.max(i.area.bottom() + extra - self.body().h).min(i.area.y).clamp(0., self.limit());
        }
    }
    fn icons(&self, cx: &mut Cx) {
        let data = &cx.state.programs;
        let mut icons = vec![];
        let mut pids = vec![];
        // A first batch replaces the small loading message. Layout will grow
        // the pane after this call, so request all icons that could be visible.
        let end = self.scroll + MAX_HEIGHT - HEAD - FOOT;
        for item in &self.layout.items {
            if item.area.y >= end || item.area.bottom() <= self.scroll {
                continue;
            }
            let program = match &item.face {
                Face::Program { key, .. } => data.running.iter().flatten().find(|g| g.program.key == *key).and_then(|group| {
                    pids.extend(group.members.iter().map(|m| m.id.pid));
                    cx.state.icon(key).is_none().then_some(&group.program)
                }),
                Face::Member(pid, _) => {
                    pids.push(*pid);
                    None
                }
                Face::Startup { key, .. } if cx.state.icon(key).is_none() => {
                    data.startup.iter().flatten().find(|e| e.program.key == *key).map(|e| &e.program)
                }
                _ => None,
            };
            if let Some(program) = program {
                icons.push(program.clone());
            }
        }
        if !icons.is_empty() || self.page == Page::Running {
            cx.send(Command::Programs(Wish::Visible { icons, pids }));
        }
    }
    fn sync(&mut self, cx: &mut Cx, follow: bool) {
        let data = &cx.state.programs;
        let hold = self.over_list || self.pressed.is_some() || self.confirm.is_some();
        if self.page == Page::Running {
            let groups = data.running.as_deref().unwrap_or_default();
            self.order.update(groups, hold);
            if let Some(e) = &mut self.expanded {
                if let Some(group) = groups.iter().find(|g| g.program.key == e.key) {
                    let members: Vec<_> = group.members.iter().map(|m| m.id).collect();
                    if self.confirm.as_ref().is_some_and(|ids| *ids != members) || group.protected() {
                        self.confirm = None;
                    }
                    if !hold {
                        e.members = members;
                    }
                } else {
                    self.confirm = None;
                    if !hold {
                        self.expanded = None;
                    }
                }
            }
        }
        self.layout = Layout::build(self, cx.state, self.pane.w);
        self.scroll = self.scroll.min(self.limit());
        if follow {
            self.reveal();
        }
        self.icons(cx);
        cx.orders.place_again();
        cx.orders.repaint();
    }
    fn switch(&mut self, page: Page, cx: &mut Cx) {
        self.page = page;
        self.scroll = 0.;
        self.expanded = None;
        self.confirm = None;
        self.hover = None;
        self.pressed = None;
        self.focus = None;
        self.over_list = false;
        cx.send(Command::Programs(Wish::Visit(Some(page))));
        self.sync(cx, false);
    }
    fn activate(&mut self, a: Act, cx: &mut Cx) {
        if !matches!(a, Act::Confirm(_)) {
            self.confirm = None;
        }
        match a {
            Act::Close => {
                cx.orders.close();
                return;
            }
            Act::Tab(page) => {
                if page != self.page {
                    self.switch(page, cx);
                    return;
                }
            }
            Act::Dial(m) | Act::Column(m) => {
                self.order.choose(m);
                self.order.update(cx.state.programs.running.as_deref().unwrap_or_default(), false);
                self.scroll = 0.;
            }
            Act::Group(key) => {
                self.expanded = if self.expanded.as_ref().is_some_and(|e| e.key == key) {
                    None
                } else {
                    cx.state
                        .programs
                        .running
                        .iter()
                        .flatten()
                        .find(|g| g.program.key == key)
                        .map(|g| Expanded { key, members: g.members.iter().map(|m| m.id).collect() })
                };
            }
            Act::End(key) => {
                if let Some(e) = self.expanded.as_ref().filter(|e| e.key == key) {
                    self.confirm = Some(e.members.clone());
                    self.focus = Some(Act::Confirm(key));
                }
            }
            Act::CloseWindows(key) => {
                if let Some(e) = self.expanded.as_ref().filter(|e| e.key == key) {
                    cx.send(Command::Programs(Wish::Close(key, e.members.clone(), false)));
                }
            }
            Act::Confirm(key) => {
                if let Some(ids) = self.confirm.take() {
                    self.focus = Some(Act::Group(key.clone()));
                    cx.send(Command::Programs(Wish::Close(key, ids, true)));
                }
            }
            Act::Cancel => self.focus = self.expanded.as_ref().map(|e| Act::Group(e.key.clone())),
            Act::Switch(k, on) => {
                cx.send(Command::Programs(Wish::Switch(k, on)));
                self.focus = None;
            }
            Act::Windows => {
                cx.send(Command::Programs(if self.page == Page::Running { Wish::TaskManager } else { Wish::Settings }));
                cx.orders.close();
                return;
            }
        }
        self.sync(cx, true);
    }
}

impl Panel for Pane {
    fn place(&mut self, room: &Room, state: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        let width = (free.w - 16.).clamp(1., 492.);
        if self.pane.w != width || self.layout.items.is_empty() {
            self.layout = Layout::build(self, state, width);
        }
        let top = HEAD + FOOT + if self.page == Page::Running { CHART + COLUMNS } else { 0. };
        let available = (free.h - 16.).clamp(1., MAX_HEIGHT);
        let mut height = (top + self.layout.height).min(available);
        if self.layout.height > available - top
            && let Some(last) = self.layout.items.iter().rev().find(|row| row.area.bottom() + 4. <= available - top)
        {
            height = top + last.area.bottom() + 4.;
        }
        let mut p = room.beside_bar(width, height, tsuta_ui::desk::BELOW_BAR);
        if room.anchor.is_none() {
            p.x = free.right() - width - 8.;
        }
        let window = parts::around(p);
        self.pane = parts::inner(Rect { x: 0., y: 0., ..window });
        self.scroll = self.scroll.min(self.limit());
        window
    }
    fn holds(&self, at: Point) -> bool {
        self.pane.contains(at)
    }
    fn backdrop(&self, v: &View) -> Backdrop {
        parts::pane_backdrop(v)
    }
    fn opened(&mut self, cx: &mut Cx) {
        self.order = Order {
            metric: match cx.part {
                Part::Memory => Metric::Ram,
                Part::Graphics => Metric::Gpu,
                _ => Metric::Cpu,
            },
            ..Default::default()
        };
        self.switch(if cx.part == Part::Startup { Page::Startup } else { Page::Running }, cx);
        parts::appear(cx.stage);
    }
    fn closing(&mut self, cx: &mut Cx) -> Duration {
        self.confirm = None;
        self.pressed = None;
        cx.send(Command::Programs(Wish::Visit(None)));
        parts::vanish(cx.stage)
    }
    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Programs | What::Language => self.sync(cx, false),
            What::Icons => cx.orders.repaint(),
            _ => {}
        }
    }
    fn paint(&mut self, c: &mut Canvas, _: Rect, v: &View) {
        self.draw(c, v);
    }
    fn names(&self, v: &View) -> Vec<Named> {
        let mut names: Vec<_> = self.controls(v.state).into_iter().map(|(_, n)| n).collect();
        for item in &self.layout.items {
            let area = self.at(item.area).overlap(self.body());
            if !area.is_empty() {
                names.push(item.named(area));
            }
        }
        names
    }
    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let at = match pointer {
            Pointer::Leave => {
                self.hover = None;
                self.pressed = None;
                self.over_list = false;
                self.sync(cx, false);
                return;
            }
            Pointer::Wheel(at, amount) => {
                self.over_list = self.body().contains(at);
                self.scroll = (self.scroll - amount * ROW * 1.5).clamp(0., self.limit());
                self.pressed = None;
                self.hover = self.hit(at, cx.state);
                self.icons(cx);
                cx.orders.repaint();
                return;
            }
            Pointer::Move(at) | Pointer::Down(at, ..) | Pointer::Up(at, ..) => at,
        };
        let released = self.over_list && !self.body().contains(at);
        self.over_list = self.body().contains(at);
        if released {
            self.sync(cx, false);
        }
        let hit = self.hit(at, cx.state);
        if hit.is_some() {
            cx.orders.cursor(Cursor::Hand);
        }
        if self.hover != hit {
            self.hover = hit.clone();
            cx.orders.repaint();
        }
        match pointer {
            Pointer::Down(_, Button::Left, count) => {
                self.pressed = hit.clone().filter(|a| count == 1 || !matches!(a, Act::Confirm(_)));
                self.focus = hit;
                self.by_keys = false;
                cx.orders.repaint();
            }
            Pointer::Up(_, Button::Left) => {
                if self.pressed.take() == hit
                    && let Some(action) = hit
                {
                    self.activate(action, cx);
                }
                cx.orders.repaint();
            }
            _ => {}
        }
    }
    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        if key == Key::Escape && self.confirm.is_some() {
            self.activate(Act::Cancel, cx);
            return true;
        }
        self.by_keys = true;
        let mut order = vec![Act::Tab(Page::Running), Act::Tab(Page::Startup)];
        if self.page == Page::Running {
            order.extend(Metric::ALL.map(Act::Column));
        }
        order.extend(self.layout.items.iter().filter_map(|item| item.action.clone()));
        order.extend([Act::Windows, Act::Close]);
        let index = order.iter().position(|a| Some(a) == self.focus.as_ref());
        let last = order.len() - 1;
        let next = match key {
            Key::Tab | Key::Up | Key::Down | Key::Left | Key::Right => {
                if matches!(key, Key::Up | Key::Left) || key == Key::Tab && mods.shift {
                    index.filter(|n| *n > 0).map_or(last, |n| n - 1)
                } else {
                    index.filter(|n| *n < last).map_or(0, |n| n + 1)
                }
            }
            Key::Home => 0,
            Key::End => last - 1,
            Key::PageUp => index.unwrap_or(0).saturating_sub(6),
            Key::PageDown => (index.unwrap_or(0) + 6).min(last - 1),
            Key::Enter | Key::Space => {
                if let Some(n) = index {
                    self.activate(order[n].clone(), cx);
                }
                return true;
            }
            _ => return false,
        };
        self.focus = Some(order[next].clone());
        self.reveal();
        self.icons(cx);
        cx.orders.repaint();
        true
    }
}
