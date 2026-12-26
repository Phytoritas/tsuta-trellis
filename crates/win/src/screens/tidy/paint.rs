//! How the board looks. The entries have layers of their own, everything else is painted into the window.

use super::layout::*;
use super::plan::{COUNT, Part};
use super::small::{self, word_for};
use super::{MIDDLE, Tidy, WALL, WIDE, name_of, plan, share_words};
use crate::panel::*;
use crate::parts::{self, touch};
use crate::words;
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::geometry::Rect;
use tsuta_ui::icons::Icon;

impl Tidy {
    pub fn paint_pane(&self, canvas: &mut Canvas, view: &View) {
        let (desk, plan) = (view.desk, plan(view));
        parts::floating(canvas, view);
        self.paint_desktops(canvas, view);
        self.paint_monitors(canvas, view);
        canvas.fill(plan.rule(), desk.line);
        if self.windows.is_empty() {
            let (first, last) = (plan.entry(0), plan.entry(COUNT - 1));
            let name = plan.name().moved(0.0, first.y);
            let line = Rect { x: first.x, w: last.right() - first.x, ..name };
            let words = match self.held.is_empty() && self.pinned.is_empty() {
                true => words::either("열린 창이 없어요", "There are no open windows"),
                false => words::either("옮길 창이 없어요", "There are no windows to move"),
            };
            canvas.text(words, line, parts::fact(desk.theme.dark).aligned(Align::Center), desk.ink_soft);
        }
        self.paint_row(canvas, 0, view);
        self.paint_row(canvas, 1, view);
        let hint = plan.hint();
        let width = hint.w - if self.strip.height() == 0.0 { 32.0 } else { 0.0 };
        canvas.text(&self.hint(), Rect { w: width, ..hint }, parts::small(desk.theme.dark), desk.ink_faint);
    }

    /// What the keys do now.
    fn hint(&self) -> String {
        let mut words = Vec::new();
        if self.monitors.len() > 1 && !self.windows.is_empty() && !self.all {
            let moving = matches!(self.focus.or(self.over), Some(part @ Part::Monitor(_)) if part != self.current());
            let hint = if moving {
                words::either("Shift Enter로 이 모니터에 옮길 창 고르기", "Shift Enter to choose a window to move here")
            } else {
                words::either("창을 다른 모니터로 끌어 옮기기", "Drag a window to another monitor")
            };
            words.push(hint.to_owned());
        }
        let chosen = self.focus.and_then(Part::layout);
        if chosen.is_some_and(|layout| layout != MIDDLE) && self.swaps() {
            words.push(
                if self.tall() {
                    words::either("Ctrl ↑ ↓ 주 창 위아래 바꾸기", "Ctrl ↑ ↓ move the main window")
                } else {
                    words::either("Ctrl ← → 주 창 좌우 바꾸기", "Ctrl ← → side of the main window")
                }
                .into(),
            );
            if chosen == Some(WIDE) {
                words.push(
                    if self.tall() {
                        words::either("Shift ↑ ↓ 주 창 크기", "Shift ↑ ↓ its size")
                    } else {
                        words::either("Shift ← → 주 창 크기", "Shift ← → its size")
                    }
                    .into(),
                );
            }
        } else if !self.windows.is_empty() {
            words.push(words::either("숫자 1–4로 바로 정리", "Press 1–4 to arrange").into());
        }
        if self.undo > 0 {
            words.push(words::either("Ctrl Z 되돌리기", "Ctrl Z to undo").into());
        }
        words.push(words::either("Esc 닫기", "Esc to close").into());
        words.join(" · ")
    }

    pub fn paint_entry(&self, canvas: &mut Canvas, index: usize, view: &View) {
        let (desk, plan) = (view.desk, plan(view));
        let small = plan.small();
        let chosen = self.chosen == Some(index);
        let part = if self.dragging { Some(Part::Share) } else { self.over };
        let over = part.and_then(Part::layout) == Some(index);
        let focused = self.focus.filter(|focus| focus.layout() == Some(index));
        let (w, h) = plan.tile();
        let tile = Rect::new(0.0, 0.0, w, h);
        let pressed = over && self.pressed == Some(Part::Layout(index));
        touch(canvas, tile, TILE_RADIUS, over && !chosen, pressed && !chosen, view);
        if focused == Some(Part::Layout(index)) {
            canvas.outline(tile, TILE_RADIUS, FOCUS, desk.accent);
        }
        let line = if chosen { (SMALL_RIM.1, desk.accent) } else { (SMALL_RIM.0, desk.rim) };
        let desktop = if self.tall() && self.monitors.len() > 1 {
            small::shrunk(self.work, self.work, small).inset(-EDGE.0, -EDGE.1)
        } else {
            small
        };
        WALL.with(|wall| small::paint_desktop(canvas, desktop, wall.borrow().as_ref().map(|wall| &wall.picture), desk));
        canvas.outline(desktop.inset(-line.0, -line.0), SMALL_RADIUS + line.0, line.0, line.1);
        for mini in self.minis(index, &plan) {
            small::paint_window(canvas, view.state, &mini, desk);
        }
        if self.windows.is_empty() {
            return;
        }
        let swaps = index != MIDDLE && self.swaps() && !self.dragging && (over || focused.is_some());
        let undoes = self.undo_entry() == Some(index);
        let style = if chosen { Style { weight: Weight::Bold, ..parts::fact(false) } } else { parts::fact(desk.theme.dark) };
        let ink = if chosen || over { desk.ink } else { desk.ink_soft };
        let share = if part == Some(Part::Share) && index == WIDE { Some(share_words(self.share())) } else { None };
        // The name gives way to the buttons beside it.
        let beside = if swaps || undoes { CHIP + 2.0 } else { 0.0 };
        let name = plan.name().inset(beside, 0.0);
        canvas.text(share.as_deref().unwrap_or(name_of(index)), name, style.aligned(Align::Center), ink);
        let mut chip = |right: bool, own: Part, paint: &dyn Fn(&mut Canvas, Rect)| {
            let area = plan.chip(right);
            canvas.round(area, CHIP_RADIUS, if self.over == Some(own) { desk.fill_strong } else { desk.fill });
            if self.focus == Some(own) {
                canvas.outline(area.inset(-1.0, -1.0), CHIP_RADIUS + 1.0, FOCUS, desk.accent);
            }
            paint(canvas, area);
        };
        if swaps {
            chip(false, Part::Swap(index), &|canvas, area| {
                let side = |part: f32| area.centered(CHIP_SIGN, CHIP_SIGN).moved(CHIP_SIGN * part, 0.0);
                parts::sign(canvas, Icon::Left, side(-0.243), desk.ink);
                parts::sign(canvas, Icon::Right, side(0.243), desk.ink);
            });
        }
        if undoes {
            chip(true, Part::Undo, &|canvas, area| {
                parts::sign(canvas, Icon::Undo, area.centered(CHIP_SIGN, CHIP_SIGN), desk.ink)
            });
        }
    }

    fn paint_row(&self, canvas: &mut Canvas, index: usize, view: &View) {
        let (desk, plan) = (view.desk, plan(view));
        let (row, switch, ground) = (plan.row(index), plan.switch(index), plan.touch(index));
        let mine = |part: Option<Part>| match index {
            0 => matches!(part, Some(Part::Pin | Part::Pins)),
            _ => part == Some(Part::Hide),
        };
        touch(canvas, ground, TILE_RADIUS, mine(self.over), mine(self.pressed) && mine(self.over), view);
        let ring = match self.focus {
            Some(Part::Pin) if index == 0 => Some((switch.inset(-3.0, -3.0), switch.h / 2.0 + 3.0)),
            Some(Part::Pins) if index == 0 => Some((Rect { w: switch.x - ground.x - 5.0, ..ground }, TILE_RADIUS)),
            Some(Part::Hide) if index == 1 => Some((ground, TILE_RADIUS)),
            _ => None,
        };
        if let Some((area, radius)) = ring {
            canvas.outline(area, radius, FOCUS, desk.accent);
        }
        let style = parts::body(desk.theme.dark);
        let target = self.pin_target();
        let ink = if index == 0 && target.is_none() { desk.ink_faint } else { desk.ink };
        let icon = if index == 0 { Icon::Pin } else { Icon::Computer };
        parts::sign(canvas, icon, Rect::new(row.x, row.center().y - SIGN / 2.0, SIGN, SIGN), ink);
        let words = row.x + SIGN + SIGN_SPACE;
        let line = Rect::new(words, row.y, switch.x - words - WORDS_SPACE, row.h);
        if index == 0 {
            let end = words::either("위에 고정", "on top");
            let name = target.map_or(words::either("창", "Window"), |window| word_for(view.state, window));
            let more = self.over == Some(Part::Pins) || self.focus == Some(Part::Pins);
            // The name gives way, so that the rest can always be read.
            let (space, sign) = (canvas.width(" ", style).max(3.3), if more { MORE_SIGN + 1.0 } else { 0.0 });
            let rest = canvas.width(end, style);
            let width = (canvas.width(name, style) + 0.5).min(line.w - rest - space - sign);
            canvas.text(name, Rect { w: width, ..line }, style, ink);
            let after = Rect { x: line.x + width + space, w: rest + 1.0, ..line };
            canvas.text(end, after, style, ink);
            if more {
                let sign = Rect::new(after.right() + 1.0, row.center().y - MORE_SIGN / 2.0, MORE_SIGN, MORE_SIGN);
                parts::sign(canvas, Icon::Down, sign, desk.ink_soft);
            }
        } else {
            let full = words::share();
            let short = words::either("화면 공유 모드", "Sharing mode");
            let name = if canvas.width(full, style) > line.w { short } else { full };
            canvas.text(name, line, style, ink);
        }
        canvas.round(switch, switch.h / 2.0, desk.fill_strong);
        canvas.outline(switch, switch.h / 2.0, 1.0, desk.line);
    }
}
