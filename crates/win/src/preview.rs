//! The small panel under a part of the bar. It shows the windows of a program as they are right now, or a few words.

use crate::panel::*;
use crate::parts::{self, fact, touch};
use crate::state::{App, Command, Hint, Open, State, What};
use crate::words;
use std::time::Duration;
use tsuta_shell::Rect as Pixels;
use tsuta_shell::windows::Thumbnail;
use tsuta_ui::canvas::{Align, Canvas, Style, Weight};
use tsuta_ui::desk::{BELOW_BAR, ROW_RADIUS};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

const EDGE: f32 = 8.0;
const TILE: f32 = 212.0;
const TITLE: f32 = 34.0;
const PICTURE: f32 = 126.0;
const CLOSE: f32 = 24.0;

#[derive(Default)]
pub struct Preview {
    /// The windows that are shown, in order.
    windows: Vec<Open>,
    words: String,
    /// Live pictures that Windows draws into ours.
    pictures: Vec<Option<Thumbnail>>,
    over: Option<usize>,
    pressed: bool,
}

impl Preview {
    fn app(state: &State) -> Option<&App> {
        match state.hint.as_ref()? {
            Hint::App(key) => state.app(key),
            Hint::Words(_) => None,
        }
    }

    /// As many windows as fit beside each other. The menu of the program has all of them.
    fn read(&mut self, state: &State, width: f32) {
        let most = (((width - 40.0) / TILE) as usize).max(1);
        self.windows = Self::app(state).map_or(Vec::new(), |app| app.windows.iter().take(most).cloned().collect());
        self.words = match &state.hint {
            Some(Hint::Words(words)) => words.clone(),
            Some(Hint::App(key)) => state.app(key).map_or(String::new(), |app| app.name.clone()),
            None => std::mem::take(&mut self.words),
        };
    }

    fn tile(&self, index: usize, area: Rect) -> Rect {
        let pane = parts::inner(area);
        Rect::new(pane.x + EDGE + index as f32 * TILE, pane.y + EDGE, TILE, TITLE + PICTURE + 8.0)
    }

    fn picture_area(tile: Rect) -> Rect {
        Rect::new(tile.x + 8.0, tile.y + TITLE, tile.w - 16.0, PICTURE)
    }

    fn close_area(tile: Rect) -> Rect {
        Rect::new(tile.right() - 6.0 - CLOSE, tile.y + 5.0, CLOSE, CLOSE)
    }

    fn tile_at(&self, at: Point, area: Rect) -> Option<usize> {
        (0..self.windows.len()).find(|index| self.tile(*index, area).contains(at))
    }

    /// Asks Windows for the live pictures and puts them in their places.
    fn show_pictures(&mut self, cx: &Cx) {
        self.pictures.clear();
        if cx.window.0 == 0 {
            return;
        }
        for (index, open) in self.windows.iter().enumerate() {
            let place = Self::picture_area(self.tile(index, cx.area));
            let pixel = |length: f32| (length * cx.scale).round() as i32;
            let place = Pixels::new(pixel(place.x), pixel(place.y), pixel(place.w), pixel(place.h));
            let picture = Thumbnail::new(cx.window, open.id).ok().filter(|_| !open.minimized);
            if let Some(picture) = &picture {
                let size = picture.size().unwrap_or((place.width(), place.height()));
                let _ = picture.place(Thumbnail::fitted(size, place), 1.0);
            }
            self.pictures.push(picture);
        }
    }

    fn point_to(&mut self, over: Option<usize>, cx: &mut Cx) {
        if self.over != over {
            self.over = over;
            cx.orders.repaint();
        }
    }
}

impl Panel for Preview {
    fn place(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        self.read(state, room.work.w);
        let (width, height) = match self.windows.len() {
            0 => (canvas.width(&self.words, fact(state.dark)).min(320.0) + 24.0, 32.0),
            count => (TILE * count as f32 + EDGE * 2.0, TITLE + PICTURE + 8.0 + EDGE * 2.0),
        };
        parts::around(room.beside_bar(width, height, BELOW_BAR))
    }

    fn manners(&self) -> Manners {
        Manners::QUIET
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        self.over = None;
        self.show_pictures(cx);
        if self.pictures.iter().all(Option::is_none) {
            cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
            cx.stage.all.fade_to(1.0, Motion::new(110, Curve::EVEN));
        } else {
            // The live pictures do not fade with ours, so everything comes at once.
            cx.stage.all.fade_to(1.0, Motion::AT_ONCE);
        }
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        let live = self.pictures.iter().any(Option::is_some);
        self.pictures.clear();
        if live {
            return Duration::ZERO;
        }
        cx.stage.all.fade_to(0.0, Motion::new(90, Curve::EVEN));
        Duration::from_millis(90)
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if what == What::Windows && matches!(cx.state.hint, Some(Hint::App(_))) {
            let before = std::mem::take(&mut self.windows);
            self.read(cx.state, cx.room.work.w);
            let same = before.iter().map(|open| open.id).eq(self.windows.iter().map(|open| open.id));
            if !same {
                cx.orders.place_again();
                if self.windows.is_empty() {
                    cx.send(Command::Hint(None));
                }
            } else if before != self.windows {
                self.show_pictures(cx);
                cx.orders.repaint();
            }
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let desk = view.desk;
        if self.windows.is_empty() {
            let area = parts::inner(view.area).inset(8.0, 0.0);
            canvas.text(&self.words, area, fact(view.state.dark).aligned(Align::Center), desk.ink);
            return;
        }
        for (index, open) in self.windows.iter().enumerate() {
            let tile = self.tile(index, view.area);
            let over = self.over == Some(index);
            touch(canvas, tile, ROW_RADIUS, over, over && self.pressed, view);
            let title = if open.title.is_empty() { words::untitled() } else { &open.title };
            let end = if over { CLOSE + 14.0 } else { 10.0 };
            let line = Rect::new(tile.x + 10.0, tile.y, tile.w - 10.0 - end, TITLE);
            let style = if open.active { Style::new(12.5, Weight::Bold) } else { fact(view.state.dark) };
            canvas.text(title, line, style, if open.minimized { desk.ink_soft } else { desk.ink });
            if over {
                parts::sign(canvas, Icon::Close, Self::close_area(tile).inset(5.5, 5.5), desk.ink);
            }
            let picture = Self::picture_area(tile);
            // A window that is put away or belongs to a stronger program has no live picture.
            if self.pictures.get(index).is_none_or(Option::is_none) {
                canvas.round(picture, 6.0, desk.fill);
                let icon = Self::app(view.state).and_then(|app| app.icon.clone());
                if let Some(icon) = icon {
                    canvas.picture(&icon, picture.centered(40.0, 40.0), 0.0, 1.0);
                }
            }
        }
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        match pointer {
            Pointer::Move(at) => {
                if !cx.state.hint_held {
                    cx.send(Command::HoldHint);
                }
                self.point_to(self.tile_at(at, cx.area), cx);
            }
            Pointer::Down(at, ..) => {
                self.over = self.tile_at(at, cx.area);
                self.pressed = true;
                cx.orders.repaint();
            }
            Pointer::Up(at, button) => {
                self.pressed = false;
                cx.orders.repaint();
                let Some(index) = self.tile_at(at, cx.area).filter(|index| self.over == Some(*index)) else { return };
                let id = self.windows[index].id;
                if button == Button::Middle || Self::close_area(self.tile(index, cx.area)).contains(at) {
                    cx.send(Command::CloseWindow(id));
                } else if button == Button::Left {
                    cx.send(Command::Hint(None));
                    cx.send(Command::Bring(id));
                }
            }
            Pointer::Leave => {
                self.point_to(None, cx);
                cx.send(Command::Hint(None));
            }
            Pointer::Wheel(..) => {}
        }
    }

    fn holds(&self, at: Point) -> bool {
        // The shadow lets the pointer through to the bar.
        let count = self.windows.len() as f32;
        let pane = Rect::new(0.0, 0.0, TILE * count + EDGE * 2.0, TITLE + PICTURE + 8.0 + EDGE * 2.0);
        let window = parts::around(pane);
        let pane = pane.moved(-window.x, -window.y);
        count > 0.0 && pane.inset(-6.0, -6.0).contains(at)
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let name = |(index, open): (usize, &Open)| Named {
            area: self.tile(index, view.area),
            name: open.title.clone(),
            role: Role::Button,
        };
        self.windows.iter().enumerate().map(name).collect()
    }
}
