use super::*;
use crate::demo::{self, Demo};
use crate::engine::Engine;
use crate::screens::Screen;
use crate::shown::{Pressed, Shown};
use trellis_words::Language;
use tsuta_ui::desk::BAR_HEIGHT;
use tsuta_ui::graphics::Device;
use tsuta_ui::layers::Stage;

/// An open sheet over the state of the picture, with an engine that only pretends.
struct Table {
    shown: Shown,
    state: State,
    canvas: Canvas,
    demo: Demo,
    sent: Vec<Command>,
}

impl Table {
    fn new(part: Part, width: f32) -> Table {
        let mut state = demo::state_of(Some(Screen::Sheet), part, false);
        state.open.push(Screen::Sheet);
        let screen = Rect::new(0.0, 0.0, width, 900.0);
        let bar = Rect { h: BAR_HEIGHT, ..screen };
        let room = Room { screen, work: screen, bar, monitor: 1, ..Room::default() };
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let stage = Stage::without_window(&canvas.device, 1.0);
        let mut shown = Shown::new(Some(Screen::Sheet), Box::new(Sheet::default()), stage, room, 1.0, part);
        shown.place(&state, &mut canvas);
        let mut table = Table { shown, state, canvas, demo: Demo::new(None), sent: Vec::new() };
        table.state.open.clear();
        table.shown.layers(&table.state, &mut table.canvas);
        table.state.open.push(Screen::Sheet);
        table.shown.ask(&table.state, &mut table.canvas, |panel, cx| panel.opened(cx));
        table.settle();
        table
    }

    /// Carries out what the sheet asked for.
    fn settle(&mut self) {
        while !self.shown.orders.commands.is_empty() {
            for command in std::mem::take(&mut self.shown.orders.commands) {
                self.sent.push(command.clone());
                for what in self.demo.carry_out(&mut self.state, command).changed {
                    self.shown.ask(&self.state, &mut self.canvas, |panel, cx| panel.changed(what, cx));
                }
            }
        }
    }

    fn key(&mut self, key: Key) -> Pressed {
        let pressed = self.shown.key(&self.state, &mut self.canvas, key, Mods::default());
        self.settle();
        pressed
    }

    /// Lets the lists glide to their places.
    fn glide(&mut self) {
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(8));
            self.shown.ask(&self.state, &mut self.canvas, |panel, cx| panel.woke(cx));
        }
    }

    fn write(&mut self, words: &str) {
        assert!(self.shown.letters(&self.state, &mut self.canvas, words));
    }

    fn point(&mut self, pointer: Pointer) {
        self.shown.pointer(&self.state, &mut self.canvas, pointer, Mods::default());
        self.settle();
    }

    fn press(&mut self, x: f32, y: f32) {
        let at = Point { x, y };
        self.point(Pointer::Down(at, Button::Left, 1));
        self.point(Pointer::Up(at, Button::Left));
    }

    fn names(&self) -> Vec<Named> {
        self.shown.panel.names(&self.shown.view(&self.state))
    }

    /// The middle of the place with this name.
    fn find(&self, name: &str) -> Point {
        let names = self.names();
        let found = names.iter().find(|named| named.name.starts_with(name));
        found.unwrap_or_else(|| panic!("{name} is missing")).area.center()
    }

    fn paint(&mut self) {
        let area = self.shown.inside();
        let (shown, state) = (&mut self.shown, &self.state);
        self.canvas.picture_of((area.w as u32, area.h as u32), 1.0, |canvas| shown.paint(state, canvas, area)).unwrap();
    }
}

#[test]
fn every_state_can_be_painted() {
    let _turn = words::speak(Language::Korean);
    for width in [1080.0, 1280.0, 1600.0, 2560.0] {
        let mut table = Table::new(Part::Usual, width);
        table.paint();
        table.state.sounds.muted = true;
        table.state.song.iter_mut().for_each(|song| (song.length, song.cover) = (Duration::ZERO, None));
        table.state.weather.iter_mut().for_each(|weather| weather.hours.truncate(1));
        table.paint();
        table.state.weather = None;
        table.paint();
        table.state.settings.city = None;
        (table.state.song, table.state.sounds) = (None, Default::default());
        table.state.clips.clear();
        (table.state.notes.todos, table.state.notes.plans) = (Vec::new(), Vec::new());
        table.shown.ask(&table.state, &mut table.canvas, |panel, cx| panel.changed(What::Settings, cx));
        table.paint();
        assert!(table.names().iter().any(|named| named.name.trim() == words::pick_city()));
    }
}

#[test]
fn tab_goes_through_all_sections() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1600.0);
    let near = |table: &mut Table| {
        table.key(Key::Tab);
        table.paint();
    };
    (0..5).for_each(|_| near(&mut table));
    assert_eq!(table.key(Key::Escape), Pressed::Leave);
}

#[test]
fn arrows_reach_everything_that_can_be_seen() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1600.0);
    let mut sheet = Sheet::default();
    let view = table.shown.view(&table.state);
    sheet.lay(&mut table.canvas, &view);
    let seen: Vec<Spot> = sheet.places.iter().map(|place| place.spot.clone()).collect();
    let mut reached = vec![sheet.first_of(Section::Weather).unwrap()];
    let mut index = 0;
    while index < reached.len() {
        let area = sheet.place_of(&reached[index]).unwrap().area;
        for way in [Way::Left, Way::Right, Way::Up, Way::Down] {
            if let Some(next) = places::next(&sheet.places, area, way).filter(|next| !reached.contains(&next.spot)) {
                reached.push(next.spot.clone());
            }
        }
        index += 1;
    }
    let missing: Vec<&Spot> = seen.iter().filter(|spot| !reached.contains(spot)).collect();
    assert!(missing.is_empty(), "{missing:?}");
    for spot in &seen {
        assert!(sheet.name(spot, &view).is_some_and(|(name, _)| !name.trim().is_empty()), "{spot:?} has no name");
    }
}

#[test]
fn tasks_are_written_ticked_and_removed() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Notes, 1600.0);
    let count = table.state.notes.todos.len();
    // The first word comes from the Korean input method, syllable by syllable.
    assert!(table.shown.compose(&table.state, &mut table.canvas, "화"));
    table.paint();
    assert!(table.shown.compose(&table.state, &mut table.canvas, "화부"));
    assert!(table.shown.commit(&table.state, &mut table.canvas, "화분"));
    table.write(" 옮기기");
    table.key(Key::Enter);
    assert_eq!(table.state.notes.todos.len(), count + 1);
    table.glide();
    let at = table.find("화분 옮기기");
    table.press(at.x, at.y);
    assert!(table.state.notes.todos.last().unwrap().done);
    table.point(Pointer::Move(at));
    let at = table.find("지우기 화분 옮기기");
    table.press(at.x, at.y);
    assert_eq!(table.state.notes.todos.len(), count);
}

#[test]
fn appointments_are_written_on_the_shown_day() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Calendar, 1600.0);
    let count = table.state.notes.plans.len();
    let at = table.find("12월 26일");
    table.press(at.x, at.y);
    let at = table.find("일정 적기");
    table.press(at.x, at.y);
    table.write("오후 3시 온실 회의");
    table.key(Key::Enter);
    assert_eq!(table.state.notes.plans.len(), count + 1);
    let plan = table.state.notes.plans.iter().find(|plan| plan.title == "온실 회의").unwrap();
    assert_eq!((plan.date.day, plan.begin), (26, Some(900)));
    // Escape clears the line first and folds the sheet up after that.
    table.write("또");
    assert_eq!(table.key(Key::Escape), Pressed::Done);
    assert_eq!(table.key(Key::Escape), Pressed::Leave);
}

#[test]
fn a_copied_piece_is_copied_again_and_kept() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Clips, 1600.0);
    let clip = table.state.clips.iter().find(|clip| !clip.pinned).unwrap().clone();
    let at = table.find(&format!("{} {}", clips::kind_name(&clip.kind), clip.title));
    table.press(at.x, at.y);
    assert!(table.sent.iter().any(|command| matches!(command, Command::CopyAgain(id) if *id == clip.id)));
    let at = table.find(&format!("{} {}", words::pin(), clip.title));
    table.press(at.x, at.y);
    assert!(table.state.clips.iter().any(|known| known.id == clip.id && known.pinned));
}

#[test]
fn the_song_is_sought_when_the_slider_is_let_go() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Music, 1600.0);
    let at = table.find("재생 위치");
    table.point(Pointer::Down(at, Button::Left, 1));
    table.point(Pointer::Move(Point { x: at.x + 40.0, ..at }));
    assert!(!table.sent.iter().any(|command| matches!(command, Command::Media(_))));
    table.point(Pointer::Up(Point { x: at.x + 40.0, ..at }, Button::Left));
    assert_eq!(table.sent.iter().filter(|command| matches!(command, Command::Media(MediaWish::Seek(_)))).count(), 1);
}
