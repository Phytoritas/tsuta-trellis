//! The small map above the layouts. Its numbers follow the monitor list used by the bar.

use super::layout::{FOCUS, PADDING, SMALL, TILE_RADIUS};
use super::{LAYOUTS, Part, Plan, Tidy, plan};
use crate::menu::{Item, Menu};
use crate::panel::*;
use crate::parts;
use crate::state::Command;
use crate::words;
use tsuta_shell::{Monitor, Rect as Pixels, WindowId};
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::layers::Motion;

fn bounds(monitors: &[Monitor]) -> Pixels {
    monitors.iter().fold(monitors[0].area, |area, one| Pixels {
        left: area.left.min(one.area.left),
        top: area.top.min(one.area.top),
        right: area.right.max(one.area.right),
        bottom: area.bottom.max(one.area.bottom),
    })
}

pub fn height(monitors: &[Monitor]) -> f32 {
    if monitors.len() < 2 {
        return 0.0;
    }
    let shortest = monitors.iter().map(|one| one.area.height()).min().unwrap_or(1).max(1);
    let rows = bounds(monitors).height() as f32 / shortest as f32;
    (rows * 32.0).clamp(32.0, 112.0) + 16.0
}

pub fn label(part: Part) -> String {
    match part {
        Part::Monitor(i) if words::is_korean() => format!("모니터 {}", i + 1),
        Part::Monitor(i) => format!("Monitor {}", i + 1),
        _ => words::either("모든 모니터", "All monitors").into(),
    }
}

impl Tidy {
    pub fn current(&self) -> Part {
        if self.all {
            return Part::All;
        }
        Part::Monitor(self.monitors.iter().position(|one| Some(&one.name) == self.selected.as_ref()).unwrap_or(0))
    }

    pub fn map_area(&self, part: Part, plan: &Plan) -> Rect {
        let row = Rect::new(
            plan.pane.x + PADDING + SMALL.x,
            plan.pane.y + PADDING + self.strip.height(),
            plan.pane.w - 2.0 * (PADDING + SMALL.x),
            height(&self.monitors) - 16.0,
        );
        if self.monitors.len() < 2 {
            return Rect::default();
        }
        let all = bounds(&self.monitors);
        let scale = (row.h / all.height().max(1) as f32).min((row.w - 300.0).max(100.0) / all.width().max(1) as f32);
        let Part::Monitor(i) = part else {
            let x = row.x + all.width() as f32 * scale + 6.0;
            return Rect::new(x, row.center().y - 14.0, 104.0, 28.0);
        };
        let Some(one) = self.monitors.get(i) else { return Rect::default() };
        let area = one.area;
        let x = row.x + (area.left - all.left) as f32 * scale;
        let y = row.center().y + ((area.top - all.top) as f32 - all.height() as f32 * 0.5) * scale;
        Rect::new(x, y, area.width() as f32 * scale, area.height() as f32 * scale).inset(2.0, 2.0)
    }

    pub fn paint_monitors(&self, canvas: &mut Canvas, view: &View) {
        if self.monitors.len() < 2 {
            return;
        }
        let (desk, plan) = (view.desk, plan(view));
        let all = self.map_area(Part::All, &plan);
        let current = self.current();
        for part in (0..self.monitors.len()).map(Part::Monitor).chain([Part::All]) {
            let area = self.map_area(part, &plan);
            let chosen = part == current;
            let radius = if part == Part::All { TILE_RADIUS } else { 5.0 };
            let over = self.over == Some(part);
            let fill = if chosen {
                desk.theme.open
            } else if over {
                desk.fill_strong
            } else {
                desk.fill
            };
            canvas.round(area, radius, fill);
            canvas.outline(area, radius, if chosen { 1.5 } else { 1.0 }, if chosen { desk.accent } else { desk.rim });
            if self.focus == Some(part) {
                canvas.outline(area.inset(-2.5, -2.5), radius + 2.5, FOCUS, desk.accent);
            }
            let name = match part {
                Part::Monitor(i) => (i + 1).to_string(),
                _ => label(part),
            };
            let style = if chosen { parts::strong() } else { parts::fact(desk.theme.dark) };
            canvas.text(&name, area, style.aligned(Align::Center), if chosen { desk.accent } else { desk.ink });
        }
        let count = self.windows.len() + self.pinned.len() + self.held.len();
        let count = match (words::is_korean(), count) {
            (true, _) => format!("창 {count}개"),
            (_, 1) => "1 window".to_owned(),
            _ => format!("{count} windows"),
        };
        let name = if self.all { count } else { format!("{}  ·  {count}", label(current)) };
        let x = all.right() + 16.0;
        let line = Rect::new(x, all.y, plan.pane.right() - x - PADDING, all.h);
        canvas.text(&name, line, parts::fact(desk.theme.dark), desk.ink_soft);
    }

    pub fn recall(&mut self, cx: &mut Cx) {
        self.used = self.used_layout(cx.state);
        let layout = LAYOUTS.iter().position(|layout| Some(*layout) == self.used && !self.windows.is_empty());
        self.choose(layout, Motion::AT_ONCE, cx);
    }

    pub fn select(&mut self, part: Part, cx: &mut Cx) {
        if part == self.current() {
            return;
        }
        if let Part::Monitor(i) = part {
            let Some(one) = self.monitors.get(i) else { return };
            self.selected = Some(one.name.clone());
        }
        self.all = part == Part::All;
        self.read(&cx.view);
        self.recall(cx);
        self.renew(cx);
        self.look(cx);
    }

    pub fn order(&self, layout: usize) -> Command {
        if self.monitors.is_empty() {
            Command::Arrange(LAYOUTS[layout])
        } else {
            Command::ArrangeOn(LAYOUTS[layout], self.groups.iter().map(|(one, _)| one.handle).collect())
        }
    }

    pub fn window_at(&self, index: usize, at: Point, plan: &Plan) -> Option<WindowId> {
        if self.monitors.len() < 2 || self.all {
            return None;
        }
        let entry = plan.entry(index);
        self.minis(index, plan)
            .into_iter()
            .rev()
            .find(|mini| mini.area.moved(entry.x, entry.y).contains(at))
            .filter(|mini| self.windows.contains(&mini.window))
            .map(|mini| mini.window)
    }

    /// The same move with the keys, including windows hidden in the small pictures.
    pub fn send_here(&self, i: usize, cx: &mut Cx) {
        if self.all || self.current() == Part::Monitor(i) || self.windows.is_empty() {
            return;
        }
        let Some(one) = self.monitors.get(i) else { return };
        let Some((source, _)) = self.groups.first() else { return };
        let items = self
            .windows
            .iter()
            .map(|window| {
                Item::new(cx.state.title(*window), None, Command::SendTo { window: *window, from: source.handle, to: one.handle })
            })
            .collect();
        cx.orders.from(self.map_area(Part::Monitor(i), &plan(&cx.view)));
        cx.send(Command::Menu(Menu { items }));
    }

    pub fn drop_on(&mut self, window: WindowId, i: usize, cx: &mut Cx) {
        let Some(one) = self.monitors.get(i) else { return };
        let Some((source, _)) = self.groups.first() else { return };
        if one.handle != source.handle && self.windows.contains(&window) {
            cx.send(Command::SendTo { window, from: source.handle, to: one.handle });
            self.look_soon(cx);
        }
    }
}
