//! The way through the sheet with the keys alone. In the rail and the columns the choice follows the arrows at once,
//! as in Trellis. Everything else is reached in the direction of the arrow.

use super::Sheet;
use super::places::{self, Line, Section, Spot, Way, Zone};
use crate::panel::{Cx, Key, Mods};
use std::time::Duration;
use tsuta_ui::text_field::TextField;

/// The columns from left to right, as Tab goes through them.
const COLUMNS: [Zone; 5] = [Zone::Rail, Zone::Branches, Zone::List, Zone::Details, Zone::Foot];
const GLANCE: [Zone; 7] = [Zone::Rail, Zone::Song, Zone::Voices, Zone::Clips, Zone::Notes, Zone::Month, Zone::Plans];

impl Sheet {
    pub(super) fn answer(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        if mods.ctrl && !mods.alt {
            if key == Key::Letter('D') && !mods.shift {
                let clip = match self.focus.as_ref().map(Spot::row) {
                    Some(Spot::Clip(id)) => Some(id),
                    _ if self.section == Section::Clips => self.chosen(),
                    _ => None,
                };
                if let Some(id) = clip {
                    cx.send(crate::state::Command::AddClip(id));
                    return true;
                }
            }
            let section = match key {
                Key::Letter(digit @ '1'..='7') => Section::ALL[digit as usize - '1' as usize],
                _ => return false,
            };
            if section != self.section {
                self.open(section, cx);
                self.focus = None;
                self.by_keys = false;
            }
            return true;
        }
        if mods.alt {
            return false;
        }
        if let Some(line) = self.writing() {
            return self.answer_in(line, key, mods, cx);
        }
        match key {
            Key::Tab => self.tab(mods.shift, cx),
            Key::Up => self.walk(Way::Up, cx),
            Key::Down => self.walk(Way::Down, cx),
            Key::Left | Key::Right => {
                let (way, step) = if key == Key::Left { (Way::Left, -1.0) } else { (Way::Right, 1.0) };
                match self.focus.clone().filter(Spot::is_slider) {
                    Some(slider) => self.nudge(&slider, step, cx),
                    None => self.walk(way, cx),
                }
            }
            Key::Enter => self.enter(cx),
            Key::Space => match self.focus.clone() {
                Some(Spot::Entry(id)) if self.section == Section::Notes && !self.memos() => self.press(&Spot::Tick(id), cx),
                Some(Spot::Rail(_) | Spot::Branch(_) | Spot::Entry(_)) | None => {}
                Some(spot) => self.press(&spot, cx),
            },
            Key::Delete => return self.remove(cx),
            Key::Backspace => self.back(cx),
            Key::Escape if self.editing => self.go_to_choice(cx),
            // Whoever came straight here from the bar leaves with one press.
            Key::Escape if ![Section::Glance, super::section_for(cx.view.part)].contains(&self.section) => {
                self.open(Section::Glance, cx);
                self.focus = None;
            }
            Key::PageUp | Key::PageDown => {
                let step = if key == Key::PageUp { -1 } else { 1 };
                match self.section {
                    Section::Glance => self.turn_month(step, cx),
                    Section::Plans if self.zone() == Some(Zone::Branches) => self.turn_month(step, cx),
                    _ => self.step_entry(step * (self.list.room.h / self.row_high()).max(1.0) as i64, cx),
                }
            }
            Key::Home if self.section == Section::Glance => self.pick_today(cx),
            Key::Home => self.step_entry(i64::MIN, cx),
            Key::End => self.step_entry(i64::MAX, cx),
            _ => return false,
        }
        true
    }

    /// Keys while something is written.
    fn answer_in(&mut self, line: Line, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        match key {
            Key::Enter => match line {
                Line::NewTodo => self.add_todo(cx),
                Line::NewPlan => self.add_plan(cx),
                _ if self.section == Section::Notes => self.save_note(cx),
                _ => {
                    if let Some(id) = self.chosen() {
                        self.keep_plan(id, cx);
                    }
                }
            },
            Key::Escape => match line {
                Line::NewTodo | Line::NewPlan if !self.line(line).text().is_empty() => {
                    *self.line(line) = TextField::default();
                    self.repaint(Zone::List, cx);
                }
                Line::NewTodo | Line::NewPlan if self.section == super::section_for(cx.view.part) => return false,
                _ => self.go_to_choice(cx),
            },
            Key::Tab | Key::Up | Key::Down if self.fields().contains(&line) => {
                let fields = self.fields();
                let back = key == Key::Up || key == Key::Tab && mods.shift;
                let next = fields
                    .iter()
                    .position(|known| *known == line)
                    .and_then(|index| index.checked_add_signed(if back { -1 } else { 1 }))
                    .and_then(|index| fields.get(index));
                if let Some(next) = next {
                    self.write_in(*next, cx);
                } else if key == Key::Tab {
                    self.tab(back, cx);
                } else if back {
                    self.keep_todo(cx);
                    self.go_to_choice(cx);
                }
            }
            Key::Tab if line == Line::NewPlan && !mods.shift && self.area_of(&Spot::Destination).is_some() => {
                self.go_to(Spot::Destination, cx);
            }
            Key::Tab => self.tab(mods.shift, cx),
            Key::Down if matches!(line, Line::NewTodo | Line::NewPlan) => self.go_to_choice(cx),
            _ => return false,
        }
        true
    }

    /// The part the keys are in. Without a place of their own they are in the list.
    fn zone(&self) -> Option<Zone> {
        self.focus.as_ref().and_then(|spot| self.place_of(spot)).map(|place| place.zone)
    }

    /// Lets the keys be at a place and marks it.
    pub(super) fn go_to(&mut self, spot: Spot, cx: &mut Cx) {
        if let Spot::Line(line) = spot {
            return self.write_in(line, cx);
        }
        let before = self.zone();
        if self.writing().is_some() {
            self.keep_todo(cx);
        }
        let was_writing = self.writing().is_some();
        (self.focus, self.by_keys) = (Some(spot.clone()), true);
        if was_writing {
            // The buttons are others while something is written.
            self.lay(cx.canvas, &cx.view);
            self.repaint(Zone::Details, cx);
        }
        if let (Spot::Voice(_) | Spot::VoiceMute(_), Some(area)) = (&spot, self.area_of(&spot))
            && self.voices.show(area.y + self.voices.at, area.bottom() + self.voices.at)
        {
            cx.wake_in(Duration::ZERO);
        }
        let after = self.zone();
        for zone in [before.filter(|_| before != after), after].into_iter().flatten() {
            self.repaint(zone, cx);
        }
    }

    /// Goes to the chosen entry, or to what there is instead.
    pub(super) fn go_to_choice(&mut self, cx: &mut Cx) {
        if self.editing {
            self.drop_lines();
            self.focus = None;
            self.load_lines(&cx.view);
            self.lay(cx.canvas, &cx.view);
        }
        self.repaint(Zone::Details, cx);
        let spot = self.chosen().map(Spot::Entry).or_else(|| self.first_of(Zone::List)).unwrap_or(Spot::Branch(self.branch()));
        match spot {
            Spot::Line(_) => {
                self.go_to(Spot::Branch(self.branch()), cx);
            }
            spot => self.go_to(spot, cx),
        }
    }

    /// Begins writing in a line.
    pub(super) fn write_in(&mut self, line: Line, cx: &mut Cx) {
        let before = self.zone();
        (self.focus, self.by_keys) = (Some(Spot::Line(line)), false);
        if line == Line::Todo {
            self.editing = true;
            self.load_lines(&cx.view);
        }
        self.lay(cx.canvas, &cx.view);
        // Shown::pointer places the caret before the next paint.
        if self.fields().contains(&line)
            && let Some(area) = self.area_of(&Spot::Line(line))
        {
            let field = self.line(line);
            field.area = area.inset(11.0, 0.0);
            field.stops = cx.canvas.stops_of(field.text(), super::pen::body(&cx.view));
        }
        for zone in [before, self.zone(), Some(Zone::Details)].into_iter().flatten() {
            self.repaint(zone, cx);
        }
    }

    /// The place a part begins with.
    pub(super) fn first_of(&self, zone: Zone) -> Option<Spot> {
        let mine =
            || self.places.iter().filter(move |place| place.zone == zone && !place.seen.is_empty()).map(|place| &place.spot);
        let liked = |spot: &&Spot| match zone {
            Zone::Song | Zone::Foot => matches!(spot, Spot::Play),
            Zone::Voices => matches!(spot, Spot::Volume),
            Zone::Clips => matches!(spot, Spot::Clip(_)),
            Zone::Notes => matches!(spot, Spot::Todo(_)),
            Zone::Month => matches!(spot, Spot::Day(date) if Some(*date) == self.picked.or(self.today)),
            Zone::Plans => matches!(spot, Spot::Plan(_)),
            Zone::Rail => **spot == Spot::Rail(self.section),
            Zone::Branches => **spot == Spot::Branch(self.branch()),
            Zone::List => matches!(spot, Spot::Entry(id) if Some(*id) == self.chosen()),
            Zone::Details => matches!(spot, Spot::Deed(_)),
        };
        mine().find(liked).or_else(|| mine().next()).cloned()
    }

    /// Goes to the next part, around at the ends.
    fn tab(&mut self, back: bool, cx: &mut Cx) {
        if self.section == Section::Plans {
            match &self.focus {
                Some(Spot::Branch(_)) if !back && self.area_of(&Spot::Calendars).is_some() => {
                    return self.go_to(Spot::Calendars, cx);
                }
                Some(Spot::Calendars) if back => return self.go_to(Spot::Branch(self.branch()), cx),
                Some(Spot::Destination) if back => return self.write_in(Line::NewPlan, cx),
                _ => {}
            }
        }
        let zones: &[Zone] = if self.section == Section::Glance { &GLANCE } else { &COLUMNS };
        let usual = if self.section == Section::Glance { None } else { Some(Zone::List) };
        let here = self.zone().or(usual).and_then(|here| zones.iter().position(|zone| *zone == here));
        let count = zones.len();
        let start = here.unwrap_or(if back { 0 } else { count - 1 });
        for step in 1..=count {
            let zone = zones[if back { start + count - step } else { start + step } % count];
            if let Some(spot) = self.first_of(zone) {
                return self.go_to(spot, cx);
            }
        }
    }

    fn walk(&mut self, way: Way, cx: &mut Cx) {
        let zone = self.zone();
        let is_column = |spot: &Option<Spot>| matches!(spot, Some(Spot::Rail(_) | Spot::Branch(_) | Spot::Entry(_)));
        let step = match way {
            Way::Up => -1,
            Way::Down => 1,
            _ => 0,
        };
        if self.focus.is_none() && self.section == Section::Glance {
            // Nothing was chosen yet, so the way begins in the rail.
            return match way {
                Way::Up | Way::Down => self.step_rail(step, cx),
                _ => self.enter_glance(cx),
            };
        }
        if self.focus.is_none() && step != 0 && !self.entries.is_empty() {
            return self.step_entry(step, cx);
        }
        if step != 0 && is_column(&self.focus) {
            return match zone {
                Some(Zone::Rail) => self.step_rail(step, cx),
                Some(Zone::Branches) => self.step_branch(step, cx),
                _ => self.step_entry(step, cx),
            };
        }
        let from = self.focus.as_ref().and_then(|spot| self.place_of(spot)).cloned();
        let here = zone.unwrap_or(Zone::List);
        // Buttons side by side come before the next column.
        if let Some(from) = &from {
            let inside =
                self.places.iter().filter(|place| place.zone == here && place.spot != from.spot && !place.seen.is_empty());
            let usual = !is_column(&self.focus);
            if let Some(next) = places::next(inside, from.area, way).filter(|_| usual).map(|place| place.spot.clone()) {
                return match next {
                    Spot::Branch(_) => self.go_to(Spot::Branch(self.branch()), cx),
                    Spot::Entry(_) | Spot::Tick(_) => self.go_to_choice(cx),
                    next => self.go_to(next, cx),
                };
            }
        }
        if self.section == Section::Glance {
            if zone == Some(Zone::Rail) {
                if way == Way::Right {
                    self.enter_glance(cx);
                }
                return;
            }
            let Some(from) = from else { return };
            let others = self.places.iter().filter(|place| place.zone != Zone::Rail && place.spot != from.spot);
            let next =
                places::next(others.filter(|place| !place.seen.is_empty()), from.area, way).map(|place| place.spot.clone());
            match next {
                Some(next) => self.go_to(next, cx),
                None if way == Way::Left => self.go_to(Spot::Rail(Section::Glance), cx),
                None => {}
            }
            return;
        }
        let place = COLUMNS.iter().position(|zone| *zone == here).unwrap_or(2);
        let zone = match way {
            Way::Left if here == Zone::Foot => return,
            Way::Left if place > 0 => COLUMNS[place - 1],
            Way::Right if place < 3 => COLUMNS[place + 1],
            Way::Down if here != Zone::Foot => Zone::Foot,
            Way::Up if here == Zone::Foot => Zone::List,
            _ => return,
        };
        if let Some(spot) = self.first_of(zone) {
            self.go_to(spot, cx);
        }
    }

    fn enter_glance(&mut self, cx: &mut Cx) {
        let first =
            [Zone::Song, Zone::Voices, Zone::Clips, Zone::Notes, Zone::Month].into_iter().find_map(|zone| self.first_of(zone));
        first.into_iter().for_each(|spot| self.go_to(spot, cx));
    }

    /// The rows of the rail open while the keys go over them.
    fn step_rail(&mut self, step: i64, cx: &mut Cx) {
        let rows = Section::ALL.len() as i64;
        let here = match self.focus {
            Some(Spot::Power) => rows + 1,
            Some(Spot::Gear) => rows,
            _ => self.section.index() as i64,
        };
        let to = (here + step).clamp(0, rows + 1);
        if to == rows + 1 {
            return self.go_to(Spot::Power, cx);
        }
        if to == rows {
            return self.go_to(Spot::Gear, cx);
        }
        let section = Section::ALL[to as usize];
        if section == self.section || self.zone() != Some(Zone::Rail) || here == rows {
            self.go_to(Spot::Rail(section), cx);
        }
        // The rail is painted there, together with the line around its row.
        (self.focus, self.by_keys) = (Some(Spot::Rail(section)), true);
        self.open(section, cx);
    }

    fn step_branch(&mut self, step: i64, cx: &mut Cx) {
        let here = self.branch() as i64;
        let to = here + step;
        if to >= self.branches.len() as i64 {
            // Below the rows stand the days of the month or a button.
            let from = self.area_of(&Spot::Branch(self.branch())).unwrap_or_default();
            let below = self.places.iter().filter(|place| place.zone == Zone::Branches && !matches!(place.spot, Spot::Branch(_)));
            let next = places::next(below, from, Way::Down).map(|place| place.spot.clone());
            return next.into_iter().for_each(|spot| self.go_to(spot, cx));
        }
        let to = if self.has_branch(&cx.view) { to.max(0) } else { 0 } as usize;
        self.by_keys = true;
        self.open_branch(to, cx);
        self.go_to(Spot::Branch(to), cx);
    }

    /// Chooses another entry, so many rows further.
    fn step_entry(&mut self, step: i64, cx: &mut Cx) {
        let Some(last) = self.entries.len().checked_sub(1) else {
            return if step < 0 { self.leave_list_upwards(cx) } else { self.walk_to_foot(cx) };
        };
        let here = self.row as i64;
        if step == -1 && here == 0 {
            return self.leave_list_upwards(cx);
        }
        if step == 1 && here == last as i64 {
            return;
        }
        let to = here.saturating_add(step).clamp(0, last as i64) as usize;
        let key = self.entries[to];
        self.by_keys = true;
        self.choose(key, cx);
        self.go_to(Spot::Entry(key), cx);
    }

    fn walk_to_foot(&mut self, cx: &mut Cx) {
        self.first_of(Zone::Foot).into_iter().for_each(|spot| self.go_to(spot, cx));
    }

    /// What stands above the first row, for example the line for something new.
    fn leave_list_upwards(&mut self, cx: &mut Cx) {
        let above =
            |spot: &&super::places::Place| spot.zone == Zone::List && !matches!(spot.spot, Spot::Entry(_) | Spot::Tick(_));
        let spot = self.places.iter().find(above).map(|place| place.spot.clone());
        spot.into_iter().for_each(|spot| self.go_to(spot, cx));
    }

    fn enter(&mut self, cx: &mut Cx) {
        match self.focus.clone() {
            Some(Spot::Rail(Section::Glance)) => self.enter_glance(cx),
            Some(Spot::Rail(_)) => {
                let spot = self.first_of(Zone::Branches).or_else(|| self.first_of(Zone::List));
                spot.into_iter().for_each(|spot| self.go_to(spot, cx));
            }
            Some(Spot::Branch(_)) => match self.chosen() {
                Some(id) => self.go_to(Spot::Entry(id), cx),
                None => self.first_of(Zone::List).into_iter().for_each(|spot| self.go_to(spot, cx)),
            },
            Some(Spot::Entry(_)) | None => self.do_main(cx),
            Some(slider) if slider.is_slider() => {}
            Some(spot) => self.press(&spot, cx),
        }
    }

    /// One column to the left, and from the rail to everything at a glance.
    fn back(&mut self, cx: &mut Cx) {
        if self.section == Section::Glance {
            return self.go_to(Spot::Rail(Section::Glance), cx);
        }
        let zone = match self.zone() {
            Some(Zone::Rail) => {
                self.open(Section::Glance, cx);
                return self.go_to(Spot::Rail(Section::Glance), cx);
            }
            Some(Zone::Branches) => Zone::Rail,
            Some(Zone::Details | Zone::Foot) => Zone::List,
            _ => Zone::Branches,
        };
        match self.first_of(zone) {
            Some(Spot::Line(_)) | None => self.go_to(Spot::Branch(self.branch()), cx),
            Some(spot) => self.go_to(spot, cx),
        }
    }

    /// Removes the row the keys are at, and goes on with its neighbour.
    fn remove(&mut self, cx: &mut Cx) -> bool {
        if self.editing {
            return false;
        }
        let row = match self.focus.as_ref().map(Spot::row) {
            None | Some(Spot::Entry(_)) => {
                let Some(id) = self.chosen() else { return false };
                let button = match self.section {
                    Section::Clips => Spot::RemoveClip(id),
                    Section::Notes => Spot::Deed(super::places::Deed::Remove),
                    Section::Plans => Spot::Deed(super::places::Deed::Remove),
                    _ => return false,
                };
                self.focus = None;
                self.press(&button, cx);
                return true;
            }
            Some(row) => row,
        };
        let button = match row {
            Spot::Clip(id) => Spot::RemoveClip(id),
            Spot::Todo(id) => Spot::RemoveTodo(id),
            _ => return false,
        };
        let Some(area) = self.area_of(&row) else { return false };
        let alike = |way| {
            let next =
                places::next(self.places.iter().filter(|place| place.spot != row), area, way).map(|place| place.spot.clone());
            next.filter(|spot| std::mem::discriminant(spot) == std::mem::discriminant(&row))
        };
        self.focus = alike(Way::Down).or_else(|| alike(Way::Up));
        self.press(&button, cx);
        true
    }
}
