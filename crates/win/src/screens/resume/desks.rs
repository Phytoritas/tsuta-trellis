//! 두고 간 책상. The chosen desk large, what the user wrote to himself, its windows with ticks, and all desks in a row.

use super::faces::{self, Face, Kind};
use super::layout::*;
use super::mini::scene_of;
use super::note::{Note, wrapped};
use super::phrases as say;
use super::pictures::{Shape, Sight, Size, Subject};
use super::{Common, Half, Look, Spot, floating, picture_line, screen_in, view as names};
use crate::panel::*;
use crate::parts::{self, sign};
use crate::scenery::Scene;
use crate::state::{Command, State, What};
use crate::when;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tsuta_shell::workspace::desks::{Certainty, Desk, Stand, What as Opened};
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::text_field::TextField;
use tsuta_ui::theme;

/// Around a tile in its layer, for the outline of the chosen one.
const AROUND: f32 = 4.0;

const GROWS: u64 = 360;
const SLIDES: u64 = 260;
/// A removed desk can be brought back so long.
const REGRET: Duration = Duration::from_secs(7);
/// Pens on the plate of the list, brown on light ground.
const PEN: (Color, Color) = (Color::rgb(0x9A7414), Color::rgb(0xFFE08A));

/// What is being written.
#[derive(Default)]
enum Writing {
    #[default]
    Nothing,
    Note(u64, Note),
    Name(u64, TextField),
    New {
        name: TextField,
        note: Note,
        in_note: bool,
    },
}

struct Tile {
    layer: Layer,
    photo: Option<(Layer, usize)>,
    index: usize,
    /// Its name and time as they are painted.
    words: (String, String),
}

/// One line of the list.
struct Row {
    /// Its number in the desk, which the engine counts by.
    window: usize,
    words: String,
    hint: &'static str,
    warm: bool,
}

/// Places that were found by [Half::arrange].
#[derive(Default)]
struct Plan {
    slip: Rect,
    /// The lines of the note.
    note: Rect,
    list: Rect,
    plus: Rect,
    rows: Vec<Row>,
    /// How far the list can be pushed.
    push: f32,
    tiles: usize,
}

#[derive(Default)]
pub struct Desks {
    chosen: Option<u64>,
    /// Windows without a tick.
    off: HashSet<(u64, usize)>,
    first: usize,
    push: f32,
    writing: Writing,
    /// Was removed a moment ago.
    gone: Option<(u64, Instant)>,
    /// The number of desks when one was put away, until the new one arrives.
    waiting: Option<usize>,
    /// When the window goes, after the desk was laid out.
    laying: Option<Instant>,
    pressed: bool,
    plan: Plan,
    big: Option<Layer>,
    /// What the large picture grows in while the desk is laid out.
    lens: Option<Layer>,
    /// What the large picture shows.
    shown: Option<(Subject, usize)>,
    pieces: Vec<(usize, Layer)>,
    ground: Option<Layer>,
    rail: Option<Layer>,
    tiles: HashMap<u64, Tile>,
    mark: Option<Layer>,
    bin: Option<Layer>,
    pill: Option<Layer>,
    /// Pictures that fade away below a newer one, and when they are gone.
    old: Vec<(Layer, Instant)>,
}

impl Desks {
    fn list<'a>(&self, state: &'a State) -> Vec<&'a Desk> {
        state.desks.iter().filter(|desk| self.gone.is_none_or(|(gone, _)| gone != desk.id)).collect()
    }

    fn desk<'a>(&self, state: &'a State) -> Option<&'a Desk> {
        state.desks.iter().find(|desk| Some(desk.id) == self.chosen)
    }

    fn is_new(&self) -> bool {
        matches!(self.writing, Writing::New { .. })
    }

    fn subject(&self) -> Subject {
        match self.chosen {
            Some(id) if !self.is_new() => Subject::Desk(id),
            _ => Subject::Present,
        }
    }

    /// Windows of the chosen desk that are ticked, as the engine counts them.
    fn ticked(&self, state: &State) -> Vec<usize> {
        let Some(desk) = self.desk(state) else { return Vec::new() };
        (0..desk.windows.len()).filter(|window| !self.off.contains(&(desk.id, *window))).collect()
    }

    /// Chooses a desk that is there.
    fn settle(&mut self, state: &State) {
        let list = self.list(state);
        if !list.iter().any(|desk| Some(desk.id) == self.chosen) {
            self.chosen = list.first().map(|desk| desk.id);
        }
        self.first = self.first.min(list.len().saturating_sub(COLUMNS));
    }

    fn choose(&mut self, index: usize, common: &mut Common, cx: &mut Cx) {
        let list = self.list(cx.state);
        let Some(desk) = list.get(index) else { return };
        let id = desk.id;
        self.save(cx);
        self.writing = Writing::Nothing;
        if self.chosen != Some(id) {
            (self.chosen, self.push) = (Some(id), 0.0);
        }
        if index < self.first {
            self.first = index;
        } else if index >= self.first + COLUMNS {
            self.first = index + 1 - COLUMNS;
        }
        self.renew(common, cx);
    }

    /// Everything follows the desk that is chosen now.
    fn renew(&mut self, common: &mut Common, cx: &mut Cx) {
        self.settle(cx.state);
        self.ask(common, cx.state);
        self.show_big(common, cx);
        self.show_tiles(common, cx);
        self.show_pill(common, cx);
        if common.focus.is_some() {
            // Rows and tiles may lie elsewhere now.
            self.arrange_again(common, cx);
            common.show_focus(cx);
        }
        cx.orders.repaint();
    }

    fn ask(&mut self, common: &mut Common, state: &State) {
        let list = self.list(state);
        let subject = self.subject();
        let sight = |desk: &Desk| {
            let (boards, mut faces) = faces::boards_of(desk, Rect::new(0.0, 0.0, 1600.0, 1600.0 * TALL));
            faces.iter_mut().for_each(|face| face.icon = state.icon(&face.app).cloned());
            let then = when::moment((desk.id / 1000) as i64);
            Sight::new(faces, (0..desk.windows.len()).collect(), boards, scene_of(then.date), then)
        };
        common.pictures.keep_large(subject);
        match list.iter().find(|desk| Subject::Desk(desk.id) == subject) {
            Some(desk) => common.pictures.want(subject, Size::Large, || sight(desk)),
            None => common.pictures.want(Subject::Present, Size::Large, || present(state)),
        }
        if self.is_new() {
            common.pictures.want(Subject::Present, Size::Tile, || present(state));
        }
        for desk in list.iter().skip(self.first.saturating_sub(1)).take(COLUMNS + 2) {
            common.pictures.want(Subject::Desk(desk.id), Size::Tile, || sight(desk));
        }
    }

    // Writing.

    /// Keeps what was written. Nobody has to press a button for that.
    fn save(&mut self, cx: &mut Cx) {
        let (id, name, note) = match &mut self.writing {
            Writing::Note(id, note) => {
                note.field.settle();
                (*id, None, Some(note.field.text().trim_end().to_owned()))
            }
            Writing::Name(id, name) => {
                name.settle();
                (*id, Some(name.text().trim().to_owned()).filter(|name| !name.is_empty()), None)
            }
            _ => return,
        };
        self.writing = Writing::Nothing;
        let Some(desk) = cx.state.desks.iter().find(|desk| desk.id == id) else { return };
        let mut changed = desk.clone();
        changed.name = name.unwrap_or(changed.name);
        changed.note = note.unwrap_or(changed.note);
        if changed != *desk {
            cx.send(Command::SaveDesk(changed));
        }
    }

    fn write_note(&mut self, common: &mut Common, cx: &mut Cx) {
        if let Some(desk) = self.desk(cx.state) {
            self.writing = Writing::Note(desk.id, Note::new(&desk.note));
            common.focus = None;
            common.show_focus(cx);
            cx.orders.repaint();
        }
    }

    fn write_name(&mut self, common: &mut Common, cx: &mut Cx) {
        if let Some(desk) = self.desk(cx.state) {
            let mut name = TextField::new(&desk.name);
            name.select_all();
            self.writing = Writing::Name(desk.id, name);
            common.focus = None;
            common.show_focus(cx);
            cx.orders.repaint();
        }
    }

    fn begin(&mut self, common: &mut Common, cx: &mut Cx) {
        self.save(cx);
        let mut name = TextField::new(&say::new_name(cx.state.now));
        name.select_all();
        self.writing = Writing::New { name, note: Note::default(), in_note: false };
        (self.push, common.focus) = (0.0, None);
        common.show_focus(cx);
        // The windows may have moved since the last time.
        common.pictures.revisit(|| present(cx.state));
        self.renew(common, cx);
    }

    fn give_up(&mut self, common: &mut Common, cx: &mut Cx) {
        self.writing = Writing::Nothing;
        self.renew(common, cx);
    }

    fn keep(&mut self, common: &mut Common, cx: &mut Cx) {
        let Writing::New { name, note, .. } = &mut self.writing else { return };
        name.settle();
        note.field.settle();
        if open_windows(cx.state).is_empty() {
            return;
        }
        let name = Some(name.text().trim().to_owned()).filter(|name| !name.is_empty());
        let name = name.unwrap_or_else(|| say::new_name(cx.state.now));
        let note = note.field.text().trim_end().to_owned();
        self.writing = Writing::Nothing;
        self.waiting = Some(cx.state.desks.len());
        cx.send(Command::PutAway { name, note });
        self.renew(common, cx);
    }

    // What happens to a desk.

    fn lay_out(&mut self, common: &mut Common, cx: &mut Cx) {
        self.save(cx);
        let chosen = self.ticked(cx.state);
        let Some(id) = self.chosen.filter(|_| !chosen.is_empty() && self.laying.is_none()) else { return };
        cx.send(Command::LayOut(id, chosen));
        // The picture grows until everything in it has the size and the place of the real windows. The pane is an opening
        // to it, and goes when the windows are there.
        if let (Some(big), Some(ground)) = (&self.big, &self.ground) {
            let grid = common.grid;
            let motion = Motion::new(GROWS, Curve::SETTLE);
            let pane = grid.area(Rect::new(0.0, 0.0, WINDOW.0, WINDOW.1)).inset(RIM, RIM);
            let lens = cx.stage.group();
            lens.size_to(pane.w, pane.h, Motion::AT_ONCE);
            lens.cut_to([0.0; 4], Motion::AT_ONCE);
            lens.move_to(Point { x: pane.x, y: pane.y }, Motion::AT_ONCE);
            ground.remove(big);
            lens.add(big);
            common.add_over(&lens);
            let from = grid.point(BIG.x, BIG.y);
            big.move_to(Point { x: from.x - pane.x, y: from.y - pane.y }, Motion::AT_ONCE);
            let screen = screen_in(&cx.room);
            let grown = (screen.h / grid.long(BIG.h)).max(screen.w / grid.long(BIG.w));
            big.scale_to(grown, motion);
            let x = screen.x + (screen.w - grid.long(BIG.w) * grown) / 2.0;
            big.move_to(Point { x: x - pane.x, y: screen.y - pane.y }, motion);
            self.lens = Some(lens);
            for (window, layer) in &self.pieces {
                if self.off.contains(&(id, *window)) {
                    layer.fade_to(0.0, Motion::new(160, Curve::EVEN));
                }
            }
        }
        self.laying = Some(cx.now + Duration::from_millis(GROWS - 40));
        cx.wake_in(Duration::from_millis(GROWS - 40));
    }

    fn toggle(&mut self, row: usize, common: &mut Common, cx: &mut Cx) {
        let (Some(id), Some(row)) = (self.chosen, self.plan.rows.get(row)) else { return };
        let key = (id, row.window);
        let is_on = self.off.remove(&key) || !self.off.insert(key);
        if let Some((_, layer)) = self.pieces.iter().find(|(window, _)| *window == row.window) {
            layer.fade_to(if is_on { 1.0 } else { 0.14 }, Motion::new(200, Curve::EVEN));
        }
        // The list and the button below it.
        let top = self.plan.list.y - 2.0;
        cx.orders.repaint_area(common.grid.area(Rect::new(
            SIDE.x - ROW_OUT,
            top,
            SIDE.w + ROW_OUT * 2.0,
            SIDE.bottom() - top + 2.0,
        )));
    }

    fn remove(&mut self, id: u64, common: &mut Common, cx: &mut Cx) {
        if matches!(&self.writing, Writing::Note(known, _) | Writing::Name(known, _) if *known == id) {
            self.writing = Writing::Nothing;
        }
        self.forget_gone(cx);
        let list = self.list(cx.state);
        let place = list.iter().position(|desk| desk.id == id).unwrap_or(0);
        let next = list.get(place + 1).or(place.checked_sub(1).and_then(|before| list.get(before))).map(|desk| desk.id);
        if self.chosen == Some(id) {
            self.chosen = next;
        }
        self.gone = Some((id, cx.now + REGRET));
        cx.wake_in(REGRET);
        self.renew(common, cx);
    }

    /// The desk that was removed is really gone now.
    fn forget_gone(&mut self, cx: &mut Cx) {
        if let Some((id, _)) = self.gone.take() {
            cx.send(Command::RemoveDesk(id));
        }
    }

    fn undo(&mut self, common: &mut Common, cx: &mut Cx) -> bool {
        let Some((id, _)) = self.gone.take() else { return false };
        self.chosen = Some(id);
        self.renew(common, cx);
        true
    }

    // Layers.

    fn show_big(&mut self, common: &mut Common, cx: &mut Cx) {
        let subject = self.subject();
        let Some(drawn) = common.pictures.ready(subject, Size::Large) else { return };
        if self.shown == Some((subject, drawn.version)) || drawn.pieces.is_empty() {
            return;
        }
        let grid = common.grid;
        let same = self.shown.is_some_and(|(known, _)| known == subject);
        self.shown = Some((subject, drawn.version));
        let group = cx.stage.group();
        group.turn_about(Point::default());
        group.move_to(grid.point(BIG.x, BIG.y), Motion::AT_ONCE);
        self.pieces.clear();
        for piece in &drawn.pieces {
            let layer = cx.stage.photo(&piece.picture, piece.area.w, piece.area.h);
            layer.move_to(Point { x: piece.area.x, y: piece.area.y }, Motion::AT_ONCE);
            if let (Some(face), Subject::Desk(id)) = (piece.face, subject) {
                if self.off.contains(&(id, face)) {
                    layer.fade_to(0.14, Motion::AT_ONCE);
                }
                self.pieces.push((face, layer.clone()));
            }
            group.add(&layer);
        }
        // Photos that arrive later appear within the same picture, another desk comes a little slower.
        let time = if same { 120 } else { 200 };
        group.fade_to(0.0, Motion::AT_ONCE);
        group.fade_to(1.0, Motion::new(time, Curve::EVEN));
        if let Some(ground) = &self.ground {
            ground.add(&group);
        }
        if let Some(before) = self.big.replace(group) {
            let until = cx.now + Duration::from_millis(time + 20);
            self.old.push((before, until));
            cx.orders.wake_at(until);
        }
    }

    /// The outline of the chosen desk and the bin, which are seen only together with tiles.
    fn make_marks(&mut self, common: &Common, cx: &mut Cx) {
        let (grid, desk, edge) = (common.grid, cx.desk, common.grid.long(AROUND));
        let mark = cx.stage.painted(cx.canvas, grid.long(TILE.0) + edge * 2.0, grid.long(TILE.1) + edge * 2.0, |canvas| {
            let picture = Rect::new(edge, edge, grid.long(TILE.0), grid.long(TILE.1));
            let radius = grid.long(PICTURE_RADIUS) + TILE_MARK;
            canvas.outline(picture.inset(-TILE_MARK, -TILE_MARK), radius, TILE_MARK, desk.accent);
        });
        // Nothing slides when the screen opens.
        let index = self.list(cx.state).iter().position(|desk| Some(desk.id) == self.chosen).unwrap_or(0);
        mark.move_to(Point { x: grid.long(index as f32 * TILE_STEP), y: 0.0 }, Motion::AT_ONCE);
        let room = grid.long(12.0);
        let bin = cx.stage.painted(cx.canvas, grid.long(BIN) + room * 2.0, grid.long(BIN) + room * 2.0, |canvas| {
            let area = Rect::new(room, room, grid.long(BIN), grid.long(BIN));
            floating(canvas, area, grid.long(TILE_MARK * 3.0), desk);
            sign(canvas, Icon::Trash, area.centered(area.w * 0.57, area.h * 0.57), desk.ink);
        });
        bin.fade_to(0.0, Motion::AT_ONCE);
        common.add_over(&bin);
        (self.mark, self.bin) = (Some(mark), Some(bin));
    }

    /// Makes the tiles that can be seen and moves the row to its place.
    fn show_tiles(&mut self, common: &mut Common, cx: &mut Cx) {
        let grid = common.grid;
        let Some(rail) = self.rail.clone().filter(|_| !common.first) else { return };
        if self.mark.is_none() {
            self.make_marks(common, cx);
        }
        let list = self.list(cx.state);
        let near = |index: usize| index + 1 >= self.first && index <= self.first + COLUMNS;
        let ids: HashSet<u64> = list
            .iter()
            .enumerate()
            .filter(|(index, _)| *index + 6 >= self.first && *index < self.first + 10)
            .map(|(_, desk)| desk.id)
            .collect();
        self.tiles.retain(|id, tile| {
            let stays = ids.contains(id);
            if !stays {
                rail.remove(&tile.layer);
            }
            stays
        });
        let slide = Motion::new(SLIDES, Curve::SETTLE);
        let place = |index: usize| Point { x: grid.long(index as f32 * TILE_STEP), y: 0.0 };
        for (index, desk) in list.iter().enumerate().filter(|(index, _)| near(*index)) {
            let known = self.tiles.contains_key(&desk.id);
            let words = (desk.name.clone(), say::when_short(when::moment((desk.id / 1000) as i64), cx.state.now.date));
            let view = cx.view;
            let tile = self.tiles.entry(desk.id).or_insert_with(|| {
                let size = (grid.long(TILE.0 + AROUND * 2.0), grid.long(TILE.1 + AROUND + TILE_WORDS + 2.0));
                let layer = cx.stage.painted(cx.canvas, size.0, size.1, |canvas| tile(canvas, &words, common, &view));
                layer.move_to(place(index), Motion::AT_ONCE);
                rail.add(&layer);
                Tile { layer, photo: None, index, words: words.clone() }
            });
            if tile.words != words {
                cx.stage.paint_again(&tile.layer, cx.canvas, |canvas| self::tile(canvas, &words, common, &view));
                tile.words = words;
            }
            if known && tile.index != index {
                tile.layer.move_to(place(index), slide);
                tile.index = index;
            }
            if let Some(drawn) = common.pictures.ready(Subject::Desk(desk.id), Size::Tile)
                && tile.photo.as_ref().is_none_or(|(_, version)| *version != drawn.version)
                && !drawn.pieces.is_empty()
            {
                let photos = cx.stage.group();
                for piece in &drawn.pieces {
                    let layer = cx.stage.photo(&piece.picture, piece.area.w, piece.area.h);
                    layer.move_to(Point { x: piece.area.x, y: piece.area.y }, Motion::AT_ONCE);
                    photos.add(&layer);
                }
                photos.move_to(Point { x: grid.long(AROUND), y: grid.long(AROUND) }, Motion::AT_ONCE);
                if tile.photo.is_some() {
                    photos.fade_to(0.0, Motion::AT_ONCE);
                    photos.fade_to(1.0, Motion::new(160, Curve::EVEN));
                }
                tile.layer.add(&photos);
                if let Some((before, _)) = tile.photo.replace((photos, drawn.version)) {
                    let until = cx.now + Duration::from_millis(180);
                    self.old.push((before, until));
                    cx.orders.wake_at(until);
                }
            }
        }
        if let Some(mark) = &self.mark {
            // On top of tiles that were made since.
            rail.remove(mark);
            rail.add(mark);
            let index = list.iter().position(|desk| Some(desk.id) == self.chosen).filter(|_| !self.is_new());
            if let Some(index) = index {
                mark.move_to(place(index), slide);
            }
            mark.fade_to(if index.is_some() { 1.0 } else { 0.0 }, Motion::new(140, Curve::EVEN));
        }
        rail.move_to(Point { x: -grid.long(self.first as f32 * TILE_STEP), y: 0.0 }, slide);
    }

    fn show_pill(&mut self, common: &mut Common, cx: &mut Cx) {
        if let Some(pill) = self.pill.take() {
            common.take_away(&pill);
        }
        let Some((id, _)) = self.gone else { return };
        let Some(desk) = cx.state.desks.iter().find(|desk| desk.id == id) else { return };
        let mut name: String = desk.name.chars().take(24).collect();
        if name.len() < desk.name.len() {
            name.push('…');
        }
        let words = say::removed(&name);
        let grid = common.grid;
        let area = pill(common, cx.canvas, &words);
        let style = grid.label(MESSAGE.text);
        let room = grid.long(24.0);
        let pill_area = Rect::new(room, room, area.w, area.h);
        let desk = cx.desk;
        let undo = undo_in(common, cx.canvas, pill_area);
        let layer = cx.stage.painted(cx.canvas, area.w + room * 2.0, area.h + room * 2.0, |canvas| {
            floating(canvas, pill_area, grid.long(MESSAGE.radius), desk);
            let line =
                Rect { x: pill_area.x + grid.long(MESSAGE.side), w: undo.x - pill_area.x - grid.long(MESSAGE.side), ..pill_area };
            canvas.text(&words, line, style, desk.ink);
            canvas.round(undo, grid.long(MESSAGE.radius - 2.0), desk.fill_strong);
            canvas.text(say::undo(), undo, super::centred(grid.label(MESSAGE.text)), desk.accent.mix(desk.ink, 0.25));
        });
        layer.move_to(Point { x: area.x - room, y: area.y - room }, Motion::AT_ONCE);
        layer.fade_to(0.0, Motion::AT_ONCE);
        layer.fade_to(1.0, Motion::new(160, Curve::EVEN));
        common.add_over(&layer);
        self.pill = Some(layer);
    }

    fn tidy_bin(&self) {
        self.bin.iter().for_each(|bin| bin.fade_to(0.0, Motion::AT_ONCE));
    }

    fn show_bin(&self, common: &Common) {
        let Some(bin) = &self.bin else { return };
        let index = match common.hovered.or(common.focus) {
            Some(Spot::Tile(index) | Spot::Remove(index)) => Some(index),
            _ => None,
        };
        let motion = Motion::new(110, Curve::EVEN);
        match index.and_then(|index| common.place(Spot::Remove(index))) {
            Some(place) => {
                let room = common.grid.long(12.0);
                bin.move_to(Point { x: place.area.x - room, y: place.area.y - room }, Motion::AT_ONCE);
                bin.fade_to(1.0, motion);
            }
            None => bin.fade_to(0.0, motion),
        }
    }

    // Painting.

    fn paint_side(&mut self, common: &mut Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk, state) = (common.grid, view.desk, view.state);
        let is_empty = self.chosen.is_none() && !self.is_new();
        let when = match self.desk(state) {
            _ if self.is_new() => say::putting_away().to_owned(),
            Some(put_away) => say::when_long(when::moment((put_away.id / 1000) as i64), state.now.date),
            None => say::putting_away().to_owned(),
        };
        let line = grid.area(Rect::new(SIDE.x, SIDE.y - 2.0, SIDE.w, WHEN_HEIGHT));
        canvas.text(&when, line, grid.fact(), desk.ink_soft);

        if is_empty {
            let title = grid.area(TITLE);
            canvas.text(say::no_desk(), title, grid.title(TITLE_TEXT), desk.ink);
            let area = grid.area(Rect::new(SIDE.x, TITLE.bottom() + 2.0, SIDE.w, EMPTY_LINE * 2.0));
            canvas.paragraph(say::no_desk_more(), area, grid.fact(), desk.ink_soft);
        } else {
            self.paint_words(common, canvas, view);
        }
        self.paint_list(common, canvas, view);
        self.buttons(state, |spot, look| common.button(canvas, spot, look, view));
    }

    /// The buttons at the end of the column, from left to right.
    fn buttons(&self, state: &State, mut each: impl FnMut(Spot, Look)) {
        if self.is_new() || self.chosen.is_none() {
            let off = open_windows(state).is_empty();
            if self.is_new() {
                each(Spot::Keep, Look { off, ..Look::main(say::keep()).key("Ctrl+Enter") });
                each(Spot::NeverMind, Look::new(say::never_mind()).key("Esc"));
            } else {
                each(Spot::Save, Look { off, ..Look::main(say::put_away()).key("Ctrl+N") });
            }
            return;
        }
        let (count, of) = (self.ticked(state).len(), self.desk(state).map_or(0, |desk| desk.windows.len()));
        each(Spot::LayOut, Look { off: count == 0, ..Look::main(&say::lay_out_some(count, of)).key("Enter") });
        match self.writing {
            Writing::Note(..) => each(Spot::EditNote, Look::new(say::edited()).key("Ctrl+Enter")),
            _ => each(Spot::Rename, Look::new(say::rename())),
        }
        each(Spot::Delete, Look::new(say::delete()));
    }

    /// The name and the note.
    fn paint_words(&mut self, common: &mut Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let title = grid.area(TITLE);
        let known = self.chosen.and_then(|id| view.state.desks.iter().find(|desk| desk.id == id));
        let field_line = |canvas: &mut Canvas| {
            canvas.round(Rect::new(title.x, title.bottom() + 1.0, title.w, 1.5), 0.75, desk.accent);
        };
        match &mut self.writing {
            Writing::Name(_, name) => {
                parts::edit(canvas, name, title, grid.title(TITLE_TEXT), say::name_hint(), view);
                field_line(canvas);
            }
            Writing::New { name, in_note, .. } => {
                let style = grid.title(TITLE_TEXT);
                if *in_note {
                    let words = if name.text().is_empty() { say::name_hint() } else { name.text() };
                    canvas.text(words, title, style, if name.text().is_empty() { desk.ink_faint } else { desk.ink });
                } else {
                    parts::edit(canvas, name, title, style, say::name_hint(), view);
                    field_line(canvas);
                }
            }
            _ => {
                let ground = title.inset(-grid.long(ROW_OUT), 0.0);
                common.touch(canvas, Spot::Title, ground, grid.long(USUAL.radius), view);
                let name = known.map_or("", |desk| &*desk.name);
                let (name, ink) = if name.is_empty() { (say::name_hint(), desk.ink_faint) } else { (name, desk.ink) };
                canvas.text(name, title, grid.title(TITLE_TEXT), ink);
            }
        }

        let slip = grid.area(self.plan.slip);
        let radius = grid.long(NOTE_RADIUS);
        let color = Color::rgb(if desk.theme.dark { 0x000000 } else { 0x60480A }).alpha(if desk.theme.dark { 0.4 } else { 0.2 });
        canvas.shadow(slip, radius, 3.0, color);
        canvas.round(slip, radius, desk.note);
        if common.hovered == Some(Spot::Note) && matches!(self.writing, Writing::Nothing) {
            canvas.round(slip, radius, desk.note_ink.alpha(0.05));
        }
        let (area, style) = (grid.area(self.plan.note), note_style(common));
        match &mut self.writing {
            Writing::Note(_, note) | Writing::New { note, in_note: true, .. } => {
                note.paint(canvas, area, style, NOTE_LINE, say::note_hint(), view);
                canvas.outline(slip.inset(-1.0, -1.0), radius + 1.0, FOCUS, desk.accent);
            }
            Writing::New { note, .. } => still_note(canvas, note.field.text(), area, style, desk),
            _ => still_note(canvas, known.map_or("", |desk| &*desk.note), area, style, desk),
        }
    }

    fn paint_list(&self, common: &Common, canvas: &mut Canvas, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let plan = &self.plan;
        if plan.rows.is_empty() {
            return;
        }
        let inside = plan.list;
        let sight = common.pictures.sight(self.subject());
        let is_new = self.is_new() || self.chosen.is_none();
        let draw = |canvas: &mut Canvas| {
            for (index, row) in plan.rows.iter().enumerate() {
                let y = inside.y + index as f32 * ROW - self.push;
                if y + ROW < inside.y || y > inside.bottom() {
                    continue;
                }
                let area = Rect::new(inside.x, y, inside.w, ROW);
                let spot = Spot::Window(index);
                let is_on = is_new || self.chosen.is_some_and(|id| !self.off.contains(&(id, row.window)));
                if !is_new {
                    common.touch(canvas, spot, grid.area(area.inset(-ROW_OUT, 0.0)), grid.long(USUAL.radius), view);
                }
                let icon = Rect::new(area.x, y + (ROW - ROW_ICON) / 2.0, ROW_ICON, ROW_ICON);
                let face = sight.and_then(|sight| sight.faces.get(row.window));
                canvas.faded(grid.area(icon.inset(-2.0, -2.0)), if is_on { 1.0 } else { 0.45 }, |canvas| {
                    let photo = sight.and_then(|sight| sight.icon(row.window, view.state));
                    icon_of(canvas, face, photo, grid.area(icon), view);
                });
                let right = if is_new { area.right() } else { area.right() - TICK - ROW_GAP };
                let shows = !row.hint.is_empty()
                    && (row.warm || common.hovered == Some(spot) || common.focus == Some(spot) || row.always());
                let hint = if shows { grid.width(canvas, row.hint, grid.small()) + ROW_GAP } else { 0.0 };
                if shows {
                    let place = Rect::new(right - hint + ROW_GAP, y, hint, ROW);
                    canvas.text(row.hint, grid.area(place), grid.small(), if row.warm { desk.warm } else { desk.ink_soft });
                }
                let words = Rect::new(icon.right() + ROW_GAP, y, right - hint - icon.right() - ROW_GAP - 2.0, ROW);
                let ink = if is_on { desk.ink } else { desk.ink_faint };
                canvas.text(&row.words, grid.area(words), grid.body(), ink);
                if !is_new {
                    let place = Rect::new(area.right() - TICK, y + (ROW - TICK) / 2.0, TICK, TICK);
                    tick(canvas, grid.area(place), is_on, desk);
                }
            }
        };
        if plan.push > 0.0 {
            let above = (self.push / 2.0).min(SOFT_END);
            let below = ((plan.push - self.push) / 2.0).min(SOFT_END);
            canvas.soft_ends(grid.area(inside.inset(-ROW_OUT, 0.0)), grid.long(above), grid.long(below), draw);
        } else {
            draw(canvas);
        }
    }
}

impl Row {
    /// What will be missing afterwards is said without asking.
    fn always(&self) -> bool {
        self.hint != say::exact()
    }
}

/// The box behind a window, as in all lists of Tsuta.
fn tick(canvas: &mut Canvas, area: Rect, on: bool, desk: &theme::Desk) {
    let radius = area.w * 0.3;
    if on {
        canvas.round(area, radius, desk.chosen);
        sign(canvas, Icon::Check, area.centered(area.w * 0.72, area.h * 0.72), desk.chosen_ink);
    } else {
        canvas.outline(area.inset(0.7, 0.7), radius - 0.7, 1.4, desk.ink_faint);
    }
}

fn note_style(common: &Common) -> Style {
    Style { weight: Weight::Medium, ..common.grid.body() }
}

fn still_note(canvas: &mut Canvas, words: &str, area: Rect, style: Style, desk: &theme::Desk) {
    let step = style.size * NOTE_LINE;
    if words.is_empty() {
        canvas.text(say::note_hint(), Rect { h: step, ..area }, style, desk.note_soft);
        return;
    }
    let room = ((area.h + 1.0) / step).floor().max(1.0) as usize;
    let lines = wrapped(canvas, words, area.w - 4.0, style);
    for (index, range) in lines.iter().take(room).enumerate() {
        // The last line that finds room takes the rest and is cut with dots.
        let is_last = index + 1 == room && lines.len() > room;
        let line = if is_last { words[range.start..].replace('\n', " ") } else { words[range.clone()].trim_end().to_owned() };
        canvas.text(&line, Rect::new(area.x, area.y + index as f32 * step, area.w, step), style, desk.note_ink);
    }
}

/// The small picture in front of a window or a file.
pub fn icon_of(
    canvas: &mut Canvas,
    face: Option<&Face>,
    photo: Option<&std::sync::Arc<trellis_files::api::Picture>>,
    area: Rect,
    view: &View,
) {
    let desk = view.desk;
    let Some(face) = face else { return };
    match (face.kind, photo, face.icon.as_ref().or(view.state.icon(&face.app))) {
        (Kind::Folder, ..) => canvas.emblem(Emblem::Folder(Tone::Jade), area, 1.0),
        (Kind::Notes, ..) => {
            let pen = if desk.theme.dark { PEN.1 } else { PEN.0 };
            sign(
                canvas,
                Icon::Edit,
                Rect { w: area.w * 0.9, ..area.centered(area.w * 0.9, area.h * 0.9) }.moved(-area.w * 0.05, 0.0),
                pen,
            );
        }
        (Kind::Photo, Some(photo), _) => canvas.picture(photo, area, area.w / 6.0, 1.0),
        (_, _, Some(icon)) => canvas.picture(icon, area.centered(area.w * 0.96, area.h * 0.96), 0.0, 1.0),
        (_, Some(photo), None) => canvas.picture(photo, area, 0.0, 1.0),
        (Kind::Explorer, None, None) => canvas.emblem(Emblem::Folder(Tone::Ginkgo), area, 1.0),
        (kind, None, None) => {
            let icon = match kind {
                Kind::Photo => Icon::Photo,
                Kind::Paper => Icon::Document,
                Kind::Table => Icon::Sheet,
                Kind::Slides => Icon::Slides,
                Kind::Code => Icon::Code,
                Kind::Page => Icon::Page,
                _ => Icon::Program,
            };
            sign(canvas, icon, area.inset(area.w * 0.06, area.h * 0.06), desk.ink_soft);
        }
    }
}

/// The outline and the words of a desk in the row. Its picture is a layer above.
fn tile(canvas: &mut Canvas, (name, then): &(String, String), common: &Common, view: &View) {
    let (grid, colors) = (common.grid, view.desk);
    let long = |length: f32| grid.long(length);
    let picture = Rect::new(long(AROUND), long(AROUND), long(TILE.0), long(TILE.1));
    let radius = long(PICTURE_RADIUS);
    canvas.round(picture, radius, colors.fill_strong);
    picture_line(canvas, picture, radius, colors);
    let line = |y: f32, height: f32| Rect::new(picture.x, picture.bottom() + long(y), picture.w, long(height));
    let name = if name.is_empty() { say::name_hint() } else { name };
    canvas.text(name, line(TILE_NAME_GAP, TILE_NAME_LINE), grid.strong(), colors.ink);
    canvas.text(then, line(TILE_NAME_GAP + TILE_NAME_LINE, TILE_TIME_LINE), grid.small(), colors.ink_soft);
}

fn pill(common: &Common, canvas: &mut Canvas, words: &str) -> Rect {
    let grid = common.grid;
    let width = canvas.width(words, grid.label(MESSAGE.text))
        + undo_width(common, canvas)
        + grid.long(MESSAGE.side * 2.0 + MESSAGE_EDGE)
        + 4.0;
    let middle = grid.point(BIG.center().x, BIG.bottom() - MESSAGE.height - 12.0);
    Rect::new(middle.x - width / 2.0, middle.y, width, grid.long(MESSAGE.height))
}

fn undo_width(common: &Common, canvas: &mut Canvas) -> f32 {
    canvas.width(say::undo(), common.grid.label(MESSAGE.text)) + common.grid.long(USUAL.side * 2.0)
}

fn undo_in(common: &Common, canvas: &mut Canvas, pill: Rect) -> Rect {
    let (width, edge) = (undo_width(common, canvas), common.grid.long(MESSAGE_EDGE));
    Rect::new(pill.right() - width - edge, pill.y + edge, width, pill.h - edge * 2.0)
}

/// Windows that would be put away now, with their program.
fn open_windows(state: &State) -> Vec<(&crate::state::App, &crate::state::Open)> {
    state.apps.iter().flat_map(|app| app.windows.iter().filter(|window| window.here).map(move |window| (app, window))).collect()
}

fn present(state: &State) -> Sight {
    let face = |(app, window): (&crate::state::App, &crate::state::Open)| {
        let used = crate::state::Used { name: title_of(app, window), app: app.key.clone(), ..Default::default() };
        let icon = app.icon.clone().or_else(|| state.icon(&app.key).cloned());
        Face { icon, window: window.id.0, minimized: window.minimized, ..Face::of_used(&used) }
    };
    let mut faces: Vec<Face> = open_windows(state).into_iter().map(face).collect();
    let drawn = faces::scattered(&mut faces, 4);
    let boards = vec![faces::Board { size: (1600.0, 900.0), area: Rect::new(0.0, 0.0, 1600.0, 900.0) }];
    let scene = if state.dark { Scene::Crossing } else { Scene::Hill };
    Sight::new(faces, drawn, boards, scene, state.now)
}

fn title_of(app: &crate::state::App, window: &crate::state::Open) -> String {
    let clean = names::clean(&window.title, &app.key);
    if clean.is_empty() { app.name.clone() } else { clean }
}

impl Half for Desks {
    fn layers(&mut self, common: &mut Common, cx: &mut Cx) {
        let grid = common.grid;
        (self.big, self.shown, self.ground, self.pill) = (None, None, None, None);
        self.lens = None;
        self.pieces.clear();
        self.tiles.clear();
        self.old.clear();
        common.pictures.shape(Size::Large, Shape { width: grid.long(BIG.w), radius: grid.long(PICTURE_RADIUS), apart: true });
        common.pictures.shape(Size::Tile, Shape { width: grid.long(TILE.0), radius: grid.long(PICTURE_RADIUS), apart: false });

        let ground = cx.stage.group();
        common.add_over(&ground);
        self.ground = Some(ground);
        let strip = cx.stage.group();
        let edge = grid.long(AROUND);
        strip.size_to(
            grid.long(COLUMNS as f32 * TILE_STEP - TILE_GAP + AROUND * 2.0),
            grid.long(TILE.1 + AROUND + TILE_WORDS + 2.0),
            Motion::AT_ONCE,
        );
        strip.cut_to([0.0; 4], Motion::AT_ONCE);
        let corner = grid.point(BIG.x, TILES);
        strip.move_to(Point { x: corner.x - edge, y: corner.y - edge }, Motion::AT_ONCE);
        let rail = cx.stage.group();
        strip.add(&rail);
        rail.move_to(Point { x: -grid.long(self.first as f32 * TILE_STEP), y: 0.0 }, Motion::AT_ONCE);
        common.add_over(&strip);
        self.rail = Some(rail);
        (self.mark, self.bin) = (None, None);
        self.renew(common, cx);
    }

    fn opened(&mut self, common: &mut Common, cx: &mut Cx) {
        self.laying = None;
        if let Some(lens) = self.lens.take() {
            // The picture has grown out of its place, a new one takes it.
            common.take_away(&lens);
            (self.big, self.shown) = (None, None);
        }
        if matches!(self.writing, Writing::Nothing) {
            self.push = 0.0;
        }
        self.settle(cx.state);
        if self.subject() == Subject::Present {
            common.pictures.revisit(|| present(cx.state));
        }
        self.renew(common, cx);
    }

    fn far(&self) -> Vec<Spot> {
        (0..self.plan.tiles).map(Spot::Remove).collect()
    }

    fn left(&mut self, common: &mut Common, cx: &mut Cx) {
        self.save(cx);
        self.forget_gone(cx);
        self.show_pill(common, cx);
        self.tidy_bin();
    }

    fn arrange(&mut self, common: &mut Common, canvas: &mut Canvas, view: &View) {
        self.settle(view.state);
        let (grid, state) = (common.grid, view.state);
        let is_new = self.is_new();
        let is_empty = self.chosen.is_none() && !is_new;
        let mut plan = Plan { tiles: self.list(state).len(), ..Plan::default() };

        // The windows, the largest first and those that were minimized at the end.
        if is_new || is_empty {
            let row = |(window, (app, open)): (usize, (&crate::state::App, &crate::state::Open))| Row {
                window,
                words: title_of(app, open),
                hint: "",
                warm: false,
            };
            plan.rows = open_windows(state).into_iter().enumerate().map(row).collect();
        } else if let Some(desk) = self.desk(state) {
            let sight = common.pictures.sight(Subject::Desk(desk.id));
            let mut order: Vec<usize> = (0..desk.windows.len()).collect();
            order.sort_by_key(|index| {
                let place = &desk.windows[*index].place;
                let frame = if place.stand == Stand::Maximized { place.monitor.work } else { place.frame };
                let area = i64::from(frame.width()) * i64::from(frame.height());
                (place.stand == Stand::Minimized, std::cmp::Reverse(area))
            });
            for index in order {
                let window = &desk.windows[index];
                let face = Face::of_window(window);
                let is_missing = sight.is_some_and(|sight| sight.is_missing(index));
                let is_folder = matches!(window.what, Opened::Folder(_) | Opened::Trellis(_))
                    && !face.name.contains(say::folder_words().trim());
                let words = if is_folder { format!("{}{}", face.name, say::folder_words()) } else { face.name };
                let hint = match window.certainty {
                    _ if is_missing => say::missing(),
                    // Notes of Tsuta are always there.
                    Certainty::ProgramOnly if face.kind == Kind::Notes => say::exact(),
                    known => say::certainty(known),
                };
                plan.rows.push(Row { window: index, words, hint, warm: is_missing });
            }
        }

        // What is asked first lies on top.
        if let Some((id, _)) = self.gone
            && let Some(desk) = state.desks.iter().find(|desk| desk.id == id)
        {
            let mut name: String = desk.name.chars().take(24).collect();
            if name.len() < desk.name.len() {
                name.push('…');
            }
            let area = pill(common, canvas, &say::removed(&name));
            let undo = undo_in(common, canvas, area);
            common.put(Spot::Undo, undo, grid.long(MESSAGE.radius - 2.0), format!("{}, {}", say::undo(), name), Role::Button);
        }

        if !is_empty && !is_new {
            let save = Look::new(say::put_away()).with(Icon::Plus);
            common.add_before(canvas, Spot::Save, (RIGHT, HEAD - USUAL.height / 2.0), save);
        }
        if !is_empty {
            let title = match &self.writing {
                Writing::Name(_, name) | Writing::New { name, .. } => Role::Field(name.text().to_owned()),
                _ => Role::Button,
            };
            let name = self.desk(state).map_or(String::new(), |desk| desk.name.clone());
            let words = if title == Role::Button { format!("{name}, {}", say::name()) } else { say::name_hint().to_owned() };
            common.put(Spot::Title, grid.area(TITLE), grid.long(USUAL.radius), words, title);

            let note = match &self.writing {
                Writing::Note(_, note) | Writing::New { note, .. } => note.field.text().to_owned(),
                _ => self.desk(state).map_or(String::new(), |desk| desk.note.clone()),
            };
            let style = note_style(common);
            let step = style.size * NOTE_LINE / grid.part;
            let lines = wrapped(canvas, &note, grid.long(NOTE_WIDTH) - 4.0, style).len();
            let room = BUTTONS - LIST_GAP - NOTE;
            let least = LIST_GAP + ROW * plan.rows.len().min(5) as f32;
            let most = (((room - least - NOTE_TOP * 2.0) / step).floor().max(1.0) as usize).max(NOTE_LINES);
            let writes = matches!(self.writing, Writing::Note(..) | Writing::New { .. });
            let lines = lines.max(if writes { 2 } else { 1 }).min(most) as f32;
            plan.slip = Rect::new(SIDE.x, NOTE, SIDE.w, NOTE_TOP * 2.0 + lines * step);
            plan.note = Rect::new(SIDE.x + NOTE_SIDE, NOTE + NOTE_TOP, NOTE_WIDTH, lines * step);
            let role = if writes { Role::Field(note.clone()) } else { Role::Button };
            let words = if note.is_empty() { say::write_note().to_owned() } else { format!("{}, {note}", say::note()) };
            common.put(Spot::Note, grid.area(plan.slip), grid.long(NOTE_RADIUS), words, role);
        }

        let top = if is_empty {
            {
                let lines = (grid.width(canvas, say::no_desk_more(), grid.fact()) / SIDE.w).ceil().clamp(1.0, 2.0);
                TITLE.bottom() + EMPTY_LINE * lines + LIST_GAP * 1.5
            }
        } else {
            plan.slip.bottom() + LIST_GAP
        };
        let whole = ROW * plan.rows.len() as f32;
        let height = whole.min(BUTTONS - LIST_GAP - top);
        plan.list = Rect::new(SIDE.x, top, SIDE.w, height);
        plan.push = (whole - height).max(0.0);
        self.push = self.push.clamp(0.0, plan.push);
        if !is_new && !is_empty {
            for (index, row) in plan.rows.iter().enumerate() {
                let y = top + index as f32 * ROW - self.push;
                let wide = plan.list.inset(-ROW_OUT, 0.0);
                let area = Rect::new(wide.x, y, wide.w, ROW).overlap(wide);
                if area.h > 12.0 {
                    let is_on = self.chosen.is_some_and(|id| !self.off.contains(&(id, row.window)));
                    let name = format!("{}, {}", row.words, row.hint);
                    common.put(Spot::Window(index), grid.area(area), grid.long(USUAL.radius), name, Role::Switch(is_on));
                }
            }
        }

        let mut x = SIDE.x;
        self.buttons(state, |spot, look| x += common.add(canvas, spot, (x, BUTTONS), look) + USUAL_GAP);

        let tile = |column: usize| Rect::new(BIG.x + column as f32 * TILE_STEP, TILES, TILE.0, TILE.1);
        for (index, desk) in self.list(state).iter().enumerate().skip(self.first).take(COLUMNS) {
            let area = tile(index - self.first);
            let bin = Rect::new(area.right() - BIN - 6.0, area.y + 6.0, BIN, BIN);
            let name = format!("{}, {}", desk.name, say::remove());
            common.put(Spot::Remove(index), grid.area(bin), grid.long(TILE_MARK * 3.0), name, Role::Button);
            let name = format!("{}, {}", desk.name, say::when_short(when::moment((desk.id / 1000) as i64), state.now.date));
            let area = Rect { h: area.h + TILE_WORDS, ..area };
            common.put(
                Spot::Tile(index),
                grid.area(area),
                grid.long(PICTURE_RADIUS),
                name,
                Role::Entry(Some(desk.id) == self.chosen),
            );
        }
        plan.plus = tile(plan.tiles.min(COLUMNS));
        let area = Rect { h: TILE.1 + TILE_WORDS, ..plan.plus };
        common.put(Spot::New, grid.area(area), grid.long(PICTURE_RADIUS), say::new_desk(), Role::Button);
        // The arrows stand in the edges beside the row.
        for (spot, x, name, shows) in [
            (Spot::Newer, 0.0, say::earlier_desks(), self.first > 0),
            (Spot::Older, RIGHT, say::later_desks(), self.first + COLUMNS < plan.tiles),
        ] {
            if shows {
                let area = Rect::new(x, TILES, SIDE_EDGE, TILE.1).inset(1.0, 0.0);
                common.put(spot, grid.area(area), grid.long(TILE_MARK * 3.0), name, Role::Button);
            }
        }
        self.plan = plan;
    }

    fn paint(&mut self, common: &mut Common, canvas: &mut Canvas, area: Rect, view: &View) {
        let (grid, desk) = (common.grid, view.desk);
        let is_near = |part: Rect| !grid.area(part).overlap(area).is_empty();
        if is_near(Rect::new(SIDE.x, 0.0, SIDE.w, TOP)) {
            common.button(canvas, Spot::Save, Look::new(say::put_away()).with(Icon::Plus), view);
        }
        if is_near(BIG.inset(-2.0, -2.0)) {
            let (picture, radius) = (grid.area(BIG), grid.long(PICTURE_RADIUS));
            canvas.round(picture, radius, desk.fill_strong);
            picture_line(canvas, picture, radius, desk);
        }
        if is_near(SIDE.inset(-ROW_OUT, -2.0)) {
            self.paint_side(common, canvas, view);
        }
        let plus = self.plan.plus;
        if is_near(Rect { h: TILE.1 + TILE_WORDS, ..plus }.inset(-4.0, -4.0)) {
            let place = grid.area(plus);
            let radius = grid.long(PICTURE_RADIUS);
            canvas.round(place, radius, desk.theme.hover);
            common.touch(canvas, Spot::New, place, radius, view);
            if self.is_new() {
                canvas.outline(place.inset(-1.0, -1.0), radius + 1.0, TILE_MARK, desk.accent);
            } else {
                picture_line(canvas, place, radius, desk);
            }
            let is_on = common.hovered == Some(Spot::New) || self.is_new();
            let ink = if is_on { desk.ink } else { desk.ink_soft };
            sign(canvas, Icon::Plus, place.centered(grid.long(PLUS), grid.long(PLUS)), ink);
            let line = |y: f32, height: f32| grid.area(Rect::new(plus.x, plus.bottom() + y, plus.w, height));
            canvas.text(say::new_desk(), line(TILE_NAME_GAP, TILE_NAME_LINE), grid.strong(), desk.ink);
            let count = open_windows(view.state).len();
            canvas.text(
                &say::open_windows(count),
                line(TILE_NAME_GAP + TILE_NAME_LINE, TILE_TIME_LINE),
                grid.small(),
                desk.ink_soft,
            );
        }
        if is_near(Rect::new(0.0, TILES, WINDOW.0, TILE.1)) {
            common.small_button(canvas, Spot::Newer, Icon::Left, ARROW, view);
            common.small_button(canvas, Spot::Older, Icon::Right, ARROW, view);
        }
    }

    fn press(&mut self, spot: Spot, common: &mut Common, cx: &mut Cx) {
        match spot {
            Spot::Title | Spot::Rename if matches!(self.writing, Writing::Nothing) => self.write_name(common, cx),
            Spot::Note if matches!(self.writing, Writing::Nothing) => self.write_note(common, cx),
            Spot::Window(row) => self.toggle(row, common, cx),
            Spot::LayOut => self.lay_out(common, cx),
            Spot::EditNote if matches!(self.writing, Writing::Note(..)) => {
                self.save(cx);
                cx.orders.repaint();
            }
            Spot::Delete => self.chosen.into_iter().for_each(|id| self.remove(id, common, cx)),
            Spot::Tile(index) => self.choose(index, common, cx),
            Spot::Remove(index) => {
                if let Some(id) = self.list(cx.state).get(index).map(|desk| desk.id) {
                    self.remove(id, common, cx);
                }
            }
            Spot::New | Spot::Save if !self.is_new() => self.begin(common, cx),
            Spot::Newer => {
                self.first = self.first.saturating_sub(COLUMNS);
                self.renew(common, cx);
            }
            Spot::Older => {
                self.first += COLUMNS;
                self.renew(common, cx);
            }
            Spot::Keep => self.keep(common, cx),
            Spot::NeverMind => self.give_up(common, cx),
            Spot::Undo => {
                self.undo(common, cx);
            }
            _ => {}
        }
    }

    fn grab(&mut self, at: Point, spot: Option<Spot>, _: &mut Common, cx: &mut Cx) -> bool {
        // A press beside what is being written keeps it.
        let stays = match (&self.writing, spot) {
            (Writing::Nothing | Writing::New { .. }, _) => true,
            (Writing::Note(..), spot) => matches!(spot, Some(Spot::Note | Spot::EditNote)),
            (Writing::Name(..), spot) => spot == Some(Spot::Title),
        };
        if !stays {
            self.save(cx);
            cx.orders.repaint();
        }
        match (&mut self.writing, spot) {
            (Writing::Note(_, note), Some(Spot::Note)) => note.point_to(at),
            (Writing::New { note, in_note, .. }, Some(Spot::Note)) => {
                *in_note = true;
                note.point_to(at);
                cx.orders.repaint();
            }
            (Writing::New { in_note, .. }, Some(Spot::Title)) => {
                *in_note = false;
                cx.orders.repaint();
            }
            (Writing::Name(..), Some(Spot::Title)) => {}
            _ => return false,
        }
        self.pressed = true;
        true
    }

    fn drag(&mut self, at: Point, _: &mut Common, _: &mut Cx) {
        if let Writing::Note(_, note) | Writing::New { note, in_note: true, .. } = &mut self.writing {
            note.point_to(at);
        }
    }

    /// The windows in the large picture can be pressed as well.
    fn beyond(&self, at: Point, common: &Common) -> Option<Spot> {
        let Subject::Desk(_) = self.subject() else { return None };
        let picture = common.grid.area(BIG);
        if !picture.contains(at) || self.laying.is_some() {
            return None;
        }
        let sight = common.pictures.sight(self.subject())?;
        let unit = picture.w / 1600.0;
        let holds = |index: &&usize| {
            let face = &sight.faces[**index];
            let Some(board) = sight.boards.get(face.board) else { return false };
            let grow = board.area.w / board.size.0 * unit;
            let (x, y) = (picture.x + board.area.x * unit, picture.y + board.area.y * unit);
            let area = Rect::new(x + face.frame.x * grow, y + face.frame.y * grow, face.frame.w * grow, face.frame.h * grow);
            !face.minimized && area.contains(at)
        };
        let window = *sight.drawn.iter().find(holds)?;
        self.plan.rows.iter().position(|row| row.window == window).map(Spot::Window)
    }

    fn touched(&mut self, common: &mut Common, _: &mut Cx) {
        self.show_bin(common);
    }

    fn double(&mut self, spot: Spot, common: &mut Common, cx: &mut Cx) {
        if matches!(spot, Spot::Tile(_)) {
            self.lay_out(common, cx);
        }
    }

    fn wheel(&mut self, at: Point, by: f32, common: &mut Common, cx: &mut Cx) {
        let grid = common.grid;
        if grid.area(self.plan.list).contains(at) && self.plan.push > 0.0 {
            let before = self.push;
            self.push = (self.push - by * ROW).clamp(0.0, self.plan.push);
            if self.push != before {
                cx.orders.repaint_area(grid.area(self.plan.list.inset(-ROW_OUT, 0.0)));
            }
        } else if at.y > grid.point(0.0, TILES - 20.0).y {
            let most = self.plan.tiles.saturating_sub(COLUMNS);
            let step = if by.abs() < 0.3 { 0 } else { 1 };
            let first = if by > 0.0 { self.first.saturating_sub(step) } else { (self.first + step).min(most) };
            if first != self.first {
                self.first = first;
                self.renew(common, cx);
            }
        }
    }

    fn key(&mut self, key: Key, mods: Mods, common: &mut Common, cx: &mut Cx) -> bool {
        if self.laying.is_some() {
            return true;
        }
        match (&mut self.writing, key) {
            (Writing::Nothing, _) => {}
            (Writing::Note(..) | Writing::Name(..), Key::Escape) => {
                self.writing = Writing::Nothing;
                cx.orders.repaint();
                return true;
            }
            (Writing::New { .. }, Key::Escape) => {
                self.give_up(common, cx);
                return true;
            }
            (Writing::New { .. }, Key::Enter) if mods.ctrl => {
                self.keep(common, cx);
                return true;
            }
            (Writing::Note(..), Key::Enter) if mods.ctrl => {
                self.save(cx);
                cx.orders.repaint();
                return true;
            }
            (Writing::Name(..), Key::Enter | Key::Tab) | (Writing::Note(..), Key::Tab) => {
                self.save(cx);
                cx.orders.repaint();
                return key == Key::Enter;
            }
            (Writing::New { in_note, .. }, Key::Tab) if !mods.ctrl => {
                *in_note = !*in_note;
                cx.orders.repaint();
                return true;
            }
            (Writing::New { in_note, .. }, Key::Enter) if !*in_note => {
                *in_note = true;
                cx.orders.repaint();
                return true;
            }
            (Writing::Note(_, note) | Writing::New { note, in_note: true, .. }, _) => {
                let used = note.key(key, mods);
                if used {
                    cx.orders.repaint_area(common.grid.area(SIDE));
                }
                return used;
            }
            _ => return false,
        }
        let list = self.list(cx.state);
        let place = list.iter().position(|desk| Some(desk.id) == self.chosen).unwrap_or(0);
        let count = list.len();
        match key {
            Key::Left | Key::Right | Key::Home | Key::End if count > 0 && !mods.ctrl => {
                let next = match key {
                    Key::Left => place.saturating_sub(1),
                    Key::Right => (place + 1).min(count - 1),
                    Key::Home => 0,
                    _ => count - 1,
                };
                if matches!(common.focus, Some(Spot::Tile(_))) {
                    common.focus = None;
                    common.show_focus(cx);
                }
                self.choose(next, common, cx);
            }
            Key::Up | Key::Down if !self.plan.rows.is_empty() && self.chosen.is_some() => {
                let last = self.plan.rows.len() - 1;
                let next = match common.focus {
                    Some(Spot::Window(row)) if key == Key::Up => row.saturating_sub(1),
                    Some(Spot::Window(row)) => (row + 1).min(last),
                    _ if key == Key::Up => last,
                    _ => 0,
                };
                // The row comes into sight before the outline goes there.
                let top = next as f32 * ROW;
                let height = self.plan.list.h;
                self.push = self.push.min(top).max(top + ROW - height).clamp(0.0, self.plan.push);
                self.arrange_again(common, cx);
                common.focus = Some(Spot::Window(next));
                common.show_focus(cx);
                cx.orders.repaint_area(common.grid.area(self.plan.list.inset(-ROW_OUT, 0.0)));
            }
            Key::Enter if common.focus.is_none() && count > 0 => self.lay_out(common, cx),
            Key::Delete => {
                if let Some(id) = self.chosen {
                    self.remove(id, common, cx);
                }
            }
            Key::Function(2) => self.write_name(common, cx),
            Key::Letter('E') if mods.ctrl => self.write_note(common, cx),
            Key::Letter('N') if mods.ctrl => self.begin(common, cx),
            Key::Letter('Z') if mods.ctrl => return self.undo(common, cx),
            _ => return false,
        }
        true
    }

    fn field(&mut self) -> Option<&mut TextField> {
        match &mut self.writing {
            Writing::Nothing => None,
            Writing::Note(_, note) | Writing::New { note, in_note: true, .. } => Some(&mut note.field),
            Writing::Name(_, name) | Writing::New { name, .. } => Some(name),
        }
    }

    fn edited(&mut self, common: &mut Common, cx: &mut Cx) {
        cx.orders.repaint_area(common.grid.area(SIDE.inset(-ROW_OUT, -2.0)));
    }

    fn changed(&mut self, what: What, common: &mut Common, cx: &mut Cx) {
        match what {
            What::Desks => {
                if self.waiting.is_some_and(|before| cx.state.desks.len() > before) {
                    self.waiting = None;
                    self.chosen = cx.state.desks.iter().map(|desk| desk.id).max();
                    if let Some(id) = self.chosen {
                        common.pictures.saved(id);
                    }
                    self.first = 0;
                }
                self.renew(common, cx);
            }
            What::Windows if self.subject() == Subject::Present => {
                common.pictures.revisit(|| present(cx.state));
                self.renew(common, cx);
            }
            What::Windows => {
                let plus = Rect { h: TILE.1 + TILE_WORDS, ..self.plan.plus };
                cx.orders.repaint_area(common.grid.area(plus));
            }
            _ => {}
        }
    }

    fn drawn(&mut self, common: &mut Common, cx: &mut Cx) {
        if self.laying.is_none() {
            self.show_big(common, cx);
        }
        self.show_tiles(common, cx);
    }

    fn woke(&mut self, common: &mut Common, cx: &mut Cx) {
        let now = cx.now;
        self.old.retain(|(layer, until)| {
            if now < *until {
                cx.orders.wake_at(*until);
                return true;
            }
            if let Some(ground) = &self.ground {
                ground.remove(layer);
            }
            self.tiles.values().for_each(|tile| tile.layer.remove(layer));
            false
        });
        if let Some(until) = self.laying {
            if now >= until {
                self.laying = None;
                self.shown = None;
                cx.orders.close();
            } else {
                cx.orders.wake_at(until);
            }
        }
        if let Some((_, until)) = self.gone {
            if now >= until {
                self.forget_gone(cx);
                self.show_pill(common, cx);
            } else {
                cx.orders.wake_at(until);
            }
        }
    }

    fn demo(&mut self, step: &str, common: &mut Common, cx: &mut Cx) -> bool {
        match step {
            "new" => self.begin(common, cx),
            "note" => self.write_note(common, cx),
            _ => return false,
        }
        true
    }
}

impl Desks {
    fn arrange_again(&mut self, common: &mut Common, cx: &mut Cx) {
        common.begin(cx.canvas, &cx.view);
        self.arrange(common, cx.canvas, &cx.view);
    }
}
