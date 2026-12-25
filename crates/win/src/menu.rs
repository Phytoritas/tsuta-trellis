//! A list of choices, opened with [Command::Menu] beside what was pressed.

use crate::panel::*;
use crate::parts::{self, body, fact, strong};
use crate::state::{Command, State};
use std::time::Duration;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::desk::{BELOW_BAR, ROW_RADIUS};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub items: Vec<Item>,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub text: String,
    pub icon: Option<Icon>,
    /// None for a line that only tells something.
    pub command: Option<Command>,
    pub ticked: bool,
    /// A line above separates it from the items before.
    pub apart: bool,
}

impl Item {
    pub fn new(text: impl Into<String>, icon: Option<Icon>, command: Command) -> Item {
        Item { text: text.into(), icon, command: Some(command), ticked: false, apart: false }
    }

    pub fn note(text: impl Into<String>) -> Item {
        Item { text: text.into(), icon: None, command: None, ticked: false, apart: false }
    }

    pub fn ticked(self, ticked: bool) -> Item {
        Item { ticked, ..self }
    }

    pub fn apart(self) -> Item {
        Item { apart: true, ..self }
    }
}

const ROW: f32 = 30.0;
const APART: f32 = 9.0;
const EDGE: f32 = 6.0;
const SIGN: f32 = 16.0;
/// Rows of a long menu that are seen at once.
const MOST: f32 = 590.0;

#[derive(Default)]
pub struct Popup {
    items: Vec<Item>,
    /// The row under the pointer or chosen with the keys.
    at: Option<usize>,
    pressed: bool,
    scroll: f32,
    whole: f32,
    pane: Rect,
}

impl Popup {
    /// The rows in the window.
    fn rows(&self, area: Rect) -> Vec<Rect> {
        let pane = parts::inner(area);
        let mut y = pane.y + EDGE - self.scroll;
        let row = |item: &Item| {
            y += if item.apart { APART } else { 0.0 };
            let row = Rect::new(pane.x + EDGE, y, pane.w - EDGE * 2.0, ROW);
            y += ROW;
            row
        };
        self.items.iter().map(row).collect()
    }

    fn row_at(&self, at: Point, area: Rect) -> Option<usize> {
        if !parts::inner(area).inset(0.0, 1.0).contains(at) {
            return None;
        }
        let row = self.rows(area).iter().position(|row| row.contains(at))?;
        self.items[row].command.is_some().then_some(row)
    }

    fn point_to(&mut self, row: Option<usize>, cx: &mut Cx) {
        if self.at != row {
            self.at = row;
            cx.orders.repaint();
        }
    }

    fn choose(&mut self, cx: &mut Cx) {
        if let Some(command) = self.at.and_then(|at| self.items.get(at)?.command.clone()) {
            cx.send(command);
            cx.orders.close();
        }
    }

    /// The next row with a command, going round at the ends.
    fn step(&mut self, down: bool, cx: &mut Cx) {
        let count = self.items.len();
        let start = self.at.unwrap_or(if down { count.wrapping_sub(1) } else { 0 });
        let step = |by: usize| if down { (start + by) % count } else { (start + count * 2 - by) % count };
        let row = (1..=count).map(step).find(|row| self.items[*row].command.is_some());
        if let Some(row) = row.map(|row| self.rows(cx.area)[row]) {
            let pane = parts::inner(cx.area);
            self.scroll_by((row.bottom() + EDGE - pane.bottom()).max(0.0) - (pane.y + EDGE - row.y).max(0.0), cx);
        }
        self.point_to(row, cx);
    }

    fn scroll_by(&mut self, by: f32, cx: &mut Cx) {
        let most = (self.whole - parts::inner(cx.area).h).max(0.0);
        let scroll = (self.scroll + by).clamp(0.0, most);
        if scroll != self.scroll {
            self.scroll = scroll;
            cx.orders.repaint();
        }
    }
}

impl Panel for Popup {
    fn place(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        self.items = state.menu.items.clone();
        let icons = self.items.iter().any(|item| item.icon.is_some() || item.ticked);
        let texts = self.items.iter().map(|item| canvas.width(&item.text, if item.ticked { strong() } else { body(state.dark) }));
        let width = texts.fold(0.0, f32::max).clamp(110.0, 320.0) + if icons { 56.0 } else { 32.0 } + EDGE * 2.0;
        let lines = self.items.iter().filter(|item| item.apart).count() as f32;
        self.whole = self.items.len() as f32 * ROW + lines * APART + EDGE * 2.0;
        let height = self.whole.min(MOST).min(room.free().h - 16.0);
        let bar = room.bar.inset(-1.0, -1.0);
        let area = match room.anchor.filter(|anchor| !bar.contains(anchor.center())) {
            // Below what was pressed in a screen, or above it when there is no room.
            Some(anchor) => {
                let free = room.free();
                let below = anchor.bottom() + 4.0;
                let y = if below + height > free.bottom() - 8.0 { anchor.y - 4.0 - height } else { below };
                let x = anchor.x.min(room.work.right() - width - 8.0).max(room.work.x + 8.0);
                Rect::new(x, y.max(free.y + 8.0), width, height)
            }
            None => room.beside_bar(width, height, BELOW_BAR),
        };
        let window = parts::around(area);
        self.pane = area.moved(-window.x, -window.y);
        window
    }

    fn manners(&self) -> Manners {
        Manners::MENU
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        (self.at, self.scroll, self.pressed) = (None, 0.0, false);
        let rise = if cx.room.at_bottom { 6.0 } else { -6.0 };
        cx.stage.all.move_to(Point { x: 0.0, y: rise }, Motion::AT_ONCE);
        cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        cx.stage.all.move_to(Point::default(), Motion::new(140, Curve::SETTLE));
        cx.stage.all.fade_to(1.0, Motion::new(110, Curve::EVEN));
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        cx.stage.all.fade_to(0.0, Motion::new(90, Curve::EVEN));
        Duration::from_millis(90)
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let desk = view.desk;
        let pane = parts::inner(view.area);
        let icons = self.items.iter().any(|item| item.icon.is_some() || item.ticked);
        let rows = self.rows(view.area);
        canvas.clipped(pane.inset(1.0, 1.0), |canvas| {
            for (index, (item, row)) in self.items.iter().zip(rows).enumerate() {
                if item.apart {
                    canvas.fill(Rect::new(row.x + 6.0, row.y - APART / 2.0 - 0.5, row.w - 12.0, 1.0), desk.line);
                }
                let hovered = self.at == Some(index);
                parts::touch(canvas, row, ROW_RADIUS, hovered, hovered && self.pressed, view);
                let sign = Rect::new(row.x + 10.0, row.y + (ROW - SIGN) / 2.0, SIGN, SIGN);
                match item.icon {
                    _ if item.ticked => parts::sign(canvas, Icon::Check, sign, desk.accent),
                    Some(icon) => parts::sign(canvas, icon, sign, desk.ink),
                    None => {}
                }
                let left = if icons { 35.0 } else { 11.0 };
                let (style, ink) = match item.command {
                    Some(_) if item.ticked => (strong(), desk.ink),
                    Some(_) => (body(view.state.dark), desk.ink),
                    None => (fact(view.state.dark), desk.ink_faint),
                };
                canvas.text(&item.text, Rect::new(row.x + left, row.y, row.w - left - 8.0, row.h), style, ink);
            }
        });
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) => self.point_to(self.row_at(at, cx.area), cx),
            Pointer::Down(at, Button::Left, _) => {
                self.pressed = true;
                self.point_to(self.row_at(at, cx.area), cx);
                cx.orders.repaint();
            }
            Pointer::Up(at, _) => {
                // A menu can also be used by pressing, moving and letting go.
                self.at = self.row_at(at, cx.area);
                self.pressed = false;
                self.choose(cx);
            }
            Pointer::Wheel(_, notches) => self.scroll_by(-notches * ROW * 2.0, cx),
            Pointer::Leave => self.point_to(None, cx),
            _ => {}
        }
    }

    fn holds(&self, at: Point) -> bool {
        // The shadow can span the entire bar when it is at the bottom.
        self.pane.contains(at)
    }

    fn key(&mut self, key: Key, _: Mods, cx: &mut Cx) -> bool {
        match key {
            Key::Down => self.step(true, cx),
            Key::Up => self.step(false, cx),
            Key::Enter | Key::Space => self.choose(cx),
            _ => return false,
        }
        true
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let rows = self.items.iter().zip(self.rows(view.area));
        rows.map(|(item, area)| Named {
            area,
            name: item.text.clone(),
            role: if item.command.is_some() { Role::Entry(item.ticked) } else { Role::Text },
        })
        .collect()
    }
}

#[test]
fn the_shadow_of_a_menu_passes_clicks_to_either_bar() {
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    let mut state = crate::demo::state(false);
    state.menu.items = vec![Item::note("Menu")];
    let mut canvas = Canvas::new(tsuta_ui::graphics::Device::quick().unwrap()).unwrap();
    let screen = Rect::new(0.0, 0.0, 1600.0, 900.0);
    for at_bottom in [false, true] {
        let bar = Rect::new(0.0, if at_bottom { 862.0 } else { 0.0 }, screen.w, 38.0);
        let room = Room { screen, work: screen, bar, at_bottom, ..Room::default() };
        let mut menu = Popup::default();
        let window = menu.place(&room, &state, &mut canvas);
        let at = Point { x: 800.0, y: if at_bottom { 880.0 } else { 35.0 } };
        assert!(window.contains(at) && bar.contains(at));
        assert!(!menu.holds(Point { x: at.x - window.x, y: at.y - window.y }));
        assert!(menu.holds(menu.pane.center()));
    }
}
