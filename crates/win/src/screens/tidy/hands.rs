//! What the hands do with the board. Its parts, the pointer, the wheel, the keys and the places over the screen.

use super::landing::{self, Place, Places};
use super::layout::{ROW_TOUCH, SWITCH};
use super::plan::{COUNT, Part, Plan, pane};
use super::small::shrunk;
use super::{GAP, GLIDES, MIDDLE, SHARES, STEP, Tidy, WIDE, name_of, plan, share_words};
use crate::menu::{Item, Menu};
use crate::panel::*;
use crate::screens::Screen;
use crate::state::{Command, Part as Begin};
use crate::words;
use tsuta_shell::tidy::WIDE_SHARE;
use tsuta_shell::{WindowId, pixels};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

impl Tidy {
    /// Shows the places of the layout that is pointed at, or takes them away.
    pub fn guide(&mut self, anew: bool, cx: &mut Cx) {
        let part = if self.dragging { Some(Part::Share) } else { self.over.or(self.focus) };
        let layout = part.and_then(Part::layout).filter(|layout| {
            let stands = self.chosen == Some(*layout) && part != Some(Part::Share);
            !self.windows.is_empty() && !stands
        });
        let Some(layout) = layout else {
            if self.shown.take().is_some() {
                cx.send(Command::Close(Screen::Landing));
            }
            return;
        };
        if self.shown.replace(layout) == Some(layout) && !anew {
            return;
        }
        let part = |length: i32| length as f32 / cx.scale;
        let mut places: Vec<Place> = Vec::new();
        // Those that stay lie below the places, because the others come to the front.
        let going = self.places(layout).into_iter().map(|(window, place)| (window, place, false));
        for (window, place, held) in going.chain(self.staying().map(|(window, place)| (window, place, true))) {
            let (x, y) = (place.left - self.origin.0, place.top - self.origin.1);
            let area = Rect::new(part(x), part(y), part(place.width()), part(place.height()));
            let zoom = cx
                .state
                .screen_of(window)
                .and_then(|screen| self.monitors.iter().find(|one| one.handle == screen))
                .map_or(self.dpi, |one| one.dpi) as f32
                / 96.0
                / cx.scale;
            match places.iter_mut().find(|known| known.area == area && !held) {
                Some(known) => known.behind += 1,
                None => places.push(Place { window, area, behind: 0, held, zoom }),
            }
        }
        let board = (self.groups.is_empty() || self.groups.iter().any(|(one, _)| one.handle == cx.room.monitor)).then(|| {
            let area = self.area.unwrap_or(cx.view.room.work);
            pane(&cx.view.room, &self.monitors, cx.state.session.desktops.order.len()).moved(-area.x, -area.y)
        });
        let screens = self
            .groups
            .iter()
            .map(|(one, _)| {
                let work = one.work;
                Rect::new(
                    part(work.left - self.origin.0),
                    part(work.top - self.origin.1),
                    part(work.width()),
                    part(work.height()),
                )
            })
            .collect();
        landing::set(Places { area: self.area, screens, places, board, at_once: self.dragging });
        cx.send(Command::Open(Screen::Landing, Begin::Usual));
    }

    fn point(&mut self, over: Option<Part>, cx: &mut Cx) {
        let before = std::mem::replace(&mut self.over, over);
        if before != over {
            self.show_marks([before, over], cx);
            if [before, over].into_iter().any(|one| matches!(one, Some(Part::Monitor(_)))) {
                cx.orders.repaint_area(plan(&cx.view).hint());
            }
            self.guide(false, cx);
        }
    }

    fn focus_on(&mut self, focus: Option<Part>, cx: &mut Cx) {
        if focus.is_some()
            && let Some(over) = self.over.take()
        {
            self.show_marks([Some(over), None], cx);
        }
        let before = std::mem::replace(&mut self.focus, focus);
        if before != focus {
            self.show_marks([before, focus], cx);
            cx.orders.repaint_area(plan(&cx.view).hint());
            self.guide(false, cx);
        }
    }

    /// Paints what looks different when it is pointed at.
    fn show_marks(&self, parts: [Option<Part>; 2], cx: &mut Cx) {
        let undo = self.undo_entry();
        let entry = |part: Part| if part == Part::Undo { undo } else { part.layout() };
        let mut entries = parts.map(|part| part.and_then(entry));
        if entries[0] == entries[1] {
            entries[0] = None;
        }
        entries.into_iter().flatten().for_each(|index| self.draw_entry(index, cx));
        for part in parts.into_iter().flatten().filter(|part| entry(*part).is_none()) {
            let area = self.area_of(part, &plan(&cx.view));
            cx.orders.repaint_area(area.inset(-10.0, -4.0));
        }
    }

    /// Only for parts that lie in the window itself. Those of an entry are given by [Tidy::part_area].
    fn area_of(&self, part: Part, plan: &Plan) -> Rect {
        match part {
            part if part.desktop() => self.strip.area(part, plan),
            Part::Monitor(_) | Part::All => self.map_area(part, plan),
            Part::Pin => {
                let row = plan.touch(0);
                Rect { y: row.y, h: row.h, ..plan.switch(0).inset(-ROW_TOUCH, 0.0) }
            }
            Part::Pins => {
                let row = plan.touch(0);
                Rect { w: row.w - SWITCH.0 - ROW_TOUCH * 2.0, ..row }
            }
            _ => plan.touch(1),
        }
    }

    fn part_area(&self, part: Part, plan: &Plan) -> Rect {
        let within = |index: usize, area: Rect| {
            let entry = plan.entry(index);
            area.moved(entry.x, entry.y)
        };
        match part {
            Part::Layout(index) => plan.entry(index),
            Part::Swap(index) => within(index, plan.chip(false)),
            Part::Share => within(WIDE, self.border(plan).unwrap_or_default()),
            Part::Undo => within(self.undo_entry().unwrap_or(0), plan.chip(true)),
            other => self.area_of(other, plan),
        }
    }

    /// Everything that can be used now, the smaller parts before those they lie on.
    fn parts(&self, plan: &Plan) -> Vec<Part> {
        let mut parts: Vec<Part> = self.strip.parts(plan).collect();
        if self.monitors.len() > 1 {
            parts.extend((0..self.monitors.len()).map(Part::Monitor));
            parts.push(Part::All);
        }
        if !self.windows.is_empty() {
            if self.border(plan).is_some() {
                parts.push(Part::Share);
            }
            if self.undo_entry().is_some() {
                parts.push(Part::Undo);
            }
            if self.swaps() {
                parts.extend((0..MIDDLE).map(Part::Swap));
            }
            parts.extend((0..COUNT).map(Part::Layout));
        }
        if self.pin_target().is_some() {
            parts.push(Part::Pin);
            parts.push(if self.windows.len() + self.pinned.len() > 1 { Part::Pins } else { Part::Pin });
            parts.dedup();
        }
        parts.push(Part::Hide);
        parts
    }

    fn part_at(&self, at: Point, plan: &Plan) -> Option<Part> {
        let single = self.windows.len() + self.pinned.len() == 1;
        let found = self.parts(plan).into_iter().find(|part| self.part_area(*part, plan).contains(at));
        // With one window the whole row is its switch.
        found.or((single && plan.touch(0).contains(at)).then_some(Part::Pin))
    }

    /// The order of the Tab key.
    fn stops(&self, plan: &Plan) -> Vec<Part> {
        let parts = self.parts(plan);
        // The button of a layout comes right after it, and can be seen only while the layout is chosen.
        let swap = self.focus.and_then(Part::layout);
        let of_layout = |index| [Some(Part::Layout(index)), (swap == Some(index)).then_some(Part::Swap(index))];
        let rest = [Part::Undo, Part::Pin, Part::Pins, Part::Hide].map(Some);
        let screens = (0..self.monitors.len()).map(Part::Monitor).chain([Part::All]).map(Some);
        let all = screens.chain((0..COUNT).flat_map(of_layout)).chain(rest);
        all.flatten().filter(|part| parts.contains(part)).chain(self.strip.parts(plan)).collect()
    }

    fn press(&mut self, part: Part, cx: &mut Cx) {
        match part {
            Part::Desktop(_) | Part::MoreDesktops | Part::NewDesktop => self.strip.press(part, cx),
            Part::Monitor(_) | Part::All => self.select(part, cx),
            Part::Layout(layout) => self.arrange(layout, cx),
            Part::Share => self.arrange(WIDE, cx),
            Part::Swap(layout) => self.main_to(!self.main.0, Some(layout), cx),
            Part::Undo => self.take_back(cx),
            Part::Pin => {
                if let Some(window) = self.pin_target() {
                    cx.send(Command::KeepOnTop(window, !self.pinned.contains(&window)));
                }
            }
            Part::Pins => self.show_pins(cx),
            Part::Hide => cx.send(Command::Share(!cx.view.state.tidying.sharing)),
        }
    }

    /// Puts the main window on the other side. When the windows stand in this layout, they go there at once.
    fn main_to(&mut self, right: bool, layout: Option<usize>, cx: &mut Cx) {
        if right == self.main.0 {
            return;
        }
        cx.send(Command::MainRight(right));
        if let Some(layout) = layout.filter(|layout| self.chosen == Some(*layout)) {
            cx.send(self.order(layout));
            self.look_soon(cx);
        }
    }

    pub fn arrange(&mut self, layout: usize, cx: &mut Cx) {
        if self.windows.is_empty() {
            return;
        }
        cx.send(self.order(layout));
        self.choose(Some(layout), GLIDES, cx);
        self.guide(false, cx);
        self.look_soon(cx);
    }

    fn take_back(&mut self, cx: &mut Cx) {
        if cx.view.state.tidying.undo > 0 {
            cx.send(Command::UndoArrange);
            self.choose(None, Motion::new(200, Curve::EVEN), cx);
            self.look_soon(cx);
        }
    }

    /// A list of all windows, with a tick at those that are kept on top.
    fn show_pins(&self, cx: &mut Cx) {
        let state = cx.view.state;
        let item = |window: &WindowId| {
            let on = self.pinned.contains(window);
            let title = state.title(*window);
            // Stronger programs do not let themselves be changed.
            if self.held.contains(window) {
                return Item::note(title);
            }
            Item::new(title, None, Command::KeepOnTop(*window, !on)).ticked(on)
        };
        let items = self.pinned.iter().chain(&self.windows).chain(&self.held).map(item).collect();
        cx.orders.from(self.area_of(Part::Pins, &plan(&cx.view)));
        cx.send(Command::Menu(Menu { items }));
    }

    /// Gives the main window another share. The usual one is easy to find again.
    fn set_share(&mut self, share: f32, cx: &mut Cx) {
        let share = (share.clamp(SHARES.0, SHARES.1) * 100.0).round() / 100.0;
        let share = ((share - WIDE_SHARE).abs() > 0.012).then_some(share);
        if self.main.1 != share {
            self.main.1 = share;
            self.reckon(&cx.view);
            self.draw_entry(WIDE, cx);
            self.show_live(cx);
            self.guide(true, cx);
        }
    }

    fn share_at(&self, at: Point, plan: &Plan) -> f32 {
        let gap = pixels(GAP, self.dpi);
        let area = shrunk(self.work, self.work.inset(gap), plan.small()).moved(plan.entry(WIDE).x, 0.0);
        if self.tall() {
            let y = at.y - plan.entry(WIDE).y;
            return if self.main.0 { area.bottom() - y } else { y - area.y } / area.h;
        }
        let width = if self.main.0 { area.right() - at.x } else { at.x - area.x };
        width / area.w
    }

    fn step(&mut self, by: isize, cx: &mut Cx) {
        let stops = self.stops(&plan(&cx.view));
        let count = stops.len() as isize;
        let known = self.focus.and_then(|focus| stops.iter().position(|part| *part == focus));
        let start = match known {
            Some(place) => (place as isize + by).rem_euclid(count),
            // The first key begins at the layout in use.
            None => {
                self.chosen.and_then(|chosen| stops.iter().position(|part| *part == Part::Layout(chosen))).unwrap_or(0) as isize
            }
        };
        self.focus_on(Some(stops[start as usize]), cx);
    }

    fn start_again(&mut self, cx: &mut Cx) -> bool {
        self.focus = None;
        self.step(0, cx);
        true
    }

    pub fn pointed(&mut self, pointer: Pointer, cx: &mut Cx) {
        let plan = plan(&cx.view);
        match pointer {
            Pointer::Move(at) if self.dragging => {
                cx.orders.cursor(if self.tall() { Cursor::Move } else { Cursor::Sideways });
                self.set_share(self.share_at(at, &plan), cx);
            }
            Pointer::Move(at) => {
                if let Some((window, from, moved)) = self.moving
                    && (moved || (from.x - at.x).hypot(from.y - at.y) >= 5.0)
                {
                    self.moving = Some((window, from, true));
                    cx.orders.cursor(Cursor::Move);
                    let target = self.part_at(at, &plan).filter(|part| matches!(part, Part::Monitor(_)));
                    self.point(target, cx);
                    return;
                }
                let over = self.part_at(at, &plan);
                if over.is_some() && over != self.over {
                    self.focus_on(None, cx);
                }
                self.point(over, cx);
                match over {
                    Some(Part::Share) => cx.orders.cursor(if self.tall() { Cursor::Move } else { Cursor::Sideways }),
                    Some(_) => cx.orders.cursor(Cursor::Hand),
                    None => {}
                }
            }
            Pointer::Down(at, button, _) => {
                let part = self.part_at(at, &plan);
                self.point(part, cx);
                self.pressed = part;
                self.moving = match (button, part) {
                    (Button::Left, Some(Part::Layout(index))) => {
                        self.window_at(index, at, &plan).map(|window| (window, at, false))
                    }
                    _ => None,
                };
                if part == Some(Part::Share) && button == Button::Left {
                    self.dragging = true;
                    self.guide(true, cx);
                }
                self.show_marks([part, None], cx);
            }
            Pointer::Up(at, button) => {
                let pressed = self.pressed.take();
                let part = self.part_at(at, &plan);
                if let Some((window, _, true)) = self.moving.take() {
                    if let (Button::Left, Some(Part::Monitor(i))) = (button, part) {
                        self.drop_on(window, i, cx);
                    }
                } else if std::mem::take(&mut self.dragging) {
                    cx.send(Command::MainShare(self.main.1));
                    self.over = part;
                    self.arrange(WIDE, cx);
                    self.draw_entry(WIDE, cx);
                } else if let Some(part) = part.filter(|part| pressed == Some(*part)) {
                    match (button, part) {
                        (Button::Left, part) => self.press(part, cx),
                        (Button::Right, Part::Pin | Part::Pins) => self.show_pins(cx),
                        (Button::Right, Part::Monitor(i)) => self.send_here(i, cx),
                        _ => {}
                    }
                }
                self.show_marks([pressed, None], cx);
            }
            Pointer::Wheel(at, notches) => {
                let wide = self.part_at(at, &plan).and_then(Part::layout) == Some(WIDE);
                if wide && self.border(&plan).is_some() {
                    self.set_share(self.share() + notches * STEP, cx);
                    cx.send(Command::MainShare(self.main.1));
                }
            }
            Pointer::Leave => {
                if std::mem::take(&mut self.dragging) {
                    // Something else took the pointer, so nothing was decided.
                    self.main.1 = cx.state.tidying.main_share;
                    self.reckon(&cx.view);
                    self.draw_entry(WIDE, cx);
                    self.show_live(cx);
                }
                self.moving = None;
                self.pressed = None;
                self.point(None, cx);
            }
        }
    }

    pub fn typed(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let layout = self.focus.and_then(Part::layout).filter(|_| !self.windows.is_empty());
        match key {
            Key::Letter('Z') if mods.ctrl => self.take_back(cx),
            // Nothing is pasted here.
            Key::Letter(_) => {}
            Key::Up | Key::Down if mods.ctrl && self.tall() => self.main_to(key == Key::Down, layout, cx),
            Key::Left | Key::Right if mods.ctrl => self.main_to(key == Key::Right, layout, cx),
            Key::Left | Key::Right | Key::Up | Key::Down
                if mods.shift && layout == Some(WIDE) && (self.tall() || matches!(key, Key::Left | Key::Right)) =>
            {
                let grows = matches!(key, Key::Right | Key::Down) != self.main.0;
                self.set_share(self.share() + if grows { STEP } else { -STEP }, cx);
                cx.send(Command::MainShare(self.main.1));
                self.guide(true, cx);
            }
            Key::Tab => self.step(if mods.shift { -1 } else { 1 }, cx),
            Key::Right => self.step(1, cx),
            Key::Left => self.step(-1, cx),
            Key::Down | Key::Up => {
                let next = match (self.focus, key) {
                    (Some(Part::Layout(_) | Part::Swap(_)), Key::Up) if self.monitors.len() > 1 => self.current(),
                    (Some(Part::Monitor(_) | Part::All), Key::Down) if !self.windows.is_empty() => {
                        Part::Layout(self.chosen.unwrap_or(0))
                    }
                    (Some(Part::Pin | Part::Pins), Key::Down) => Part::Hide,
                    (Some(Part::Hide), Key::Up) if self.pin_target().is_some() => Part::Pin,
                    (None, _) => return self.start_again(cx),
                    _ => return true,
                };
                self.focus_on(Some(next), cx);
            }
            Key::Enter | Key::Space => {
                let Some(part) = self.focus else { return false };
                if mods.shift
                    && let Part::Monitor(i) = part
                {
                    self.send_here(i, cx);
                } else {
                    self.press(part, cx);
                }
            }
            _ => return false,
        }
        true
    }

    pub fn named(&self, view: &View) -> Vec<Named> {
        let plan = plan(view);
        let state = view.state;
        let mut parts = self.parts(&plan);
        // The same place has one name, so the whole row stands for its switch.
        parts.dedup();
        let name = |part: Part| {
            let (name, role) = match part {
                Part::Desktop(_) | Part::MoreDesktops | Part::NewDesktop => self.strip.named(part),
                Part::Monitor(_) | Part::All => (super::monitors::label(part), Role::Entry(part == self.current())),
                Part::Layout(layout) => (name_of(layout).to_owned(), Role::Entry(self.chosen == Some(layout))),
                Part::Swap(layout) => {
                    let words = words::either("주 창을 다른 쪽으로", "Main window to the other side");
                    (format!("{}, {words}", name_of(layout)), Role::Button)
                }
                Part::Share => {
                    let part = (self.share() - SHARES.0) / (SHARES.1 - SHARES.0);
                    (share_words(self.share()), Role::Slider(part))
                }
                Part::Undo => (words::either("창 배치 되돌리기", "Take the window layout back").to_owned(), Role::Button),
                Part::Pin => {
                    let window = self.pin_target().unwrap_or_default();
                    let words = words::either("위에 고정", "on top");
                    (format!("{} {words}", state.title(window)), Role::Switch(self.pinned.contains(&window)))
                }
                Part::Pins => (words::either("위에 고정할 창 고르기", "Choose windows to keep on top").to_owned(), Role::Button),
                Part::Hide => (words::share().to_owned(), Role::Switch(state.tidying.sharing)),
            };
            Named { area: self.part_area(part, &plan), name, role }
        };
        parts.into_iter().map(name).collect()
    }
}
