//! How the board looks. The entries have layers of their own, everything else is painted into the window.

use super::layout::*;
use super::plan::{COUNT, Part};
use super::small::{self, word_for};
use super::{MIDDLE, Tidy, WALL, WIDE, name_of, plan, share_words};
use crate::panel::*;
use crate::parts::{self, touch};
use crate::words;
use tsuta_ui::canvas::{Align, Canvas, Shade, Style, Weight};
use tsuta_ui::geometry::{Color, Rect};
use tsuta_ui::icons::Icon;

impl Tidy {
    pub fn paint_pane(&self, canvas: &mut Canvas, view: &View) {
        let (desk, plan) = (view.desk, plan(view));
        let (down, blur, strength) = SHADOW;
        let down = if view.room.at_bottom { -down } else { down };
        let shade = Shade { down, blur, grow: 0.0, color: Color::rgb(0x00120E).alpha(strength) };
        canvas.shade(plan.body(), CORNER, shade);
        canvas.shade(plan.tongue().inset(TONGUE_HALF.1 - TONGUE_HALF.0 - 6.0, 0.0), TONGUE / 2.0, shade);
        if let Some(shape) = canvas.shape_of(&plan.outline()) {
            canvas.within(view.area, &shape, |canvas| canvas.pane_ground(plan.ground(), 0.0, desk, view.state.ground));
            let line = if desk.theme.dark { desk.edge } else { desk.rim };
            canvas.clipped(plan.lined(), |canvas| canvas.outline_shape(&shape, RIM, line));
        }
        canvas.fill(plan.rule(), desk.line);
        if self.windows.is_empty() {
            let (first, last) = (plan.entry(0), plan.entry(COUNT - 1));
            let name = plan.name().moved(0.0, first.y);
            let line = Rect { x: first.x, w: last.right() - first.x, ..name };
            let words = match self.held.is_empty() && self.pinned.is_empty() {
                true => words::either("열린 창이 없어요", "There are no open windows"),
                false => words::either("옮길 창이 없어요", "There are no windows to move"),
            };
            canvas.text(words, line, NAME.aligned(Align::Center), desk.ink_soft);
        }
        self.paint_row(canvas, 0, view);
        self.paint_row(canvas, 1, view);
        self.paint_tongue(canvas, view);
    }

    pub fn paint_entry(&self, canvas: &mut Canvas, index: usize, view: &View) {
        let (desk, plan) = (view.desk, plan(view));
        let small = plan.small();
        let chosen = self.chosen == Some(index);
        let part = if self.dragging { Some(Part::Share) } else { self.over };
        let over = part.and_then(Part::layout) == Some(index);
        let focused = self.focus.filter(|focus| focus.layout() == Some(index));
        if focused == Some(Part::Layout(index)) {
            let (w, h) = plan.tile();
            canvas.outline(Rect::new(1.0, 1.0, w - 2.0, h - 2.0), BAND_RADIUS - 1.0, FOCUS, desk.accent);
        }
        let line = if chosen { (SMALL_RIM.1, desk.accent) } else { (SMALL_RIM.0, desk.rim) };
        WALL.with(|wall| small::paint_desktop(canvas, small, wall.borrow().as_ref().map(|wall| &wall.picture), desk));
        canvas.outline(small.inset(-line.0, -line.0), SMALL_RADIUS + line.0, line.0, line.1);
        for mini in self.minis(index, &plan) {
            small::paint_window(canvas, view.state, &mini, desk);
        }
        if self.windows.is_empty() {
            return;
        }
        let name = plan.name();
        let weight = if chosen { Weight::Bold } else { Weight::Semibold };
        let mut style = Style { weight, ..NAME }.aligned(Align::Center);
        if name.w < 120.0 {
            style.size = NAME_NARROW;
        }
        let ink = if chosen || over { desk.ink } else { desk.ink_soft };
        let share = if part == Some(Part::Share) && index == WIDE { Some(share_words(self.share())) } else { None };
        canvas.text(share.as_deref().unwrap_or(name_of(index)), name, style, ink);
        let mut chip = |right: bool, own: Part, paint: &dyn Fn(&mut Canvas, Rect)| {
            let area = plan.chip(right);
            let ground = if self.over == Some(own) { desk.fill_strong } else { desk.fill };
            canvas.round(area, CHIP_RADIUS, ground);
            if self.focus == Some(own) {
                canvas.outline(area.inset(-1.0, -1.0), CHIP_RADIUS + 1.0, FOCUS, desk.accent);
            }
            paint(canvas, area);
        };
        let swaps = index != MIDDLE && self.windows.len() > 1 && !self.dragging;
        if swaps && (over || focused.is_some()) {
            chip(false, Part::Swap(index), &|canvas, area| {
                let size = CHIP_SIGN - 1.0;
                let side = |part: f32| area.centered(size, size).moved(size * part, 0.0);
                parts::sign(canvas, Icon::Left, side(-0.243), desk.ink);
                parts::sign(canvas, Icon::Right, side(0.243), desk.ink);
            });
        }
        if self.undo_entry() == Some(index) {
            chip(true, Part::Undo, &|canvas, area| {
                parts::sign(canvas, Icon::Undo, area.centered(CHIP_SIGN, CHIP_SIGN), desk.ink)
            });
        }
    }

    fn paint_row(&self, canvas: &mut Canvas, index: usize, view: &View) {
        let (desk, plan) = (view.desk, plan(view));
        let (row, switch) = (plan.row(index), plan.switch(index));
        let mine = |part: Option<Part>| match index {
            0 => matches!(part, Some(Part::Pin | Part::Pins)),
            _ => part == Some(Part::Hide),
        };
        let ground = row.inset(-ROW_TOUCH.0, ROW_TOUCH.1);
        touch(canvas, ground, ROW_CORNER, mine(self.over), mine(self.pressed) && mine(self.over), view);
        let ring = match self.focus {
            Some(Part::Pin) if index == 0 => Some((switch.inset(-3.0, -3.0), switch.h / 2.0 + 3.0)),
            Some(Part::Pins) if index == 0 => Some((Rect { w: switch.x - ground.x - 6.0, ..ground }, ROW_CORNER)),
            Some(Part::Hide) if index == 1 => Some((ground, ROW_CORNER)),
            _ => None,
        };
        if let Some((area, radius)) = ring {
            canvas.outline(area, radius, FOCUS, desk.accent);
        }
        let target = self.pin_target();
        let ink = if index == 0 && target.is_none() { desk.ink_faint } else { desk.ink };
        let icon = if index == 0 { Icon::Pin } else { Icon::Computer };
        parts::sign(canvas, icon, Rect::new(row.x, row.center().y - SIGN / 2.0, SIGN, SIGN), ink);
        let words = row.x + SIGN + SIGN_SPACE;
        let line = Rect::new(words, row.y, switch.x - words - 8.0, row.h);
        if index == 0 {
            let end = words::either("위에 고정", "on top");
            let name = target.map_or(words::either("창", "Window"), |window| word_for(view.state, window));
            let more = self.over.is_some_and(|part| part == Part::Pins) || self.focus == Some(Part::Pins);
            // The name gives way, so that the rest can always be read.
            let (space, sign) = (canvas.width(" ", NAME).max(3.6), if more { TONGUE_SIGN + 2.0 } else { 0.0 });
            let rest = canvas.width(end, NAME);
            let width = (canvas.width(name, NAME) + 0.5).min(line.w - rest - space - sign);
            canvas.text(name, Rect { w: width, ..line }, NAME, ink);
            let after = Rect { x: line.x + width + space, w: rest + 1.0, ..line };
            canvas.text(end, after, NAME, ink);
            if more {
                parts::sign(
                    canvas,
                    Icon::Down,
                    Rect::new(after.right() + 2.0, row.center().y - 6.0, TONGUE_SIGN, TONGUE_SIGN),
                    desk.ink_soft,
                );
            }
        } else {
            let full = words::share();
            let short = words::either("화면 공유 모드", "Sharing mode");
            let name = if canvas.width(full, NAME) > line.w { short } else { full };
            canvas.text(name, line, NAME, ink);
        }
        canvas.round(switch, switch.h / 2.0, desk.fill_strong);
        canvas.outline(switch, switch.h / 2.0, 1.0, desk.line);
    }

    fn paint_tongue(&self, canvas: &mut Canvas, view: &View) {
        let (desk, area) = (view.desk, plan(view).tongue());
        let mut name = words::either("창 정리", "Tidy windows").to_owned();
        if let Some(number) = self.other_monitor {
            name = format!("{} {number}", words::either("창 정리 · 화면", "Tidy · Screen"));
        }
        let ink = if self.over == Some(Part::Fold) { desk.accent } else { desk.ink };
        let width = canvas.width(&name, TONGUE_NAME);
        let left = area.center().x - (width + 8.0 + TONGUE_SIGN) / 2.0;
        canvas.text(&name, Rect::new(left, area.y, width + 1.0, area.h), TONGUE_NAME, ink);
        let sign = Rect::new(left + width + 8.0, area.center().y - TONGUE_SIGN / 2.0, TONGUE_SIGN, TONGUE_SIGN);
        parts::sign(canvas, if view.room.at_bottom { Icon::Down } else { Icon::Up }, sign, ink);
        if self.focus == Some(Part::Fold) {
            canvas.outline(
                Rect::new(left - 8.0, area.y + 1.0, width + TONGUE_SIGN + 24.0, area.h - 3.0),
                7.0,
                FOCUS,
                desk.accent,
            );
        }
    }
}
