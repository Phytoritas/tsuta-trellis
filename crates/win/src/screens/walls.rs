//! The background of the desktop, changed with one press. Beside the landscapes is the one from before.

use crate::assets;
use crate::engines::former_wallpaper;
use crate::panel::*;
use crate::parts::{self, bold, plain};
use crate::scenery::Scene;
use crate::state::{Command, State, What};
use crate::words;
use std::any::Any;
use std::sync::Arc;
use std::time::Duration;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::desk::{BELOW_BAR, ROW_RADIUS};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::Motion;

const COUNT: usize = Scene::ALL.len() + 1;
const ACROSS: usize = 3;
const TILE: (f32, f32) = (160.0, 90.0);
const NAME: f32 = 25.0;
const GAP: f32 = 12.0;
const EDGE: f32 = 16.0;
const HEAD: f32 = 38.0;
const RADIUS: f32 = 7.0;

/// The pictures of the tiles, from a worker.
struct Seen([Option<Arc<Picture>>; COUNT]);

#[derive(Default)]
pub struct Walls {
    pane: Rect,
    seen: [Option<Arc<Picture>>; COUNT],
    hot: Option<usize>,
    down: Option<usize>,
}

/// The tile that is the background now. The last one stands for the wallpaper from before.
fn chosen(state: &State) -> usize {
    let scene = state.settings.wallpaper.then_some(state.scenery.scene);
    scene.and_then(|scene| Scene::ALL.iter().position(|known| *known == scene)).unwrap_or(Scene::ALL.len())
}

fn choose(index: usize, state: &State) -> Vec<Command> {
    let on = state.settings.wallpaper;
    match Scene::ALL.get(index) {
        Some(scene) if on && *scene == state.scenery.scene => Vec::new(),
        // The scene comes first, so the desktop changes once.
        Some(scene) if on => vec![Command::Scene(*scene)],
        Some(scene) => vec![Command::Scene(*scene), Command::Wallpaper(true)],
        None if on => vec![Command::Wallpaper(false)],
        None => Vec::new(),
    }
}

/// The landscape after this one, for the wheel. It goes round and leaves the wallpaper from before to the tiles.
pub fn next(state: &State, forward: bool) -> Vec<Command> {
    let count = Scene::ALL.len();
    let now = Scene::ALL.iter().position(|scene| *scene == state.scenery.scene).unwrap_or(0);
    let index = match (state.settings.wallpaper, forward) {
        (false, _) => now,
        (true, true) => (now + 1) % count,
        (true, false) => (now + count - 1) % count,
    };
    choose(index, state)
}

fn name(index: usize) -> &'static str {
    Scene::ALL.get(index).map_or_else(words::former_wallpaper, |scene| scene.name())
}

impl Walls {
    fn tile(&self, index: usize) -> Rect {
        let (column, row) = ((index % ACROSS) as f32, (index / ACROSS) as f32);
        let x = self.pane.x + EDGE + (TILE.0 + GAP) * column;
        Rect::new(x, self.pane.y + HEAD + (TILE.1 + NAME + 4.0) * row, TILE.0, TILE.1)
    }

    /// With the name below.
    fn whole(&self, index: usize) -> Rect {
        let tile = self.tile(index);
        Rect { h: TILE.1 + NAME, ..tile }
    }

    fn at(&self, at: Point) -> Option<usize> {
        (0..COUNT).find(|index| self.whole(*index).inset(-GAP / 2.0, -2.0).contains(at))
    }

    fn use_tile(&self, index: usize, cx: &mut Cx) {
        choose(index, cx.state).into_iter().for_each(|command| cx.send(command));
    }
}

impl Panel for Walls {
    fn place(&mut self, room: &Room, _: &State, _: &mut Canvas) -> Rect {
        let across = ACROSS as f32;
        let rows = COUNT.div_ceil(ACROSS) as f32;
        let width = EDGE * 2.0 + TILE.0 * across + GAP * (across - 1.0);
        let height = HEAD + (TILE.1 + NAME) * rows + 4.0 * (rows - 1.0) + 8.0;
        let area = room.beside_bar(width, height, BELOW_BAR);
        let window = parts::around(area);
        self.pane = area.moved(-window.x, -window.y);
        window
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn opened(&mut self, cx: &mut Cx) {
        (self.hot, self.down) = (None, None);
        cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        parts::appear(cx.stage);
        cx.orders.work(|| {
            let mut seen: [Option<Arc<Picture>>; COUNT] = Default::default();
            for (scene, place) in Scene::ALL.into_iter().zip(&mut seen) {
                *place = assets::small(scene).ok();
            }
            seen[COUNT - 1] = former_wallpaper((480, 270));
            Seen(seen)
        });
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        parts::vanish(cx.stage)
    }

    fn done(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) {
        if let Ok(seen) = result.downcast::<Seen>() {
            self.seen = seen.0;
            cx.orders.repaint();
        }
    }

    fn changed(&mut self, what: What, cx: &mut Cx) {
        if matches!(what, What::Scenery | What::Settings) {
            cx.orders.repaint();
        }
    }

    fn holds(&self, at: Point) -> bool {
        self.pane.contains(at)
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let (desk, dark) = (view.desk, view.state.dark);
        let head = Rect::new(self.pane.x + EDGE, self.pane.y + 2.0, self.pane.w - EDGE * 2.0, HEAD - 4.0);
        canvas.text(words::change_wallpaper(), head, bold(12.5), desk.ink_soft);
        let chosen = chosen(view.state);
        for index in 0..COUNT {
            let tile = self.tile(index);
            let hot = self.hot == Some(index);
            parts::touch(canvas, self.whole(index).inset(-5.0, -5.0), ROW_RADIUS, hot, self.down == Some(index), view);
            match &self.seen[index] {
                Some(picture) => canvas.picture(picture, tile, RADIUS, 1.0),
                None => {
                    canvas.round(tile, RADIUS, desk.fill_strong);
                    parts::sign(canvas, Icon::Picture, tile.centered(22.0, 22.0), desk.ink_faint);
                }
            }
            if index == chosen {
                canvas.outline(tile.inset(-2.5, -2.5), RADIUS + 2.5, 2.0, desk.accent);
            } else {
                canvas.outline(tile, RADIUS, 1.0, desk.line);
            }
            let line = Rect::new(tile.x, tile.bottom() + 3.0, tile.w, NAME - 4.0);
            let (style, ink) = if index == chosen { (bold(12.5), desk.ink) } else { (plain(12.5, dark), desk.ink_soft) };
            canvas.text(name(index), line, style.aligned(Align::Center), ink);
        }
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let before = (self.hot, self.down);
        match pointer {
            Pointer::Move(at) => self.hot = self.at(at),
            Pointer::Down(at, Button::Left, _) => {
                self.hot = self.at(at);
                self.down = self.hot;
            }
            Pointer::Up(at, Button::Left) => {
                self.hot = self.at(at);
                if let Some(index) = self.down.take().filter(|index| self.hot == Some(*index)) {
                    self.use_tile(index, cx);
                }
            }
            Pointer::Leave => (self.hot, self.down) = (None, None),
            _ => {}
        }
        if self.hot.is_some() {
            cx.orders.cursor(Cursor::Hand);
        }
        if before != (self.hot, self.down) {
            cx.orders.repaint();
        }
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        let from = self.hot.unwrap_or_else(|| chosen(cx.state));
        let step = |by: usize| (from + by) % COUNT;
        let to = match key {
            Key::Tab if mods.shift => step(COUNT - 1),
            Key::Right | Key::Tab => step(1),
            Key::Left => step(COUNT - 1),
            Key::Down | Key::Up => step(ACROSS),
            Key::Home => 0,
            Key::End => COUNT - 1,
            Key::Enter | Key::Space => {
                self.use_tile(from, cx);
                from
            }
            _ => return false,
        };
        self.hot = Some(to);
        cx.orders.repaint();
        true
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let chosen = chosen(view.state);
        let named = |index| Named { area: self.whole(index), name: name(index).to_owned(), role: Role::Entry(index == chosen) };
        (0..COUNT).map(named).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use crate::screens::Screen;
    use crate::shown::Shown;
    use crate::state::Part;
    use trellis_words::Language;
    use tsuta_ui::desk::BAR_HEIGHT;
    use tsuta_ui::graphics::Device;
    use tsuta_ui::layers::Stage;

    #[test]
    fn one_press_changes_the_desktop_once_and_the_last_tile_gives_it_back() {
        let _turn = words::speak(Language::Korean);
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let mut state = demo::state(false);
        (state.settings.wallpaper, state.scenery.scene) = (false, Scene::Hill);
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        let bar = Rect { h: BAR_HEIGHT, ..screen };
        let room = Room { screen, work: screen, bar, ..Room::default() };
        let stage = Stage::without_window(&canvas.device, 1.0);
        let mut shown = Shown::new(Some(Screen::Walls), Screen::Walls.panel(), stage, room, 1.0, Part::Usual);
        shown.place(&state, &mut canvas);
        shown.layers(&state, &mut canvas);
        let places = shown.panel.names(&shown.view(&state));
        assert_eq!(places.len(), COUNT);
        assert_eq!(places[COUNT - 1].role, Role::Entry(true));
        for (index, wanted) in [
            (3, vec!["Scene(Rooftop)", "Wallpaper(true)"]),
            (3, vec![]),
            (1, vec!["Scene(Greenhouse)"]),
            (COUNT - 1, vec!["Wallpaper(false)"]),
            (COUNT - 1, vec![]),
        ] {
            let at = places[index].area.center();
            shown.pointer(&state, &mut canvas, Pointer::Down(at, Button::Left, 1), Mods::default());
            shown.pointer(&state, &mut canvas, Pointer::Up(at, Button::Left), Mods::default());
            let sent = std::mem::take(&mut shown.orders.commands);
            assert_eq!(sent.iter().map(|command| format!("{command:?}")).collect::<Vec<_>>(), wanted);
            for command in &sent {
                state.apply(command);
            }
        }
    }

    #[test]
    fn the_wheel_goes_round_the_landscapes() {
        let mut state = demo::state(false);
        (state.settings.wallpaper, state.scenery.scene) = (false, Scene::Alley);
        let mut turn = |forward| {
            for command in next(&state, forward) {
                state.apply(&command);
            }
            (state.settings.wallpaper, state.scenery.scene)
        };
        assert_eq!(turn(true), (true, Scene::Alley));
        assert_eq!(turn(true), (true, Scene::Hill));
        assert_eq!(turn(false), (true, Scene::Alley));
    }
}
