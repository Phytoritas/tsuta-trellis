//! 한 줄 찾기. One line that finds files, folders and programs while it is written, counts, makes appointments and
//! carries out what the program can do.
//!
//! The panes are painted once and lie below. Every visible row is a small picture of its own in a band that Windows
//! moves, so scrolling paints only the rows that come into sight. The line, the side and the examples are painted
//! into the window.

mod icons;
mod line;
mod rows;
mod side;

use crate::panel::*;
use crate::parts::bold;
use crate::state::{Command, State, What};
use crate::words::{self, either};
use crate::{deeds, parts};
use icons::Icons;
use rows::{Face, List, Row, Sign};
use std::any::Any;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellis_files::api::ThumbnailKey;
use tsuta_index::{Answer, Hit, Kind, Reading};
use tsuta_shell::windows::Thumbnail;
use tsuta_ui::canvas::{Align, Canvas, Keep, Style, Weight};
use tsuta_ui::desk::Ground;
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::text_field::TextField;
use tsuta_ui::theme::Desk;
use windows::Win32::UI::Input::Ime::{CPS_COMPLETE, ImmGetContext, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR};

/// Every size, distance, radius and strength of the screen, in device independent pixels. The whole screen gets
/// tighter by changing only this. Rows lower than 48 show their two texts beside each other.
struct Layout {
    /// The most the pane takes, and the part of the free height above it.
    pane: (f32, f32),
    lift: f32,
    pane_radius: f32,
    /// The bright line around the panes, and how far down the light on it reaches.
    rim: f32,
    rim_reach: f32,
    /// The examples below the pane.
    tip: f32,
    tip_gap: f32,
    tip_pad: f32,
    tip_icon: f32,
    tip_text: f32,
    /// The line. Its height reaches from the upper edge of the pane.
    line: f32,
    line_left: f32,
    line_right: f32,
    line_icon: f32,
    letters: f32,
    /// Added to every space between words.
    words_apart: f32,
    /// The marks behind the words that were read, 0 leaves out their ground.
    word: f32,
    word_side: f32,
    word_radius: f32,
    word_ground: f32,
    /// The chips below, with their distance from the upper edge of the pane.
    chips: f32,
    chip_left: f32,
    chip: f32,
    chip_radius: f32,
    chip_pad: f32,
    chip_icon: f32,
    chip_text: f32,
    chip_cut: f32,
    chip_ground: f32,
    /// The green stems between words and chips, and their width when there are many.
    stem: f32,
    stem_crowded: f32,
    stem_flare: f32,
    stem_turn: f32,
    /// Upper end of the list and the side.
    low: f32,
    list_left: f32,
    list: f32,
    /// Free room below the last row.
    list_end: f32,
    row: f32,
    row_radius: f32,
    row_pad: f32,
    row_gap: f32,
    row_title: f32,
    row_small: f32,
    /// A heading, and the room above one that is not the first.
    head: f32,
    head_apart: f32,
    head_text: f32,
    /// Two lines for finding nothing.
    nothing: f32,
    photo: (f32, f32),
    photo_radius: f32,
    row_folder: f32,
    row_icon: f32,
    row_sign: f32,
    /// The side, measured from the left, right and lower edge of the pane.
    side_left: f32,
    side_right: f32,
    side_bottom: f32,
    see_radius: f32,
    see_icon: f32,
    name: f32,
    fact: f32,
    button: f32,
    button_above: f32,
    button_radius: f32,
    button_text: f32,
    /// How strongly the boxes inside the pane are filled, 0 leaves only what is in them.
    grounds: f32,
    /// The largest digits of a result, and the day of an appointment with the height of its hours.
    result: f32,
    day: f32,
    hour: f32,
    /// Beside the lines of the hours, for their names.
    hour_left: f32,
}

const L: Layout = Layout {
    pane: (1060.0, 640.0),
    lift: 0.447,
    pane_radius: 10.0,
    rim: 1.0,
    rim_reach: 10.0,
    tip: 48.0,
    tip_gap: 16.0,
    tip_pad: 18.0,
    tip_icon: 21.0,
    tip_text: 15.5,
    line: 100.0,
    line_left: 87.0,
    line_right: 34.0,
    line_icon: 33.0,
    letters: 36.0,
    words_apart: 15.0,
    word: 54.0,
    word_side: 9.0,
    word_radius: 8.0,
    word_ground: 1.0,
    chips: 120.0,
    chip_left: 77.0,
    chip: 40.0,
    chip_radius: 9.0,
    chip_pad: 14.0,
    chip_icon: 16.0,
    chip_text: 15.5,
    chip_cut: 28.0,
    chip_ground: 1.0,
    stem: 10.0,
    stem_crowded: 6.0,
    stem_flare: 6.0,
    stem_turn: 8.0,
    low: 180.0,
    list_left: 20.0,
    list: 362.0,
    list_end: 28.0,
    row: 66.0,
    row_radius: 9.0,
    row_pad: 12.0,
    row_gap: 15.0,
    row_title: 16.0,
    row_small: 13.5,
    head: 28.0,
    head_apart: 12.0,
    head_text: 14.0,
    nothing: 112.0,
    photo: (72.0, 50.0),
    photo_radius: 5.0,
    row_folder: 38.0,
    row_icon: 32.0,
    row_sign: 23.0,
    side_left: 406.0,
    side_right: 24.0,
    side_bottom: 22.0,
    see_radius: 9.0,
    see_icon: 96.0,
    name: 25.0,
    fact: 14.5,
    button: 44.0,
    button_above: 15.0,
    button_radius: 9.0,
    button_text: 15.0,
    grounds: 1.0,
    result: 128.0,
    day: 118.0,
    hour: 62.0,
    hour_left: 84.0,
};

/// Hits of the first answer, and the most that are ever listed.
const FIRST: usize = 60;
const MOST: usize = 5_000;
/// The letter waits so long for its results, so that both appear in one picture.
const TOGETHER: Duration = Duration::from_millis(8);
/// Somebody who goes through the list quickly does not want to see every file.
const CALM: Duration = Duration::from_millis(60);
const AGAIN: Duration = Duration::from_millis(400);
/// The colour of every folder on this screen.
const FOLDER: Emblem = Emblem::Folder(Tone::Rain);

/// Something that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    Row(usize),
    /// Takes a part of the line away.
    Cut(usize),
    Act(Act),
    Tip(usize),
    Bar,
}

/// What can be done with the chosen row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Open,
    /// The folder of a file, or another window of a program.
    Beside,
    CopyPath,
}

/// Where everything is.
struct Places {
    pane: Rect,
    tips: [Rect; 3],
    /// The part of the list that can be seen.
    list: Rect,
    side: Rect,
}

impl Places {
    fn of(area: Rect) -> Places {
        let all = parts::inner(area);
        let pane = Rect { h: all.h - L.tip - L.tip_gap, ..all };
        let width = (pane.w - 24.0) / 3.0;
        let tip = |index: usize| Rect::new(pane.x + index as f32 * (width + 12.0), pane.bottom() + L.tip_gap, width, L.tip);
        let list = Rect::new(pane.x + L.list_left, pane.y + L.low, L.list, pane.h - L.low - L.rim);
        let left = pane.x + L.side_left;
        let side = Rect::new(left, pane.y + L.low, pane.right() - L.side_right - left, pane.h - L.low - L.side_bottom);
        Places { pane, tips: [tip(0), tip(1), tip(2)], list, side }
    }

    fn line(&self) -> Rect {
        Rect { h: L.low - 4.0, ..self.pane }
    }
}

struct Layers {
    /// Cuts off what is above or below the list.
    band: Layer,
    chosen: Layer,
    over: Layer,
    bar: Layer,
    rows: BTreeMap<usize, (Layer, Face)>,
}

/// Times at which something has to be done.
#[derive(Default)]
struct Later {
    line: Option<Instant>,
    preview: Option<Instant>,
    again: Option<Instant>,
    sweep: Option<Instant>,
}

#[derive(Default)]
pub struct Find {
    field: TextField,
    /// The text of the newest question, and the one the list answers.
    sent: String,
    answered: String,
    answer: Option<Arc<Answer>>,
    limit: usize,
    known: usize,
    list: List,
    at: usize,
    /// The user went to a row, so it stays when the list grows.
    moved: bool,
    scroll: f32,
    /// Enter came before the letter was finished or the answer was there.
    after: Option<Act>,
    /// The input method still has to give the last letter.
    letter: bool,
    over: Option<Spot>,
    pressed: Option<Spot>,
    /// Reached with the tab key.
    focus: Option<Spot>,
    /// Where the bar of the list was taken.
    held: Option<f32>,
    cuts: Vec<Rect>,
    buttons: Vec<(Act, Rect)>,
    icons: Icons,
    thumbnails: Vec<ThumbnailKey>,
    /// The file whose content is shown.
    preview: Option<PathBuf>,
    /// The chosen window as it is right now, drawn by Windows.
    live: Option<Thumbnail>,
    layers: Option<Layers>,
    later: Later,
    leaves_until: Option<Instant>,
    clicks: u32,
    /// The pane and the examples, for the question what lies where.
    reach: Option<Rect>,
}

/// A text of the drawn screen, with its own distance between the letters.
fn set(size: f32, weight: Weight, tracking: f32) -> Style {
    Style::new(size, weight).tracked(tracking).tabular()
}

fn overlap(one: Rect, other: Rect) -> bool {
    !one.overlap(other).is_empty()
}

impl Find {
    fn row(&self) -> Option<&Row> {
        self.list.rows.get(self.at)
    }

    /// The chosen file, folder or program.
    fn hit(&self) -> Option<&Hit> {
        match self.row()? {
            Row::Hit(index) => self.answer.as_ref()?.hits.get(*index),
            _ => None,
        }
    }

    fn is_current(&self) -> bool {
        self.answer.is_some() && self.answered == self.sent && self.field.text() == self.sent
    }

    /// The examples under the pane.
    fn tips(dark: bool) -> [(Icon, &'static str, &'static str); 3] {
        let theme = if dark {
            (Icon::Sunny, either("밝은 테마로", "light theme"))
        } else {
            (Icon::Moon, either("어두운 테마로", "dark theme"))
        };
        [
            (Icon::Calculator, "3840 / 2.4", either("계산하기", "Calculate")),
            (Icon::Calendar, either("내일 오전 9시 회의", "tomorrow 9am meeting"), either("일정 넣기", "Add a plan")),
            (theme.0, theme.1, either("테마 바꾸기", "Change the theme")),
        ]
    }

    // Asking.

    fn ask(&mut self, cx: &mut Cx) {
        self.sent = self.field.text().to_owned();
        cx.send(Command::Find { text: self.sent.clone(), limit: self.limit });
    }

    fn write(&mut self, text: &str, cx: &mut Cx) {
        self.field.select_all();
        self.field.insert(text);
        self.edited(cx);
    }

    fn take(&mut self, answer: Arc<Answer>, cx: &mut Cx) {
        let same = self.answer.is_some() && self.answered == self.sent;
        let path = self.hit().map(|hit| hit.path.clone());
        let row = self.row().cloned();
        (self.answer, self.answered, self.known) = (Some(answer), self.sent.clone(), cx.state.find.known);
        self.make_list(cx);
        let mut at = None;
        if same && self.moved {
            // The same file or the same deed, wherever it is now.
            let hits = self.answer.as_ref().map(|answer| &answer.hits[..]).unwrap_or_default();
            at = self.list.rows.iter().position(|known| match (known, &path) {
                (Row::Hit(index), Some(path)) => hits.get(*index).is_some_and(|hit| hit.path == *path),
                (known, None) => Some(known) == row.as_ref(),
                _ => false,
            });
        }
        self.moved = at.is_some();
        self.at = at.or(self.list.first(0)).unwrap_or(0);
        if !self.moved {
            self.scroll = 0.0;
        }
        self.later.line = None;
        self.settle_list(cx);
        cx.orders.repaint();
        self.go_on(cx);
    }

    fn make_list(&mut self, cx: &Cx) {
        let answer = self.answer.as_deref().filter(|_| self.answered == self.sent);
        self.list = List::new(rows::read(&self.sent, answer, cx.state));
    }

    /// After the list became another one.
    fn settle_list(&mut self, cx: &mut Cx) {
        self.scroll_to(self.scroll, Motion::AT_ONCE, cx);
        self.show_chosen(Motion::AT_ONCE, cx);
        self.point_at_row(None);
        self.look_at_chosen(cx);
    }

    /// Carries out what had to wait.
    fn go_on(&mut self, cx: &mut Cx) {
        if self.field.composing().is_none() {
            self.letter = false;
        }
        if !self.letter
            && self.is_current()
            && let Some(act) = self.after.take()
        {
            self.carry_out(act, cx);
        }
    }

    // The list.

    fn furthest(&self, places: &Places) -> f32 {
        (self.list.height() + L.list_end - places.list.h).max(0.0)
    }

    fn scroll_to(&mut self, to: f32, motion: Motion, cx: &mut Cx) {
        let places = Places::of(cx.area);
        let furthest = self.furthest(&places);
        self.scroll = cx.canvas.snap(to.clamp(0.0, furthest));
        if let Some(layers) = &self.layers {
            let now = -layers.band.place(cx.now).y;
            // A long way would paint everything that passes. The last screen of it is enough to see where it goes.
            let near = now.clamp(self.scroll - places.list.h, self.scroll + places.list.h);
            if (now - near).abs() > 1.0 && !motion.time.is_zero() {
                layers.band.move_to(Point { x: 0.0, y: -near }, Motion::AT_ONCE);
            }
            layers.band.move_to(Point { x: 0.0, y: -self.scroll }, motion);
            let bar = Self::bar(&places, self.list.height(), self.scroll);
            layers.bar.size_to(3.0, bar.h, Motion::AT_ONCE);
            layers.bar.move_to(Point { x: bar.x, y: bar.y }, motion);
            layers.bar.fade_to(f32::from(furthest > 0.0), Motion::AT_ONCE);
        }
        if !motion.time.is_zero() {
            let time = cx.now + motion.time + Duration::from_millis(40);
            self.later.sweep = Some(time);
            cx.orders.wake_at(time);
        }
        self.show_rows(cx);
        self.ask_for_more(&places, cx);
    }

    /// The mark at the right that shows which part of the list is seen.
    fn bar(places: &Places, height: f32, scroll: f32) -> Rect {
        let (area, all) = (places.list, height + L.list_end);
        let track = area.h - L.list_end;
        let length = (track * area.h / all.max(1.0)).clamp(28.0, track);
        let part = scroll / (all - area.h).max(1.0);
        Rect::new(area.right() + 5.0, area.y + (track - length) * part, 3.0, length)
    }

    fn ask_for_more(&mut self, places: &Places, cx: &mut Cx) {
        let Some(answer) = &self.answer else { return };
        let known = answer.hits.len();
        let more = self.is_current() && !self.sent.trim().is_empty() && known >= self.limit && answer.total > known;
        if more && self.limit < MOST && self.scroll + places.list.h * 3.0 > self.list.height() {
            self.limit = (self.limit * 10).min(MOST);
            // What is seen stays where it is while more comes below.
            self.moved = true;
            self.ask(cx);
        }
    }

    fn face(&self, index: usize, view: &View) -> Face {
        let row = &self.list.rows[index];
        let mut face = rows::face(row, self.answer.as_deref(), &self.icons, view);
        (face.chosen, face.height) = (index == self.at && !matches!(row, Row::Head(_)), self.list.span(index).1);
        face
    }

    /// Paints the rows that came into sight or changed, and lets go of the others.
    fn show_rows(&mut self, cx: &mut Cx) {
        let Some(mut layers) = self.layers.take() else { return };
        let (view, stage) = (cx.view, cx.stage);
        let height = Places::of(cx.area).list.h;
        let now = -layers.band.place(cx.now).y;
        let seen = self.list.between(now.min(self.scroll), now.max(self.scroll) + height);
        layers.rows.retain(|index, (layer, _)| {
            let stays = seen.contains(index);
            if !stays {
                layers.band.remove(layer);
            }
            stays
        });
        for index in seen {
            let face = self.face(index, &view);
            let top = cx.canvas.snap(self.list.span(index).0);
            let place = Point { x: 0.0, y: top };
            let known = layers.rows.get(&index).map(|(_, before)| before.height);
            match known {
                Some(height) if height == face.height => {
                    let Some((layer, before)) = layers.rows.get_mut(&index) else { continue };
                    if *before != face {
                        stage.paint_again(layer, cx.canvas, |canvas| paint_row(canvas, &face, &view));
                        *before = face;
                    }
                    layer.move_to(place, Motion::AT_ONCE);
                }
                known => {
                    if known.is_some()
                        && let Some((layer, _)) = layers.rows.remove(&index)
                    {
                        layers.band.remove(&layer);
                    }
                    let layer = stage.painted(cx.canvas, L.list, face.height, |canvas| paint_row(canvas, &face, &view));
                    layer.move_to(place, Motion::AT_ONCE);
                    layers.band.add(&layer);
                    layers.rows.insert(index, (layer, face));
                }
            }
        }
        self.layers = Some(layers);
        self.ask_for_signs(cx);
    }

    /// Thumbnails and icons of the rows that can be seen.
    fn ask_for_signs(&mut self, cx: &mut Cx) {
        let Some(answer) = self.answer.clone() else { return };
        let range = self.list.between(self.scroll, self.scroll + Places::of(cx.area).list.h);
        let hits = || {
            self.list.rows[range.clone()].iter().filter_map(|row| match row {
                Row::Hit(index) => answer.hits.get(*index),
                _ => None,
            })
        };
        let photos: Vec<ThumbnailKey> =
            hits().filter(|hit| rows::has_photo(hit)).map(|hit| rows::photo_key(hit, cx.scale)).collect();
        let others: Vec<&Hit> = hits().filter(|hit| !rows::has_photo(hit) || self.lacks_photo(hit, cx)).collect();
        let missing = self.icons.missing(others.into_iter());
        if photos != self.thumbnails {
            self.thumbnails = photos.clone();
            cx.send(Command::Thumbnails(photos));
        }
        if !missing.is_empty() {
            let side = (L.see_icon * cx.scale).round() as u32;
            cx.orders.work(move || icons::read(missing, side));
        }
    }

    fn lacks_photo(&self, hit: &Hit, cx: &Cx) -> bool {
        matches!(cx.state.thumbnails.get(&rows::photo_key(hit, cx.scale)), Some(None))
    }

    fn show_chosen(&mut self, motion: Motion, cx: &mut Cx) {
        let is_entry = self.row().is_some() && self.list.first(self.at) == Some(self.at);
        if let Some(layers) = &self.layers {
            let top = cx.canvas.snap(self.list.span(self.at).0);
            layers.chosen.move_to(Point { x: 0.0, y: top }, motion);
            layers.chosen.fade_to(f32::from(is_entry), Motion::AT_ONCE);
        }
    }

    /// Goes to a row and brings it into sight.
    fn choose(&mut self, index: usize, cx: &mut Cx) {
        if index == self.at {
            return;
        }
        (self.at, self.moved) = (index, true);
        self.show_chosen(Motion::new(110, Curve::SETTLE), cx);
        let (top, height) = self.list.span(index);
        let room = Places::of(cx.area).list.h;
        // The heading above the first entry belongs to it.
        let top = if self.list.first(0) == Some(index) { 0.0 } else { top };
        let lowest = self.list.span(index).0 + height + L.list_end.min(room / 8.0) - room;
        let to = self.scroll.max(lowest).min(top);
        if to == self.scroll {
            self.show_rows(cx);
        } else {
            self.scroll_to(to, Motion::new(150, Curve::SETTLE), cx);
        }
        self.look_at_chosen(cx);
        cx.orders.repaint_area(Places::of(cx.area).side.inset(-4.0, -4.0));
    }

    fn step(&mut self, by: isize, cx: &mut Cx) {
        if let Some(index) = self.list.step(self.at, by) {
            self.choose(index, cx);
        }
    }

    /// Asks for the content of the chosen file, or shows the chosen window.
    fn look_at_chosen(&mut self, cx: &mut Cx) {
        self.live = None;
        if let Some(Row::Window { app, id }) = self.row() {
            let open = cx.state.app(app).and_then(|app| app.windows.iter().find(|open| open.id == *id));
            if cx.window.0 != 0 && open.is_some_and(|open| !open.minimized) {
                self.live = side::living(*id, Places::of(cx.area).side, cx);
            }
        }
        let wanted = self.hit().filter(|hit| hit.kind != Kind::App).map(|hit| &hit.path);
        if wanted != self.preview.as_ref() {
            let time = cx.now + CALM;
            let wants = wanted.is_some();
            self.later.preview = wants.then_some(time);
            if wants {
                cx.orders.wake_at(time);
            }
        }
    }

    fn ask_for_preview(&mut self, cx: &mut Cx) {
        let path = self.hit().filter(|hit| hit.kind != Kind::App).map(|hit| hit.path.clone());
        if path != self.preview {
            self.preview = path.clone();
            if let Some(path) = path {
                let edge = (Places::of(cx.area).side.w * cx.scale).ceil() as u32;
                cx.send(Command::Preview(path, edge));
            }
        }
    }

    // Doing.

    /// The buttons at the side with their keys. The first one belongs to Enter.
    fn acts(&self) -> Vec<(Act, &'static str, &'static str)> {
        let open = either("열기", "Open");
        let Some(row) = self.row() else { return Vec::new() };
        let one = |name| vec![(Act::Open, name, "Enter")];
        match row {
            Row::Head(_) | Row::Nothing(..) => Vec::new(),
            Row::Hit(_) => match self.hit() {
                Some(hit) if hit.kind == Kind::App => one(open),
                _ => vec![
                    (Act::Open, open, "Enter"),
                    (Act::Beside, either("폴더 열기", "Open folder"), "Ctrl Enter"),
                    (Act::CopyPath, either("경로 복사", "Copy path"), "Ctrl C"),
                ],
            },
            Row::Window { .. } => vec![
                (Act::Open, either("창으로 가기", "Go to the window"), "Enter"),
                (Act::Beside, words::new_window(), "Ctrl Enter"),
            ],
            Row::Deed(id) => match deeds::deed(*id).map(|deed| deed.command) {
                Some(Command::Theme(_)) => one(either("바꾸기", "Change")),
                Some(Command::Open(..)) => one(open),
                _ => one(either("하기", "Do it")),
            },
            Row::Copy { .. } => one(either("복사", "Copy")),
            Row::Plan => one(either("일정 넣기", "Add to the calendar")),
            Row::Todo(_) => one(either("할 일에 적기", "Add to the tasks")),
            Row::Words { .. } | Row::Web(_) => one(either("찾기", "Search")),
        }
    }

    /// Does it now, or as soon as the letter is finished and the answer is there.
    fn act(&mut self, act: Act, cx: &mut Cx) {
        if self.field.composing().is_some() {
            (self.after, self.letter) = (Some(act), true);
            if cx.window.0 == 0 {
                self.field.settle();
                self.go_on(cx);
            } else {
                // The letter comes back as a finished one, like after any other key.
                finish_letter(cx);
            }
        } else if self.is_current() || self.sent.is_empty() && self.field.text().is_empty() {
            self.carry_out(act, cx);
        } else {
            self.after = Some(act);
        }
    }

    fn carry_out(&mut self, act: Act, cx: &mut Cx) {
        let hit = self.hit().map(|hit| (hit.path.clone(), hit.kind));
        let Some(row) = self.row().cloned() else { return };
        let mut send = |command| cx.orders.send(command);
        match (row, act) {
            (Row::Hit(_), act) => {
                let Some((path, kind)) = hit else { return };
                match act {
                    Act::Open => send(Command::OpenHit(path)),
                    Act::Beside if kind != Kind::App => send(Command::OpenFolderOf(path)),
                    Act::CopyPath if kind != Kind::App => {
                        send(Command::CopyText(path.to_string_lossy().into_owned()));
                        return send(Command::Say(either("경로를 복사했어요", "Path copied").to_owned()));
                    }
                    _ => return,
                }
            }
            (Row::Window { id, .. }, Act::Open) => send(Command::Bring(id)),
            (Row::Window { app, .. }, Act::Beside) => send(Command::NewWindow(app)),
            (Row::Deed(id), Act::Open) => {
                let Some(deed) = deeds::deed(id) else { return };
                let stays = matches!(deed.command, Command::Theme(_));
                send(deed.command);
                if stays {
                    // The new colours are worth seeing.
                    return self.write("", cx);
                }
            }
            (Row::Copy { text, .. }, Act::Open) => {
                send(Command::CopyText(text));
                send(Command::Say(words::copied().to_owned()));
            }
            (Row::Plan, Act::Open) => {
                let Some(plan) = self.answer.as_deref().and_then(rows::appointment) else { return };
                let title = rows::title(plan).to_owned();
                send(Command::AddPlan { date: plan.date, begin: plan.begin, length: plan.length, title });
            }
            (Row::Todo(text), Act::Open) => send(Command::AddTodo(text)),
            (Row::Words { text, .. }, Act::Open) => return self.write(&text, cx),
            (Row::Web(text), Act::Open) => send(Command::OpenFile(rows::address(&text).into())),
            _ => return,
        }
        cx.orders.close();
    }

    fn press(&mut self, spot: Spot, clicks: u32, cx: &mut Cx) {
        match spot {
            Spot::Row(index) => {
                let shows_first = matches!(self.list.rows.get(index), Some(Row::Hit(_)))
                    && self.answer.as_ref().is_some_and(|answer| !matches!(answer.line.reading, Reading::Empty));
                self.choose(index, cx);
                // A file is looked at first and opened with the second click. Everything else happens at once.
                if clicks > 1 || !shows_first || self.hit().is_some_and(|hit| hit.kind == Kind::App) {
                    self.act(Act::Open, cx);
                }
            }
            Spot::Cut(index) => {
                let text = match &self.answer {
                    Some(answer) if self.is_current() => answer.line.without(&self.sent, index),
                    _ => return,
                };
                self.write(&text, cx);
            }
            Spot::Act(act) => self.act(act, cx),
            Spot::Tip(index) => self.write(Self::tips(cx.state.dark)[index].1, cx),
            Spot::Bar => {}
        }
    }

    // Pointing.

    /// Everything beside the rows that can be pressed, in the order of the tab key.
    fn spots(&self, places: &Places) -> Vec<(Spot, Rect)> {
        let cuts = self.cuts.iter().enumerate().map(|(index, area)| (Spot::Cut(index), *area));
        let acts = self.buttons.iter().map(|(act, area)| (Spot::Act(*act), *area));
        let tips = places.tips.iter().enumerate().map(|(index, area)| (Spot::Tip(index), *area));
        cuts.chain(acts).chain(tips).collect()
    }

    fn spot_at(&self, at: Point, cx: &Cx) -> Option<Spot> {
        let places = Places::of(cx.area);
        if places.list.contains(at) {
            let y = at.y - places.list.y - self.layers.as_ref().map_or(0.0, |layers| layers.band.place(cx.now).y);
            return self.list.at(y).map(Spot::Row);
        }
        let beside = Rect::new(places.list.right(), places.list.y, 14.0, places.list.h);
        if beside.contains(at) && self.furthest(&places) > 0.0 {
            return Some(Spot::Bar);
        }
        self.spots(&places).into_iter().find(|(_, area)| area.contains(at)).map(|(spot, _)| spot)
    }

    fn area_of(&self, spot: Spot, cx: &Cx) -> Option<Rect> {
        self.spots(&Places::of(cx.area)).into_iter().find(|(known, _)| *known == spot).map(|(_, area)| area)
    }

    fn point_at_row(&self, row: Option<usize>) {
        let Some(layers) = &self.layers else { return };
        if let Some(index) = row {
            layers.over.move_to(Point { x: 0.0, y: self.list.span(index).0 }, Motion::AT_ONCE);
        }
        let strength = f32::from(row.is_some_and(|row| row != self.at));
        layers.over.fade_to(strength, Motion::new(70, Curve::EVEN));
    }

    /// Paints both the one that was marked and the one that is.
    fn mark(&mut self, spot: Option<Spot>, focus: Option<Spot>, cx: &mut Cx) {
        let before = [self.over, self.focus];
        (self.over, self.focus) = (spot, focus);
        for spot in before.into_iter().chain([spot, focus]).flatten() {
            if before != [self.over, self.focus]
                && let Some(area) = self.area_of(spot, cx)
            {
                cx.orders.repaint_area(area.inset(-5.0, -5.0));
            }
        }
        self.point_at_row(match spot {
            Some(Spot::Row(index)) => Some(index),
            _ => None,
        });
    }

    fn drag_bar(&mut self, y: f32, cx: &mut Cx) {
        let Some(held) = self.held else { return };
        let places = Places::of(cx.area);
        let bar = Self::bar(&places, self.list.height(), self.scroll);
        let way = (places.list.h - L.list_end - bar.h).max(1.0);
        let to = (y - held - places.list.y) / way * self.furthest(&places);
        self.scroll_to(to, Motion::AT_ONCE, cx);
    }

    /// The next one with the tab key, and after the last one the line again.
    fn go_round(&mut self, back: bool, cx: &mut Cx) {
        let spots = self.spots(&Places::of(cx.area));
        let place = self.focus.and_then(|focus| spots.iter().position(|(spot, _)| *spot == focus));
        let next = match (place, back) {
            (None, false) => Some(0),
            (None, true) => spots.len().checked_sub(1),
            (Some(place), false) => Some(place + 1),
            (Some(place), true) => place.checked_sub(1),
        };
        let focus = next.and_then(|next| spots.get(next)).map(|(spot, _)| *spot);
        self.mark(self.over, focus, cx);
        cx.orders.repaint_area(Places::of(cx.area).line());
    }
}

/// Tells the input method to finish the letter it is working on.
fn finish_letter(cx: &Cx) {
    unsafe {
        let window = cx.window.handle();
        let input = ImmGetContext(window);
        let _ = ImmNotifyIME(input, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
        let _ = ImmReleaseContext(window, input);
    }
}

/// A pane in the measures of this screen.
fn paint_pane(canvas: &mut Canvas, area: Rect, desk: &Desk, ground: Ground) {
    desk.shades.into_iter().for_each(|shade| canvas.shade(area, L.pane_radius, shade));
    canvas.outline(area.inset(-1.0, -1.0), L.pane_radius + 1.0, 1.0, desk.rim);
    canvas.pane_ground(area, L.pane_radius, desk, ground);
    let (from, to) = (Point { x: 0.0, y: area.y }, Point { x: 0.0, y: area.y + L.rim_reach });
    canvas.clipped(Rect { h: L.rim_reach.min(area.h), ..area }, |canvas| {
        let light = [(0.0, desk.edge), (0.45, desk.edge.fade(0.25)), (1.0, desk.edge.alpha(0.0))];
        canvas.blend_outline(area, L.pane_radius, L.rim, from, to, &light);
    });
}

fn paint_row(canvas: &mut Canvas, face: &Face, view: &View) {
    let desk = view.desk;
    let area = Rect::new(0.0, 0.0, L.list, face.height);
    if face.sign == Sign::None {
        let inside = Rect::new(L.row_pad + 2.0, area.h - L.head, L.list - 2.0 * L.row_pad - 4.0, L.head_text * 1.43);
        if face.small.is_empty() {
            canvas.text(&face.title, inside, bold(L.head_text), desk.ink_soft);
        } else {
            let (large, small) = (L.head_text * 1.43, L.head_text * 1.07);
            let title = Rect { y: area.h * 0.34, h: large * 1.5, ..inside };
            canvas.text(&face.title, title, set(large, Weight::Semibold, -0.03), desk.ink);
            canvas.paragraph(&face.small, Rect { y: title.bottom() + 2.0, h: 44.0, ..inside }, parts::text(small), desk.ink_soft);
        }
        return;
    }
    let (ink, soft) = if face.chosen { (desk.chosen_ink, desk.chosen_ink.fade(0.84)) } else { (desk.ink, desk.ink_soft) };
    let place = Rect::new(L.row_pad, (area.h - L.photo.1) / 2.0, L.photo.0, L.photo.1);
    match &face.sign {
        Sign::None => {}
        Sign::Line(icon) => parts::sign(canvas, *icon, place.centered(L.row_sign, L.row_sign), ink),
        Sign::Folder => canvas.emblem(FOLDER, place.centered(L.row_folder, L.row_folder), 1.0),
        Sign::Icon(icon) => canvas.picture(icon, place.centered(L.row_icon, L.row_icon), 0.0, 1.0),
        Sign::Photo(Some(photo)) => canvas.picture(photo, place, L.photo_radius, 1.0),
        Sign::Photo(None) => canvas.round(place, L.photo_radius, desk.fill_strong),
    }
    let left = place.right() + L.row_gap;
    let line = Rect::new(left, 0.0, L.list - left - L.row_pad, area.h);
    let (title, small) = (set(L.row_title, Weight::Semibold, -0.02).keeping(Keep::Ends), parts::text(L.row_small));
    if face.small.is_empty() {
        canvas.text(&face.title, line, title, ink);
    } else if area.h < 48.0 {
        // The name needs its room more than what is said about it.
        let name = canvas.width(&face.title, title).ceil() + 1.0;
        let width = (canvas.width(&face.small, small).ceil() + 1.0).min((line.w - name - 10.0).max(line.w * 0.36));
        let end = Rect { x: line.right() - width, w: width, ..line };
        canvas.text(&face.small, end, small.aligned(Align::Right), soft);
        canvas.text(&face.title, Rect { w: line.w - width - 10.0, ..line }, title, ink);
    } else {
        let (above, below) = (L.row_title * 1.44, L.row_small * 1.48);
        let top = (area.h - above - below - 1.0) / 2.0;
        canvas.text(&face.title, Rect { y: top, h: above, ..line }, title, ink);
        canvas.text(&face.small, Rect { y: top + above + 1.0, h: below, ..line }, small, soft);
    }
}

impl Panel for Find {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        let free = room.free();
        let below = L.tip + L.tip_gap;
        let width = L.pane.0.min(free.w - 40.0);
        let height = L.pane.1.min(free.h - 40.0 - below) + below;
        let top = ((free.h - height) * L.lift).max(20.0);
        let pane = Rect::new(free.x + (free.w - width) / 2.0, free.y + top, width, height);
        let all = parts::around(pane);
        self.reach = Some(pane.moved(-all.x, -all.y));
        all
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        let places = Places::of(view.area);
        let tips = places.tips.into_iter();
        Backdrop::Rounds(std::iter::once(places.pane).chain(tips).map(|area| (area, L.pane_radius)).collect())
    }

    fn layers(&mut self, cx: &mut Cx) {
        let (view, stage, places) = (cx.view, cx.stage, Places::of(cx.area));
        let ground = stage.painted(cx.canvas, cx.view.area.w, cx.view.area.h, |canvas| {
            paint_pane(canvas, places.pane, view.desk, view.state.ground);
            places.tips.iter().for_each(|tip| paint_pane(canvas, *tip, view.desk, view.state.ground));
        });
        stage.below.add(&ground);
        let frame = stage.plate(places.list.w, places.list.h, 0.0, Color::rgb(0).alpha(0.0));
        frame.move_to(Point { x: places.list.x, y: places.list.y }, Motion::AT_ONCE);
        frame.cut_to([0.0; 4], Motion::AT_ONCE);
        let band = stage.group();
        let over = stage.plate(L.list, L.row, L.row_radius, view.desk.fill);
        over.fade_to(0.0, Motion::AT_ONCE);
        let chosen = stage.plate(L.list, L.row, L.row_radius, view.desk.chosen);
        let bar = stage.plate(3.0, 28.0, 1.5, view.desk.ink_faint.fade(0.6));
        band.add(&over);
        band.add(&chosen);
        frame.add(&band);
        stage.above.add(&frame);
        stage.above.add(&bar);
        self.layers = Some(Layers { band, chosen, over, bar, rows: BTreeMap::new() });
        self.scroll_to(self.scroll, Motion::AT_ONCE, cx);
        self.show_chosen(Motion::AT_ONCE, cx);
    }

    fn opened(&mut self, cx: &mut Cx) {
        let known = self.answer.take().filter(|_| self.answered.is_empty());
        let (icons, layers, reach) = (std::mem::take(&mut self.icons), self.layers.take(), self.reach);
        let leaving = self.leaves_until.is_some_and(|until| cx.now < until);
        *self = Find { answer: known, icons, layers, reach, limit: FIRST, ..Find::default() };
        self.make_list(cx);
        self.at = self.list.first(0).unwrap_or(0);
        self.settle_list(cx);
        self.ask(cx);
        if !leaving {
            cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
            cx.stage.all.move_to(Point { x: 0.0, y: -10.0 }, Motion::AT_ONCE);
        }
        cx.stage.all.fade_to(1.0, Motion::new(130, Curve::EVEN));
        cx.stage.all.move_to(Point::default(), Motion::new(240, Curve::SETTLE));
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        const TIME: u64 = 110;
        // Windows does not fade the living picture with ours.
        self.live = None;
        self.leaves_until = Some(cx.now + Duration::from_millis(TIME));
        cx.stage.all.fade_to(0.0, Motion::new(TIME, Curve::EVEN));
        cx.stage.all.move_to(Point { x: 0.0, y: -6.0 }, Motion::new(TIME, Curve::LEAVE));
        Duration::from_millis(TIME)
    }

    fn paint(&mut self, canvas: &mut Canvas, area: Rect, view: &View) {
        let places = Places::of(view.area);
        if overlap(area, places.line()) {
            self.paint_line(canvas, &places, view);
        }
        if overlap(area, places.side.inset(-4.0, -4.0)) {
            self.paint_side(canvas, &places, view);
        }
        for (index, ((icon, words, about), tip)) in Self::tips(view.state.dark).into_iter().zip(places.tips).enumerate() {
            if !overlap(area, tip.inset(-5.0, -5.0)) {
                continue;
            }
            if self.over == Some(Spot::Tip(index)) {
                canvas.round(tip, L.pane_radius, view.desk.band);
            }
            let sign = Rect::new(tip.x + L.tip_pad, tip.y, L.tip_icon, tip.h).centered(L.tip_icon, L.tip_icon);
            parts::sign(canvas, icon, sign, view.desk.accent);
            let style = set(L.tip_text, Weight::Semibold, -0.025);
            let small = set(L.tip_text * 0.9, Weight::Regular, -0.025).aligned(Align::Right);
            let end = canvas.width(about, small) + 2.0;
            let place = Rect::new(tip.right() - L.tip_pad - end, tip.y, end, tip.h);
            canvas.text(about, place, small, view.desk.ink_soft);
            let left = sign.right() + 13.0;
            canvas.text(words, Rect::new(left, tip.y, place.x - 12.0 - left, tip.h), style, view.desk.ink);
            self.paint_focus(canvas, Spot::Tip(index), tip, L.pane_radius, view);
        }
    }

    fn holds(&self, at: Point) -> bool {
        self.reach.is_none_or(|reach| reach.contains(at))
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) => {
                if self.held.is_some() {
                    return self.drag_bar(at.y, cx);
                }
                let spot = self.spot_at(at, cx);
                if spot.is_some_and(|spot| spot != Spot::Bar) {
                    cx.orders.cursor(Cursor::Hand);
                }
                if spot != self.over {
                    self.mark(spot, self.focus, cx);
                }
            }
            Pointer::Down(at, Button::Left, clicks) => {
                self.pressed = self.spot_at(at, cx);
                self.clicks = clicks;
                if self.pressed == Some(Spot::Bar) {
                    let bar = Self::bar(&Places::of(cx.area), self.list.height(), self.scroll);
                    let inside = bar.inset(-8.0, 0.0).contains(at);
                    self.held = Some(if inside { at.y - bar.y } else { bar.h / 2.0 });
                    self.drag_bar(at.y, cx);
                }
            }
            Pointer::Up(at, Button::Left) => {
                let held = self.held.take().is_some();
                let pressed = self.pressed.take();
                if let Some(spot) = pressed
                    && !held
                    && self.spot_at(at, cx) == Some(spot)
                {
                    self.press(spot, self.clicks, cx);
                }
            }
            Pointer::Wheel(_, notches) => {
                // A wheel comes in steps that want to be smoothed, a touch pad is smooth already.
                let motion = if notches.abs() < 0.9 { Motion::new(60, Curve::STEADY) } else { Motion::new(170, Curve::SETTLE) };
                self.scroll_to(self.scroll - notches * L.row * 2.0, motion, cx);
                self.point_at_row(None);
                self.over = None;
            }
            Pointer::Leave => self.mark(None, self.focus, cx),
            _ => {}
        }
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let page = (Places::of(cx.area).list.h / L.row).floor().max(1.0) as isize;
        match key {
            Key::Enter => match self.focus.filter(|_| !mods.ctrl) {
                Some(spot) => self.press(spot, 1, cx),
                None => self.act(if mods.ctrl { Act::Beside } else { Act::Open }, cx),
            },
            Key::Space if self.focus.is_some() => {
                if let Some(spot) = self.focus {
                    self.press(spot, 1, cx);
                }
            }
            Key::Letter('C') if mods.ctrl && self.field.selected().is_empty() && self.hit().is_some() => {
                self.act(Act::CopyPath, cx)
            }
            Key::Up => self.step(-1, cx),
            Key::Down => self.step(1, cx),
            Key::PageUp => self.step(-page.max(2), cx),
            Key::PageDown => self.step(page.max(2), cx),
            Key::Home if mods.ctrl => self.list.first(0).into_iter().for_each(|index| self.choose(index, cx)),
            Key::End if mods.ctrl => self.list.last().into_iter().for_each(|index| self.choose(index, cx)),
            Key::Tab => self.go_round(mods.shift, cx),
            Key::Escape if self.focus.is_some() => self.mark(self.over, None, cx),
            Key::Escape if !self.field.text().is_empty() => self.write("", cx),
            _ => return false,
        }
        true
    }

    fn field(&mut self) -> Option<&mut TextField> {
        Some(&mut self.field)
    }

    fn edited(&mut self, cx: &mut Cx) {
        self.focus = None;
        if self.field.text() == self.sent {
            // The caret moved, or a letter was finished as it was.
            cx.orders.repaint_area(Places::of(cx.area).line());
            return self.go_on(cx);
        }
        if !self.letter {
            self.after = None;
        }
        self.limit = FIRST;
        self.ask(cx);
        self.later.line = Some(cx.now + TOGETHER);
        cx.wake_in(TOGETHER);
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        match what {
            What::Find => {
                let find = &cx.state.find;
                let new = find.answer.as_ref().filter(|answer| answer.id == find.asked);
                let new = new.filter(|answer| self.answer.as_ref().is_none_or(|known| !Arc::ptr_eq(known, answer)));
                if let Some(answer) = new.cloned() {
                    self.take(answer, cx);
                } else if find.known != self.known && self.later.again.is_none() {
                    // More files are known by now, so the same question may have a better answer.
                    let time = cx.now + AGAIN;
                    self.later.again = Some(time);
                    cx.orders.wake_at(time);
                }
            }
            What::Files => {
                self.show_rows(cx);
                cx.orders.repaint_area(Places::of(cx.area).side);
            }
            What::Icons => {
                self.show_rows(cx);
                cx.orders.repaint_area(Places::of(cx.area).side);
            }
            What::Windows => {
                let shows = self.list.rows.iter().any(|row| matches!(row, Row::Window { .. }));
                if shows || self.sent.is_empty() {
                    let row = self.row().cloned();
                    self.make_list(cx);
                    let same = self.list.rows.iter().position(|known| Some(known) == row.as_ref());
                    self.at = same.or(self.list.first(0)).unwrap_or(0);
                    self.settle_list(cx);
                    cx.orders.repaint_area(Places::of(cx.area).side);
                }
            }
            What::Settings => cx.orders.repaint(),
            _ => {}
        }
    }

    fn woke(&mut self, cx: &mut Cx) {
        let now = cx.now;
        let due = |time: &mut Option<Instant>| time.take_if(|time| *time <= now).is_some();
        if due(&mut self.later.line) {
            cx.orders.repaint_area(Places::of(cx.area).line());
        }
        if due(&mut self.later.preview) {
            self.ask_for_preview(cx);
        }
        if due(&mut self.later.again) {
            self.known = cx.state.find.known;
            self.ask(cx);
        }
        if due(&mut self.later.sweep) {
            self.show_rows(cx);
        }
        let later = [self.later.line, self.later.preview, self.later.again, self.later.sweep];
        later.into_iter().flatten().for_each(|time| cx.orders.wake_at(time));
    }

    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        if let Ok(read) = result.downcast::<icons::Read>() {
            self.icons.take(*read);
            self.show_rows(cx);
            cx.orders.repaint_area(Places::of(cx.area).side);
        }
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let places = Places::of(view.area);
        let named = |area, name: &str, role| Named { area, name: name.to_owned(), role };
        let mut names = vec![named(self.field.area, words::start(), Role::Field(self.field.text().to_owned()))];
        let labels = self.labels();
        for (label, area) in labels.iter().zip(&self.cuts) {
            let name = if words::is_korean() { format!("{label} 빼기") } else { format!("Remove {label}") };
            names.push(named(*area, &name, Role::Button));
        }
        for index in self.list.between(self.scroll, self.scroll + places.list.h) {
            let (top, height) = self.list.span(index);
            let area = Rect::new(places.list.x, places.list.y + top - self.scroll, L.list, height).overlap(places.list);
            let face = self.face(index, view);
            let is_entry = self.list.first(index) == Some(index);
            let role = if is_entry { Role::Entry(index == self.at) } else { Role::Text };
            names.push(named(area, format!("{} {}", face.title, face.small).trim_end(), role));
        }
        for ((_, name, _), (_, area)) in self.acts().into_iter().zip(&self.buttons) {
            names.push(named(*area, name, Role::Button));
        }
        for ((_, words, about), area) in Self::tips(view.state.dark).into_iter().zip(places.tips) {
            names.push(named(area, &format!("{about} {words}"), Role::Button));
        }
        names
    }

    /// many:5000 repeats the hits, scroll:400 goes to a place in the list.
    fn demo(&mut self, step: &str, cx: &mut Cx) -> bool {
        let Some((name, number)) = step.split_once(':') else { return false };
        let Ok(number) = number.parse::<usize>() else { return false };
        match (name, self.answer.as_deref()) {
            ("many", Some(answer)) if !answer.hits.is_empty() => {
                let mut many = answer.clone();
                many.hits = answer.hits.iter().cycle().take(number).cloned().collect();
                many.total = number;
                self.take(Arc::new(many), cx);
            }
            ("scroll", _) => self.scroll_to(number as f32, Motion::new(170, Curve::SETTLE), cx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests;
