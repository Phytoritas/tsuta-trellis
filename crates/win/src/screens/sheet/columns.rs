//! The joined columns. First the kinds of a section, then its entries, and beside them what is known about the chosen
//! one. The sections tell what stands in them, here is what they have in common.

use super::layout::*;
use super::pen::{self, Button, Look};
use super::places::{Deed, Line, Section, Spot, Zone};
use super::vine::{Entry, Goal, Lists};
use super::{Sheet, desks};
use crate::panel::{Cx, View};
use crate::parts;
use crate::scenery::Scene;
use crate::state::Command;
use std::sync::Arc;
use std::time::Duration;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Canvas, Weight};
use tsuta_ui::desk::{ROW_HEIGHT, TALL_ROW_HEIGHT};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;

/// A row of the first column.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Branch {
    pub mark: Mark,
    pub name: String,
    pub note: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mark {
    Sign(Icon),
    Dot(Color),
}

impl Branch {
    pub fn new(icon: Icon, name: impl Into<String>, note: impl Into<String>) -> Branch {
        Branch { mark: Mark::Sign(icon), name: name.into(), note: note.into() }
    }

    /// Nothing stands beside the name of an empty kind.
    pub fn counted(icon: Icon, name: &str, count: usize) -> Branch {
        Branch::new(icon, name, if count > 0 { count.to_string() } else { String::new() })
    }
}

/// What is shown about an entry.
#[derive(Default)]
pub(super) struct Card {
    pub top: Top,
    pub title: String,
    /// In the user's own words, below the title.
    pub note: String,
    pub facts: Vec<(&'static str, String)>,
}

#[derive(Default)]
pub(super) enum Top {
    #[default]
    None,
    Photo(Arc<Picture>),
    /// A sign, or nothing while a photo is on its way.
    Blank(Option<Icon>),
    Colour(Color),
    /// The words themselves, which need no title then.
    Words(String),
    Desk(usize),
}

impl Sheet {
    pub(super) fn branch(&self) -> usize {
        self.branch[self.section.index()]
    }

    /// The chosen entry of the list that is shown.
    pub(super) fn chosen(&self) -> Option<u64> {
        self.entry[self.section.index()]
    }

    /// Asks the sections for their rows. An entry that is gone gives its place to the next one.
    pub(super) fn gather(&mut self, view: &View) {
        if self.section == Section::Glance {
            return;
        }
        let index = self.section.index();
        self.branches = match self.section {
            Section::Glance => Vec::new(),
            Section::Clips => self.clip_kinds(view),
            Section::Notes => self.note_kinds(view),
            Section::Plans => self.plan_kinds(view),
            Section::Sky => self.cities(view),
            Section::Desks => self.desk_kinds(view),
            Section::Scenery => self.scene_kinds(view),
        };
        self.branch[index] = self.branch[index].min(self.branches.len().saturating_sub(1));
        self.entries = match self.section {
            Section::Glance | Section::Scenery => Vec::new(),
            Section::Clips => self.clips_shown(view),
            Section::Notes => self.todos_shown(view),
            Section::Plans => self.plans_shown(view),
            Section::Sky => self.hours_shown(view),
            Section::Desks => self.desks_shown(view),
        };
        let wanted = self.wanted_entry(view);
        let known = self.entry[index].filter(|key| self.entries.contains(key));
        let first = || if self.section == Section::Plans && self.row == 0 { self.next_shown(view) } else { None };
        let near = || self.entries.get(self.row.min(self.entries.len().saturating_sub(1))).copied();
        self.entry[index] = wanted.or(known).or_else(first).or_else(near);
        self.row = self.entries.iter().position(|key| Some(*key) == self.entry[index]).unwrap_or(0);
        if self.editing && !self.creating_memo && self.loaded != self.chosen() {
            self.drop_lines();
            self.focus = None;
        }
        self.load_lines(view);
    }

    pub(super) fn row_high(&self) -> f32 {
        match self.section {
            Section::Notes if self.memos() => TALL_ROW_HEIGHT,
            Section::Notes | Section::Sky => ROW_HEIGHT,
            _ => TALL_ROW_HEIGHT,
        }
    }

    /// What stands above the rows of the list and does not scroll.
    fn head_high(&self, view: &View) -> f32 {
        match self.section {
            Section::Notes if self.branch() == 1 => 0.0,
            Section::Notes | Section::Plans | Section::Desks => FIELD + FIELD_BELOW,
            Section::Sky => self.sky_high(view),
            Section::Scenery => self.frame.list.h,
            _ => 0.0,
        }
    }

    /// The row of an entry, as if the list was not scrolled.
    pub(super) fn row_of(&self, key: u64) -> Option<f32> {
        self.entries.iter().position(|known| *known == key).map(|row| row as f32 * self.row_high())
    }

    /// The rows that should be joined now.
    fn goal(&self, view: &View) -> Goal {
        if self.section == Section::Glance {
            return Goal::default();
        }
        let rail = match self.section {
            Section::Sky => self.frame.rail_sky(),
            section => self.frame.rail_row(section.index()),
        };
        let branch = self.has_branch(view).then(|| self.branch() as f32 * BRANCH);
        let entry = match self.section {
            Section::Scenery => Some(Entry { key: None, y: 0.0, h: BRANCH }),
            _ => self.chosen().and_then(|key| Some(Entry { key: Some(key), y: self.row_of(key)?, h: self.row_high() })),
        };
        Goal { rail: Some(rail), branch, entry }
    }

    /// Without a chosen city no row of the first column is open.
    pub(super) fn has_branch(&self, view: &View) -> bool {
        !self.branches.is_empty()
            && (self.section != Section::Sky || view.state.settings.city.is_some() || self.city_at.is_some())
    }

    fn lists(&self) -> Lists {
        Lists { branches: self.branch_scroll.at, list: self.list.at, room: self.list.room }
    }

    /// Lets the outline go to the choice. The words of the chosen row are painted anew when they may be others.
    pub(super) fn join(&mut self, cx: &mut Cx, at_once: bool, anew: bool) {
        let goal = self.goal(&cx.view);
        let mut vine = std::mem::take(&mut self.vine);
        vine.aim(goal, at_once);
        let row = Rect::new(0.0, 0.0, self.frame.list.w, self.row_high());
        vine.write(cx, anew, |canvas, view, key| self.paint_entry(canvas, view, key, row, Look::chosen(view.desk)));
        vine.place(cx, self.lists(), |key| self.row_of(key));
        self.vine = vine;
        if self.vine.is_moving() {
            cx.wake_in(Duration::ZERO);
        }
    }

    /// Puts the outline where it is now, after a list was scrolled or time went by.
    pub(super) fn follow(&mut self, cx: &mut Cx) {
        let mut vine = std::mem::take(&mut self.vine);
        vine.place(cx, self.lists(), |key| self.row_of(key));
        self.vine = vine;
    }

    /// Scrolls to what is chosen.
    pub(super) fn show_choice(&mut self, cx: &mut Cx, at_once: bool) {
        let room = self.branch_scroll.room;
        let top = room.y + self.branch() as f32 * BRANCH;
        let mut moved = self.branch_scroll.show(top, top + BRANCH);
        if let Some(y) = self.chosen().and_then(|key| self.row_of(key)) {
            let pitch = self.row_high();
            moved |= self.list.show_row(y, pitch);
        }
        if moved && at_once {
            (self.branch_scroll.at, self.list.at) = (self.branch_scroll.to, self.list.to);
            self.lay(cx.canvas, &cx.view);
            self.follow(cx);
        } else if moved {
            cx.wake_in(Duration::ZERO);
        }
    }

    /// Chooses an entry. The outline goes there and the details follow.
    pub(super) fn choose(&mut self, key: u64, cx: &mut Cx) {
        if self.chosen() == Some(key) && !self.creating_memo {
            return;
        }
        self.keep_todo(cx);
        self.entry[self.section.index()] = Some(key);
        self.drop_lines();
        self.gather(&cx.view);
        self.lay(cx.canvas, &cx.view);
        self.join(cx, false, false);
        self.show_choice(cx, false);
        self.show_touch();
        self.fetch(cx);
        self.repaint(Zone::Details, cx);
        if self.section == Section::Sky {
            // The large figures above the rows are those of the chosen hour.
            self.repaint(Zone::List, cx);
        }
    }

    /// Opens a row of the first column.
    pub(super) fn open_branch(&mut self, branch: usize, cx: &mut Cx) {
        let index = self.section.index();
        if self.branch[index] == branch && self.has_branch(&cx.view) || branch >= self.branches.len() {
            return;
        }
        self.keep_note(cx);
        match self.section {
            // The scene comes back as a change of the state, and the outline follows it then.
            Section::Scenery => return cx.send(Command::Scene(Scene::ALL[branch])),
            Section::Sky => self.want_city(cx),
            _ => {}
        }
        self.branch[index] = branch;
        self.entry[index] = None;
        (self.row, self.list) = Default::default();
        self.drop_lines();
        self.vine.forget();
        self.arrange(cx, false);
        self.show_choice(cx, false);
        self.show_touch();
        self.fetch(cx);
        self.repaint_columns(cx);
    }

    pub(super) fn lay_columns(&mut self, canvas: &mut Canvas, view: &View) {
        let frame = self.frame;
        self.branch_scroll.fit(frame.branches, self.branches.len() as f32 * BRANCH);
        self.lay_beside_branches(canvas, view);
        for index in 0..self.branches.len() {
            let y = frame.branches.y + index as f32 * BRANCH - self.branch_scroll.at;
            let row = Rect::new(frame.branches.x, y, frame.branches.w, BRANCH);
            self.put_in(Zone::Branches, Spot::Branch(index), row, frame.branches);
        }

        let head = self.head_high(view).min(frame.list.h);
        let (above, room) = split(frame.list, head);
        match self.section {
            Section::Notes if self.memos() => self.put(Zone::List, Spot::WriteMemo, Rect { h: FIELD, ..above }),
            Section::Notes if head > 0.0 => self.put(Zone::List, Spot::Line(Line::NewTodo), Rect { h: FIELD, ..above }),
            Section::Plans => self.lay_new_plan(view, Rect { h: FIELD, ..above }),
            Section::Desks => self.lay_desk_head(Rect { h: FIELD, ..above }),
            Section::Scenery => self.lay_mixer(view),
            _ => {}
        }
        // The band of the first sounds lies in the head.
        let mut room = room;
        let pitch = self.row_high();
        if self.entries.len() as f32 * pitch > room.h && room.h >= pitch {
            room.h = (room.h / pitch).floor() * pitch;
        }
        let rows_room = if self.section == Section::Scenery { frame.list } else { room };
        self.list.fit(rows_room, self.entries.len() as f32 * self.row_high());
        for (row, key) in self.entries.clone().into_iter().enumerate() {
            let area = self.entry_row(canvas, row);
            if self.section == Section::Notes && !self.memos() {
                self.put_in(Zone::List, Spot::Tick(key), Rect { w: 34.0, ..area }, room);
            }
            self.put_in(Zone::List, Spot::Entry(key), area, room);
        }
        self.lay_lines(canvas, view);
        let deeds = self.deeds(view);
        let buttons: Vec<&Button> = deeds.iter().map(|(_, button)| button).collect();
        let places = if self.section == Section::Clips && !frame.flat && buttons.len() == 4 {
            let top = frame.details.moved(0.0, -39.0);
            let mut places = pen::row_of(canvas, view, top, &buttons[..2]);
            places.extend(pen::row_of(canvas, view, frame.details, &buttons[2..]));
            places
        } else {
            pen::row_of(canvas, view, frame.details, &buttons)
        };
        for ((deed, _), area) in deeds.iter().zip(places) {
            self.put(Zone::Details, Spot::Deed(*deed), area);
        }
    }

    /// Rows lie on whole pixels, so that their words are as sharp on the band as beside it.
    fn entry_row(&self, canvas: &Canvas, row: usize) -> Rect {
        let (room, high) = (self.list.room, self.row_high());
        Rect::new(room.x, canvas.snap(room.y + row as f32 * high - self.list.at), room.w, high)
    }

    /// The buttons beside the chosen entry.
    pub(super) fn deeds(&self, view: &View) -> Vec<(Deed, Button)> {
        let mut deeds = match self.section {
            Section::Glance => Vec::new(),
            Section::Clips => self.clip_deeds(view),
            Section::Notes => self.note_deeds(view),
            Section::Plans => self.plan_deeds(view),
            Section::Sky => self.sky_deeds(view),
            Section::Desks => self.desk_deeds(view),
            Section::Scenery => self.scene_deeds(),
        };
        if matches!(self.writing(), Some(Line::NewTodo | Line::NewPlan)) {
            // Enter belongs to the line now.
            deeds.iter_mut().for_each(|(_, button)| button.key = "");
        }
        deeds
    }

    pub(super) fn paint_zone(&mut self, zone: Zone, canvas: &mut Canvas, view: &View, area: Rect) {
        match zone {
            Zone::Rail => {}
            Zone::Branches => self.paint_branches(canvas, view, area),
            Zone::List => self.paint_list(canvas, view, area),
            Zone::Details => self.paint_details(canvas, view),
            Zone::Foot if self.section != Section::Glance => self.paint_foot(canvas, view, area),
            _ => self.paint_glance(zone, canvas, view, area),
        }
    }

    fn paint_branches(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let list = self.branch_scroll;
        canvas.soft_ends(list.room, list.at, list.most - list.at, |canvas| {
            for index in list.rows(BRANCH, self.branches.len()) {
                let Some(row) = self.area_of(&Spot::Branch(index)) else { continue };
                if row.overlap(area).is_empty() {
                    continue;
                }
                let open = index == self.branch() && self.has_branch(view);
                self.paint_branch(canvas, view, &self.branches[index], row, open);
            }
        });
        self.paint_beside_branches(canvas, view);
    }

    fn paint_branch(&self, canvas: &mut Canvas, view: &View, branch: &Branch, row: Rect, open: bool) {
        let desk = view.desk;
        let center = Point { x: row.x + 18.0, y: row.center().y };
        match branch.mark {
            Mark::Dot(color) => canvas.circle(center, 5.5, color),
            Mark::Sign(icon) => {
                let side = if matches!(icon, Icon::Columns | Icon::Link | Icon::Sun | Icon::Home) { 19.0 } else { 16.0 };
                pen::sign(canvas, icon, center, side, if open { desk.accent.mix(desk.ink, 0.25) } else { desk.ink });
            }
        }
        let words = Rect::new(row.x + 36.0, row.y, row.w - 36.0 - 28.0, row.h);
        let wide = pen::ending(canvas, &branch.note, words, pen::small(view), desk.ink_soft);
        let style = if open { parts::strong() } else { pen::body(view) };
        let room = words.w - if wide > 0.0 { wide + 6.0 } else { 0.0 };
        canvas.text(&branch.name, Rect { w: room, ..words }, style, desk.ink);
        let color = if open { desk.ink } else { desk.ink_soft };
        pen::sign(canvas, Icon::Right, Point { x: row.right() - 15.0, ..center }, 14.0, color);
    }

    fn paint_list(&mut self, canvas: &mut Canvas, view: &View, area: Rect) {
        let head = self.head_high(view).min(self.frame.list.h);
        let (above, _) = split(self.frame.list, head);
        if !above.overlap(area).is_empty() {
            match self.section {
                Section::Notes if head > 0.0 => self.paint_new_todo(canvas, view),
                Section::Plans => self.paint_new_plan(canvas, view),
                Section::Desks => self.paint_desk_head(canvas, view),
                Section::Sky => self.paint_sky(canvas, view, above),
                Section::Scenery => self.paint_mixer(canvas, view, area),
                _ => {}
            }
        }
        let list = self.list;
        if self.entries.is_empty() {
            return self.paint_empty(canvas, view, split(self.frame.list, head).1);
        }
        if list.room.overlap(area).is_empty() {
            return;
        }
        canvas.soft_ends(list.room, list.at, list.most - list.at, |canvas| {
            for row in list.rows(self.row_high(), self.entries.len()) {
                let place = self.entry_row(canvas, row);
                if !place.overlap(area).is_empty() {
                    self.paint_entry(canvas, view, self.entries[row], place, Look::usual(view.desk));
                }
            }
        });
    }

    fn paint_empty(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let words = match self.section {
            Section::Clips => self.no_clips(),
            Section::Notes => self.no_todos(),
            Section::Plans => self.no_plans(),
            Section::Desks => self.no_desks(view),
            _ => return,
        };
        pen::nothing(canvas, view, area, words.0, words.1);
    }

    /// The words and signs of a row, in the list or on the band of the chosen one.
    fn paint_entry(&self, canvas: &mut Canvas, view: &View, key: u64, row: Rect, look: Look) {
        match self.section {
            Section::Glance | Section::Scenery => {}
            Section::Clips => self.paint_clip_row(canvas, view, key, row, look),
            Section::Notes => self.paint_todo_row(canvas, view, key, row, look),
            Section::Plans => self.paint_plan_row(canvas, view, key, row, look),
            Section::Sky => self.paint_hour_row(canvas, view, key, row, look),
            Section::Desks => self.paint_desk_row(canvas, view, key, row, look),
        }
    }

    fn paint_details(&mut self, canvas: &mut Canvas, view: &View) {
        let area = self.frame.details;
        let card = match self.section {
            Section::Glance => return,
            Section::Clips => self.clip_card(view),
            Section::Notes => return self.paint_note(canvas, view, area),
            Section::Plans if self.editing => return self.paint_plan_lines(canvas, view, area),
            Section::Plans => self.plan_card(view),
            Section::Sky => self.sky_card(view),
            Section::Desks => self.desk_card(view),
            Section::Scenery => self.scene_card(view),
        };
        if let Some(card) = card {
            self.paint_card(canvas, view, area, &card);
        }
        self.paint_deeds(canvas, view);
    }

    pub(super) fn paint_deeds(&self, canvas: &mut Canvas, view: &View) {
        for (deed, button) in self.deeds(view) {
            let spot = Spot::Deed(deed);
            if let Some(area) = self.area_of(&spot) {
                button.paint(canvas, view, area, self.state_of(&spot));
            }
        }
    }

    fn paint_card(&self, canvas: &mut Canvas, view: &View, area: Rect, card: &Card) {
        let desk = view.desk;
        if self.frame.flat {
            let line = Rect::new(area.x + 10.0, area.y, area.w - 20.0, 24.0);
            let words = if let Top::Words(words) = &card.top { words } else { &card.title };
            canvas.text(words.lines().next().unwrap_or_default(), line, parts::strong(), desk.ink);
            if self.section == Section::Plans && !card.note.is_empty() {
                canvas.text(card.note.lines().next().unwrap_or_default(), line.moved(0.0, 22.0), pen::small(view), desk.ink_soft);
                return;
            }
            let facts: Vec<&str> =
                card.facts.iter().skip(1).take(2).map(|fact| &*fact.1).filter(|fact| !fact.is_empty()).collect();
            canvas.text(&facts.join(", "), line.moved(0.0, 22.0), pen::small(view), desk.ink_soft);
            return;
        }
        // A low pane gives up some of the preview first.
        let rows = if self.section == Section::Clips { 39.0 } else { 0.0 };
        let end = area.bottom() - ROW_HEIGHT - 10.0 - rows;
        let high = (end - area.y - 41.0 - FACT * 4.0).clamp(0.0, PREVIEW);
        let preview = Rect { h: high, ..area };
        let mut line = Rect::new(area.x + 2.0, area.y + high + TITLE - PREVIEW, area.w - 4.0, 24.0);
        match &card.top {
            Top::None => line.y = area.y - 3.0,
            _ if high < 40.0 => line.y = area.y - 3.0,
            Top::Photo(picture) => pen::photo(canvas, picture, preview, 9.0, desk.ink),
            Top::Blank(icon) => pen::blank(canvas, view, preview, 9.0, *icon),
            Top::Colour(color) => {
                canvas.round(preview, 9.0, *color);
                canvas.outline(preview, 9.0, 0.5, desk.ink.alpha(0.2));
            }
            Top::Desk(index) => desks::paint_small(canvas, view, *index, preview),
            Top::Words(words) => {
                let room = Rect::new(line.x, area.y - 2.0, line.w, line.bottom() - area.y);
                let style = parts::plain(15.0, desk.theme.dark);
                pen::excerpt(canvas, words, room, style, desk.ink);
            }
        }
        if self.section == Section::Plans && view.state.calendars.connected() {
            let available = end - line.y - FACT * card.facts.len() as f32 - 52.;
            let room = Rect { h: available.clamp(line.h, pen::title().line_height() * 4.0 + 0.1), ..line };
            line.h = pen::excerpt(canvas, &card.title, room, pen::title(), desk.ink).max(line.h);
        } else if !matches!(card.top, Top::Words(_)) {
            canvas.text(&card.title, line, pen::title(), desk.ink);
        }
        let mut below = Rect::new(line.x, line.bottom() + 6.0, line.w, 0.0);
        below.h = end - below.y;
        if !card.note.is_empty() {
            let style = pen::fact(view);
            let room = Rect { h: (below.h - FACT * card.facts.len() as f32 - 6.0).max(0.0), ..below };
            let high = pen::excerpt(canvas, &card.note, room, style, desk.ink);
            (below.y, below.h) = (below.y + high + 6.0, below.h - high - 6.0);
        }
        pen::facts(canvas, view, below, &card.facts);
    }

    /// The line around what the keys are at. A chosen row in the list needs none, its band shows it.
    pub(super) fn paint_focus(&self, canvas: &mut Canvas, view: &View, area: Rect) {
        let Some(spot) = self.focus.as_ref().filter(|_| self.by_keys && self.writing().is_none()) else { return };
        let Some(place) = self.place_of(spot).filter(|place| !place.seen.is_empty() && place.zone != Zone::Rail) else { return };
        let (ring, radius) = match spot {
            Spot::Entry(_) => return,
            Spot::Day(_) => (place.area.centered(place.area.w.min(30.0), place.area.h), 8.0),
            Spot::Play | Spot::PlayScenery => (place.area.inset(-3.0, -3.0), place.area.h / 2.0 + 3.0),
            slider if slider.is_slider() => (place.seen.centered(place.seen.w + 16.0, 22.0), 8.0),
            Spot::Clip(_) | Spot::Todo(_) => (self.whole_row(place.area).inset(0.0, INSET), 8.0),
            Spot::Deed(_) => (place.area.inset(-2.5, -2.5), 10.0),
            _ => (place.seen.inset(0.0, INSET), 8.0),
        };
        if !ring.overlap(area).is_empty() {
            canvas.outline(ring, radius, RING, view.desk.accent);
        }
    }
}

/// The part of a column that does not scroll, and the rest.
fn split(column: Rect, head: f32) -> (Rect, Rect) {
    (Rect { h: head, ..column }, Rect::new(column.x, column.y + head, column.w, column.h - head))
}

/// The name and the line below it in a row with two lines, with a note at the right.
pub(super) fn two_lines(canvas: &mut Canvas, view: &View, row: Rect, (name, below, note): (&str, &str, &str), look: Look) {
    let inside = Rect::new(row.x + 49.0, row.y, row.w - 49.0 - 14.0, row.h);
    let wide = pen::ending(canvas, note, inside, pen::small(view), look.soft);
    let room = inside.w - if wide > 0.0 { wide + 12.0 } else { 0.0 };
    let words = Rect::new(inside.x, row.center().y - 18.0, room, 19.0);
    pen::label(canvas, name, words, look.style(view), look.ink);
    pen::label(canvas, below.lines().next().unwrap_or_default(), words.moved(0.0, 17.0), pen::small(view), look.soft);
}

/// A field with a sign in front of it, in which something new is written.
pub(super) fn paint_line(
    canvas: &mut Canvas,
    view: &View,
    field: &mut tsuta_ui::text_field::TextField,
    line: Rect,
    (hint, note): (&str, &str),
    (writes, hovered): (bool, bool),
) {
    let desk = view.desk;
    let ground = Rect { h: line.h - INSET * 2.0, y: line.y + INSET, ..line };
    if writes || hovered {
        canvas.round(ground, 8.0, if writes { desk.fill_strong } else { desk.fill });
    }
    let color = if writes { desk.accent } else { desk.ink_soft };
    pen::sign(canvas, Icon::Plus, Point { x: line.x + 17.0, y: line.center().y }, 17.0, color);
    let words = Rect::new(line.x + 38.0, line.y, line.w - 52.0, line.h);
    let style = tsuta_ui::canvas::Style { weight: Weight::Medium, ..pen::small(view) };
    let wide = pen::ending(canvas, note, words, style, desk.accent);
    let area = Rect { w: words.w - if wide > 0.0 { wide + 12.0 } else { 0.0 }, ..words };
    if writes {
        return parts::edit(canvas, field, area, pen::body(view), hint, view);
    }
    // The press that begins writing already looks for its place in here.
    field.area = area;
    field.stops = canvas.stops_of(field.text(), pen::body(view));
    field.scroll = 0.0;
    let words = if field.text().is_empty() { hint } else { field.text() };
    canvas.text(words, area, pen::body(view), desk.ink_soft);
}
