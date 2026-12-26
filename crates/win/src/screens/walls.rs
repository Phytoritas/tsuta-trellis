//! The background of the desktop, changed with one press, its sounds, the colour of folders and the theme. Beside the
//! landscapes is the one from before.

use super::Screen;
use super::sheet::pen;
use crate::assets;
use crate::engines::former_wallpaper;
use crate::panel::*;
use crate::parts::{self, bold, plain};
use crate::scenery::{Scene, Scenery};
use crate::settings::ThemeChoice;
use crate::state::{Command, Part, State, What};
use crate::words;
use std::any::Any;
use std::sync::Arc;
use std::time::Duration;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::desk::{BELOW_BAR, ROW_RADIUS};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::Motion;

const COUNT: usize = Scene::ALL.len() + 1;
const ACROSS: usize = 3;
const TILE: (f32, f32) = (160.0, 90.0);
const NAME: f32 = 25.0;
const GAP: f32 = 12.0;
const EDGE: f32 = 16.0;
const HEAD: f32 = 50.0;
const RADIUS: f32 = 7.0;
/// The row with the colours of folders.
const DRESS: f32 = 44.0;
const FOLDER: f32 = 26.0;
const APART: f32 = 36.0;
/// The row with the sounds.
const FOOT: f32 = 46.0;
const PLAY: f32 = 28.0;
const SOUNDS: f32 = 128.0;
/// One notch or one press of an arrow key, in percent.
const STEP: f32 = 5.0;

/// What the pointer or the arrow keys can be on. The tiles come first, and then the folders.
const FOLDERS: usize = COUNT;
const ORIGINAL: usize = FOLDERS + Tone::ALL.len();
const PLAYS: usize = ORIGINAL + 1;
const VOLUME: usize = PLAYS + 1;
const MIXER: usize = PLAYS + 2;
/// The first of the themes, which stand at the top.
const THEMES: usize = PLAYS + 3;
const STOPS: usize = THEMES + 3;

const THEME: f32 = 28.0;
const CHOICES: [(ThemeChoice, Option<Icon>); 3] =
    [(ThemeChoice::Light, Some(Icon::Sunny)), (ThemeChoice::Dark, Some(Icon::Moon)), (ThemeChoice::Follow, None)];

/// The pictures of the tiles, from a worker.
struct Seen([Option<Arc<Picture>>; COUNT]);

#[derive(Default)]
pub struct Walls {
    pane: Rect,
    seen: [Option<Arc<Picture>>; COUNT],
    /// The words of the way to the mixer.
    mixer: f32,
    /// The words before the folders, and those for the ones of Windows.
    folders: f32,
    original: f32,
    /// How wide each theme is.
    themes: [f32; 3],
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
        // Nothing but its sounds can be missing.
        Some(scene) if on && *scene == state.scenery.scene && !state.scenery.playing => vec![Command::PlayScenery(true)],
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

pub fn louder(scenery: &Scenery, steps: f32) -> u8 {
    (f32::from(scenery.volume) + steps * STEP).round().clamp(0.0, 100.0) as u8
}

fn name(index: usize) -> &'static str {
    Scene::ALL.get(index).map_or_else(words::former_wallpaper, |scene| scene.name())
}

fn theme_word(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::Light => words::light_short(),
        ThemeChoice::Dark => words::dark_short(),
        ThemeChoice::Follow => words::follow_short(),
    }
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

    fn foot(&self) -> Rect {
        Rect::new(self.pane.x + EDGE, self.pane.bottom() - FOOT, self.pane.w - EDGE * 2.0, FOOT)
    }

    fn dress(&self) -> Rect {
        let foot = self.foot();
        Rect { y: foot.y - DRESS, h: DRESS, ..foot }
    }

    fn theme(&self, index: usize) -> Rect {
        let after: f32 = self.themes[index..].iter().sum();
        Rect::new(self.pane.right() - EDGE - 2.0 - after, self.pane.y + 11.0, self.themes[index], THEME)
    }

    fn area(&self, stop: usize) -> Rect {
        let foot = self.foot();
        let mixer = Rect::new(foot.right() - self.mixer - 20.0, foot.y + 8.0, self.mixer + 20.0, FOOT - 16.0);
        let from = foot.x + PLAY + 10.0 + SOUNDS;
        let dress = self.dress();
        match stop {
            FOLDERS..ORIGINAL => {
                let x = dress.x + self.folders + 18.0 + APART * (stop - FOLDERS) as f32;
                Rect::new(x, dress.center().y - FOLDER / 2.0, FOLDER, FOLDER)
            }
            ORIGINAL => {
                let width = self.original + 20.0;
                Rect::new(dress.right() - width, dress.y + 7.0, width, DRESS - 14.0)
            }
            PLAYS => Rect::new(foot.x, foot.center().y - PLAY / 2.0, PLAY, PLAY),
            VOLUME => Rect::new(from, foot.y, mixer.x - 18.0 - from, FOOT),
            MIXER => mixer,
            theme if theme >= THEMES => self.theme(theme - THEMES),
            tile => self.whole(tile),
        }
    }

    fn at(&self, at: Point) -> Option<usize> {
        (0..STOPS).find(|stop| {
            let room = match *stop {
                ..COUNT => (GAP / 2.0, 2.0),
                FOLDERS..ORIGINAL => ((APART - FOLDER) / 2.0, 6.0),
                THEMES.. => (0.0, 3.0),
                _ => (6.0, 0.0),
            };
            self.area(*stop).inset(-room.0, -room.1).contains(at)
        })
    }

    fn use_stop(&self, stop: usize, cx: &mut Cx) {
        let dress = |tone, cx: &mut Cx| {
            if tone != cx.state.settings.folder_icons {
                cx.send(Command::FolderIcons(tone));
            }
        };
        match stop {
            FOLDERS..ORIGINAL => dress(Some(Tone::ALL[stop - FOLDERS]), cx),
            ORIGINAL => dress(None, cx),
            PLAYS => cx.send(Command::PlayScenery(!cx.state.scenery.playing)),
            VOLUME => {}
            MIXER => cx.send(Command::Open(Screen::Sound, Part::Usual)),
            theme if theme >= THEMES => {
                let choice = CHOICES[theme - THEMES].0;
                if choice != cx.state.settings.theme {
                    cx.send(Command::Theme(choice));
                }
            }
            tile => choose(tile, cx.state).into_iter().for_each(|command| cx.send(command)),
        }
    }

    fn slide_to(&self, at: Point, cx: &mut Cx) {
        let track = self.area(VOLUME);
        let volume = ((at.x - track.x) / track.w * 100.0).round().clamp(0.0, 100.0) as u8;
        if volume != cx.state.scenery.volume {
            cx.send(Command::SceneryVolume(volume));
        }
    }

    fn paint_themes(&self, canvas: &mut Canvas, view: &View) {
        let desk = view.desk;
        let whole = Rect { w: self.themes.iter().sum(), ..self.theme(0) }.inset(-2.0, -2.0);
        canvas.round(whole, ROW_RADIUS + 1.0, desk.fill);
        canvas.outline(whole, ROW_RADIUS + 1.0, 0.8, desk.line);
        for (index, (choice, icon)) in CHOICES.into_iter().enumerate() {
            let (area, stop) = (self.theme(index), THEMES + index);
            let on = view.state.settings.theme == choice;
            if on {
                canvas.round(area, ROW_RADIUS - 1.0, desk.chosen);
            }
            if !on || self.down == Some(stop) {
                parts::touch(canvas, area, ROW_RADIUS - 1.0, self.hot == Some(stop), self.down == Some(stop), view);
            } else if self.hot == Some(stop) {
                canvas.outline(area.inset(-1.0, -1.0), ROW_RADIUS, 1.5, desk.accent);
            }
            let ink = if on { desk.chosen_ink } else { desk.ink };
            let mut line = Rect { x: area.x + 11.0, w: area.w - 20.0, ..area };
            if let Some(icon) = icon {
                parts::sign(canvas, icon, Rect::new(line.x, area.center().y - 7.5, 15.0, 15.0), ink);
                (line.x, line.w) = (line.x + 20.0, line.w - 20.0);
            }
            canvas.text(theme_word(choice), line, bold(12.5), ink);
        }
    }

    fn paint_folders(&self, canvas: &mut Canvas, view: &View) {
        let (desk, row, chosen) = (view.desk, self.dress(), view.state.settings.folder_icons);
        pen::hairline(canvas, view, row.x, row.y, row.w);
        canvas.text(words::folder_icons(), Rect { w: self.folders + 4.0, ..row }, bold(12.5), desk.ink);
        for (index, tone) in Tone::ALL.into_iter().enumerate() {
            let (area, stop) = (self.area(FOLDERS + index), FOLDERS + index);
            let around = area.inset(-4.0, -4.0);
            parts::touch(canvas, around, ROW_RADIUS, self.hot == Some(stop), self.down == Some(stop), view);
            if chosen == Some(tone) {
                canvas.outline(around, ROW_RADIUS, 2.0, desk.accent);
            }
            canvas.emblem(Emblem::Folder(tone), area, 1.0);
        }
        let (area, on) = (self.area(ORIGINAL), chosen.is_none());
        parts::touch(canvas, area, ROW_RADIUS, self.hot == Some(ORIGINAL), self.down == Some(ORIGINAL), view);
        let ink = if on { desk.ink_faint } else { desk.accent };
        canvas.text(words::windows_folders(), area, bold(12.5).aligned(Align::Center), ink);
    }

    fn paint_sounds(&self, canvas: &mut Canvas, view: &View) {
        let (desk, scenery, foot) = (view.desk, &view.state.scenery, self.foot());
        pen::hairline(canvas, view, foot.x, foot.y, foot.w);
        let play = self.area(PLAYS).center();
        let ground = if self.hot == Some(PLAYS) { desk.chosen.mix(desk.accent, 0.3) } else { desk.chosen };
        canvas.circle(play, PLAY / 2.0 - if self.down == Some(PLAYS) { 1.0 } else { 0.0 }, ground);
        let icon = if scenery.playing { Icon::Pause } else { Icon::Play };
        pen::sign(canvas, icon, play, PLAY * 0.5, desk.chosen_ink);
        let line = Rect::new(foot.x + PLAY + 10.0, foot.y, SOUNDS - 14.0, FOOT);
        let ink = if scenery.playing { desk.ink } else { desk.ink_soft };
        canvas.text(&scenery.name(), line, bold(12.5), ink);
        pen::volume(canvas, view, self.area(VOLUME), f32::from(scenery.volume) / 100.0, !scenery.playing);
        let mixer = self.area(MIXER);
        parts::touch(canvas, mixer, ROW_RADIUS, self.hot == Some(MIXER), self.down == Some(MIXER), view);
        canvas.text(words::mix_sounds(), mixer, bold(12.5).aligned(Align::Center), desk.accent);
    }
}

impl Panel for Walls {
    fn place(&mut self, room: &Room, _: &State, canvas: &mut Canvas) -> Rect {
        self.mixer = canvas.width(words::mix_sounds(), bold(12.5));
        self.folders = canvas.width(words::folder_icons(), bold(12.5));
        self.original = canvas.width(words::windows_folders(), bold(12.5));
        self.themes = CHOICES.map(|(choice, icon)| {
            let sign = if icon.is_some() { 20.0 } else { 0.0 };
            (canvas.width(theme_word(choice), bold(12.5)) + sign + 23.0).ceil()
        });
        let across = ACROSS as f32;
        let rows = COUNT.div_ceil(ACROSS) as f32;
        let width = EDGE * 2.0 + TILE.0 * across + GAP * (across - 1.0);
        let height = HEAD + (TILE.1 + NAME) * rows + 4.0 * (rows - 1.0) + 8.0 + DRESS + FOOT;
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
        let head = Rect::new(self.pane.x + EDGE, self.pane.y + 11.0, self.theme(0).x - self.pane.x - EDGE - 12.0, THEME);
        canvas.text(words::change_wallpaper(), head, bold(13.5), desk.ink);
        self.paint_themes(canvas, view);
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
        self.paint_folders(canvas, view);
        self.paint_sounds(canvas, view);
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let before = (self.hot, self.down);
        match pointer {
            Pointer::Move(at) if self.down == Some(VOLUME) => self.slide_to(at, cx),
            Pointer::Move(at) => self.hot = self.at(at),
            Pointer::Down(at, Button::Left, _) => {
                self.hot = self.at(at);
                self.down = self.hot;
                if self.down == Some(VOLUME) {
                    self.slide_to(at, cx);
                }
            }
            Pointer::Up(at, Button::Left) => {
                self.hot = self.at(at);
                if let Some(stop) = self.down.take().filter(|stop| self.hot == Some(*stop)) {
                    self.use_stop(stop, cx);
                }
            }
            Pointer::Wheel(at, notches) if self.foot().contains(at) => {
                cx.send(Command::SceneryVolume(louder(&cx.state.scenery, notches)));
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
        let step = |by: usize| (from + by) % STOPS;
        let theme = THEMES + CHOICES.iter().position(|choice| choice.0 == cx.state.settings.theme).unwrap_or(0);
        let to = match key {
            Key::Left | Key::Right if from == VOLUME => {
                let steps = if key == Key::Right { 1.0 } else { -1.0 };
                cx.send(Command::SceneryVolume(louder(&cx.state.scenery, steps)));
                from
            }
            Key::Tab if mods.shift => step(STOPS - 1),
            Key::Right | Key::Tab => step(1),
            Key::Left => step(STOPS - 1),
            Key::Down if from >= THEMES => 0,
            Key::Down if from + ACROSS < COUNT => from + ACROSS,
            Key::Down if from < COUNT => {
                let tone = cx.state.settings.folder_icons;
                tone.and_then(|tone| Tone::ALL.iter().position(|known| *known == tone)).map_or(ORIGINAL, |at| FOLDERS + at)
            }
            Key::Down if from <= ORIGINAL => PLAYS,
            Key::Down => from,
            Key::Up if from >= THEMES => from,
            Key::Up if from > ORIGINAL => FOLDERS,
            Key::Up if from >= COUNT => COUNT - ACROSS,
            Key::Up => from.checked_sub(ACROSS).unwrap_or(theme),
            Key::Home => 0,
            Key::End => COUNT - 1,
            Key::Enter | Key::Space => {
                self.use_stop(from, cx);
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
        let scenery = &view.state.scenery;
        let named = |stop| {
            let (name, role) = match stop {
                FOLDERS..=ORIGINAL => {
                    let tone = Tone::ALL.get(stop - FOLDERS).copied();
                    let name = tone.map_or(words::windows_folders(), words::tone);
                    let name = format!("{}, {name}", words::folder_icons());
                    (name, Role::Entry(tone == view.state.settings.folder_icons))
                }
                PLAYS => (words::play_or_pause(&scenery.name(), scenery.playing), Role::Button),
                VOLUME => (scenery.name(), Role::Slider(f32::from(scenery.volume) / 100.0)),
                MIXER => (words::mix_sounds().to_owned(), Role::Button),
                theme if theme >= THEMES => {
                    let choice = CHOICES[theme - THEMES].0;
                    let name = match choice {
                        ThemeChoice::Light => words::light(),
                        ThemeChoice::Dark => words::dark(),
                        ThemeChoice::Follow => words::follow(),
                    };
                    (name.to_owned(), Role::Entry(choice == view.state.settings.theme))
                }
                tile => (name(tile).to_owned(), Role::Entry(tile == chosen)),
            };
            Named { area: self.area(stop), name, role }
        };
        (0..STOPS).map(named).collect()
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
        (state.settings.wallpaper, state.scenery.scene, state.scenery.playing) = (false, Scene::Hill, false);
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        let bar = Rect { h: BAR_HEIGHT, ..screen };
        let room = Room { screen, work: screen, bar, ..Room::default() };
        let stage = Stage::without_window(&canvas.device, 1.0);
        let mut shown = Shown::new(Some(Screen::Walls), Screen::Walls.panel(), stage, room, 1.0, Part::Usual);
        shown.place(&state, &mut canvas);
        shown.layers(&state, &mut canvas);
        let places = shown.panel.names(&shown.view(&state));
        assert_eq!(places.len(), STOPS);
        assert_eq!(places[COUNT - 1].role, Role::Entry(true));
        // Each press with whether the sounds are heard afterwards.
        for (index, wanted, heard) in [
            (3, vec!["Scene(Rooftop)", "Wallpaper(true)"], true),
            (3, vec![], true),
            (PLAYS, vec!["PlayScenery(false)"], false),
            (1, vec!["Scene(Greenhouse)"], false),
            (1, vec!["PlayScenery(true)"], true),
            (0, vec!["Scene(Hill)"], true),
            (COUNT - 1, vec!["Wallpaper(false)"], false),
            (COUNT - 1, vec![], false),
            (4, vec!["Scene(Alley)", "Wallpaper(true)"], true),
            (VOLUME, vec!["SceneryVolume(50)"], true),
            (MIXER, vec!["Open(Sound, Usual)"], true),
            (THEMES + 1, vec!["Theme(Dark)"], true),
            (THEMES + 1, vec![], true),
            (THEMES, vec!["Theme(Light)"], true),
            (THEMES + 2, vec!["Theme(Follow)"], true),
            (FOLDERS + 4, vec!["FolderIcons(Some(Plum))"], true),
            (FOLDERS + 4, vec![], true),
            (ORIGINAL, vec!["FolderIcons(None)"], true),
            (ORIGINAL, vec![], true),
        ] {
            let at = places[index].area.center();
            shown.pointer(&state, &mut canvas, Pointer::Down(at, Button::Left, 1), Mods::default());
            shown.pointer(&state, &mut canvas, Pointer::Up(at, Button::Left), Mods::default());
            let sent = std::mem::take(&mut shown.orders.commands);
            assert_eq!(sent.iter().map(|command| format!("{command:?}")).collect::<Vec<_>>(), wanted);
            for command in &sent {
                state.apply(command);
            }
            assert_eq!(state.scenery.playing, heard, "{index}");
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
