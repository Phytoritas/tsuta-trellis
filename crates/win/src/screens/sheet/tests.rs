//! The sheet as a whole, driven like the program drives it. No window is shown and no engine runs.

use super::places::{Deed, Way};
use super::*;
use crate::demo::{self, Demo};
use crate::engine::Engine;
use crate::screens::Screen;
use crate::shown::{Pressed, Shown};
use crate::words;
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
    fn new(part: Part, width: f32, height: f32) -> Table {
        let mut state = demo::state_of(Some(Screen::Sheet), part, false);
        state.open.push(Screen::Sheet);
        let screen = Rect::new(0.0, 0.0, width, height);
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

    fn keys(&mut self, keys: &[Key]) {
        keys.iter().for_each(|key| assert_eq!(self.key(*key), Pressed::Done, "{key:?}"));
    }

    fn press_name(&mut self, name: &str) {
        let at = self.find(name);
        self.press(at.x, at.y);
    }

    fn chosen(&self) -> Vec<String> {
        self.names().into_iter().filter(|named| named.role == Role::Entry(true)).map(|named| named.name).collect()
    }

    fn everything_changed(&mut self) {
        for what in [What::Song, What::Sounds, What::Clips, What::Notes, What::Weather, What::Desks, What::Day, What::Settings] {
            self.shown.ask(&self.state, &mut self.canvas, |panel, cx| panel.changed(what, cx));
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

const SECTIONS: [Section; 7] = Section::ALL;

#[test]
fn the_first_syllable_and_the_results_stay_in_the_sheet() {
    let _turn = crate::words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1280.0, 720.0);
    let pane = table.shown.area;
    let inner = parts::inner(pane);
    assert_eq!((inner.center().x, inner.y), (640.0, BAR_HEIGHT + BELOW_BAR));
    assert!(!table.sent.iter().any(|command| matches!(command, Command::Find { .. })));
    let line = table.find("한 줄 찾기");
    let showing_glance = |table: &Table| table.names().iter().any(|item| item.name == "클립보드 열기");
    assert!(showing_glance(&table));
    // Composition can begin before the first paint.
    for syllable in ["ㅌ", "토"] {
        assert!(table.shown.compose(&table.state, &mut table.canvas, syllable));
        table.settle();
        table.paint();
        let field = table.shown.panel.field().unwrap();
        assert_eq!(field.text(), syllable);
        assert!(field.composing().is_some());
        assert!(!showing_glance(&table));
    }
    assert!(table.shown.commit(&table.state, &mut table.canvas, "토"));
    table.write("마토");
    table.settle();
    table.paint();
    assert_eq!(table.shown.panel.field().unwrap().text(), "토마토");
    assert_eq!(table.find("한 줄 찾기"), line);
    assert_eq!(table.shown.area, pane);
    assert!(table.names().iter().any(|item| item.name.starts_with("토마토 안내서")));
    table.keys(&[Key::Tab, Key::Escape]);
    assert!(showing_glance(&table));
    assert_eq!(table.find("한 줄 찾기"), line);
    assert_eq!(table.key(Key::Escape), Pressed::Leave);
}

#[test]
fn recent_files_clearing_the_line_and_writing_in_another_section() {
    let _turn = crate::words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1600.0, 900.0);
    let glance = table.chosen();
    table.press_name("한 줄 찾기");
    assert!(table.names().iter().any(|item| item.name.starts_with("토마토 안내서")));
    table.write("1");
    table.keys(&[Key::Backspace]);
    assert_eq!(table.chosen(), glance);
    table.write("2+3");
    table.settle();
    table.paint();
    table.press_name("메모");
    assert_eq!(table.chosen()[0], "메모");
    let before = table.sent.len();
    table.press_name("할 일 적기");
    table.write("물을 줘요");
    table.settle();
    assert_eq!(table.shown.panel.field().unwrap().text(), "물을 줘요");
    assert!(!table.sent[before..].iter().any(|command| matches!(command, Command::Find { .. })));
    table.press_name("지금 한눈에");
    assert_eq!(table.shown.panel.field().unwrap().text(), "");
}

/// Opens each section with its key and does something there.
fn in_every_section(table: &mut Table, mut act: impl FnMut(&mut Table, Section)) {
    for section in SECTIONS {
        let digit = char::from(b'1' + section.index() as u8);
        let mods = Mods { ctrl: true, ..Mods::default() };
        table.shown.key(&table.state, &mut table.canvas, Key::Letter(digit), mods);
        table.settle();
        assert!(table.chosen().contains(&section.name().to_owned()), "{section:?}");
        act(table, section);
    }
}

#[test]
fn every_state_can_be_painted_in_every_size() {
    let _turn = words::speak(Language::Korean);
    for (width, height) in [(1600.0, 900.0), (1280.0, 720.0), (1000.0, 560.0), (800.0, 480.0)] {
        let mut table = Table::new(Part::Usual, width, height);
        in_every_section(&mut table, |table, _| table.paint());
        table.state.sounds.muted = true;
        table.state.song.iter_mut().for_each(|song| (song.length, song.cover) = (Duration::ZERO, None));
        if let Some(weather) = &mut table.state.weather {
            weather.day = None;
            weather.hours.truncate(1);
        }
        table.everything_changed();
        in_every_section(&mut table, |table, _| table.paint());
        table.state.weather = None;
        table.everything_changed();
        in_every_section(&mut table, |table, _| table.paint());
        table.state.settings.city = None;
        (table.state.song, table.state.sounds) = Default::default();
        table.state.clips.clear();
        table.state.desks.clear();
        (table.state.notes.todos, table.state.notes.plans) = Default::default();
        table.everything_changed();
        in_every_section(&mut table, |table, _| {
            table.paint();
            table.keys(&[Key::Down, Key::Up, Key::Tab]);
        });
    }
}

#[test]
fn the_keys_reach_everything_and_everything_has_a_name() {
    for language in [Language::Korean, Language::English] {
        let _turn = words::speak(language);
        let mut table = Table::new(Part::Usual, 1600.0, 900.0);
        for section in SECTIONS {
            let mut sheet = Sheet { section, ..Sheet::default() };
            table.shown.ask(&table.state, &mut table.canvas, |_, cx| sheet.layers(cx));
            let view = table.shown.view(&table.state);
            for place in &sheet.places {
                let name = sheet.name(&place.spot, &view);
                assert!(name.is_some_and(|(name, _)| !name.trim().is_empty()), "{:?} has no name", place.spot);
            }
            // Within a part the arrows go from each place to each other one.
            for zone in sheet.zones() {
                // The box of a task lies on its row and is ticked with Space.
                let is_mine = |place: &places::Place, zone| {
                    place.zone == zone && !place.seen.is_empty() && !matches!(place.spot, Spot::Tick(_))
                };
                let mine: Vec<places::Place> = sheet.places.iter().filter(|place| is_mine(place, *zone)).cloned().collect();
                let Some(first) = sheet.first_of(*zone) else { continue };
                let mut reached = vec![first];
                let mut index = 0;
                while index < reached.len() {
                    let area = sheet.area_of(&reached[index]).unwrap();
                    for way in [Way::Left, Way::Right, Way::Up, Way::Down] {
                        let others = mine.iter().filter(|place| place.spot != reached[index]);
                        if let Some(next) = places::next(others, area, way).filter(|next| !reached.contains(&next.spot)) {
                            reached.push(next.spot.clone());
                        }
                    }
                    index += 1;
                }
                let missing: Vec<&Spot> = mine.iter().map(|place| &place.spot).filter(|spot| !reached.contains(spot)).collect();
                assert!(missing.is_empty(), "{section:?} {zone:?} {missing:?}");
            }
        }
    }
}

#[test]
fn the_outline_follows_the_choice_and_the_list() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1600.0, 900.0);
    let clip = table.state.clips[1].clone();
    let more = (1..40).map(|number| crate::state::Clip { id: 1000 + number, ..clip.clone() });
    table.state.clips.extend(more);
    let mut sheet = Sheet { section: Section::Clips, ..Sheet::default() };
    let mut ask = |act: &mut dyn FnMut(&mut Sheet, &mut Cx)| {
        table.shown.ask(&table.state, &mut table.canvas, |_, cx| act(&mut sheet, cx));
    };
    let band = |sheet: &Sheet| sheet.vine.entry_band().unwrap();
    ask(&mut |sheet, cx| {
        sheet.layers(cx);
        assert_eq!(band(sheet), (INSET, 38.0));
        sheet.answer(Key::Down, Mods::default(), cx);
        assert!(band(sheet).0 < 40.0 && sheet.vine.is_moving());
    });
    std::thread::sleep(Duration::from_millis(16));
    ask(&mut |sheet, cx| {
        sheet.keep_time(cx);
        assert!(band(sheet).0 > INSET && band(sheet).0 < 40.0 + INSET);
        sheet.answer(Key::End, Mods::default(), cx);
    });
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(8));
        ask(&mut |sheet, cx| sheet.keep_time(cx));
    }
    ask(&mut |sheet, _| {
        let last = sheet.entries.len() as f32 - 1.0;
        assert_eq!((band(sheet).0, sheet.list.at), (last * 40.0 + INSET, sheet.list.most));
        assert!(!sheet.vine.is_moving() && sheet.list.most > 0.0);
    });
}

#[test]
fn the_bar_opens_the_part_it_names() {
    let _turn = words::speak(Language::Korean);
    let parts = [
        (Part::Usual, Section::Glance),
        (Part::Clips, Section::Clips),
        (Part::Notes, Section::Notes),
        (Part::Calendar, Section::Plans),
        (Part::Weather, Section::Sky),
        (Part::Desks, Section::Desks),
    ];
    for (part, section) in parts {
        let table = Table::new(part, 1600.0, 900.0);
        assert_eq!(table.chosen()[0], section.name(), "{part:?}");
    }
}

#[test]
fn escape_goes_back_one_step_after_the_other() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Notes, 1600.0, 900.0);
    table.write("화분");
    // The bar opened this part. First the line is empty, then the pane goes.
    table.keys(&[Key::Escape]);
    assert_eq!(table.key(Key::Escape), Pressed::Leave);

    // From another part the way leads over everything at a glance.
    let mut table = Table::new(Part::Usual, 1600.0, 900.0);
    table.press_name("메모 열기");
    assert!(table.shown.caret().is_none());
    assert_eq!(table.chosen()[0], Section::Notes.name());
    table.keys(&[Key::Escape]);
    assert_eq!(table.chosen()[0], Section::Glance.name());
    assert_eq!(table.key(Key::Escape), Pressed::Leave);
}

#[test]
fn a_part_opens_when_it_is_pressed_and_the_pane_stays() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1600.0, 900.0);
    let area = table.shown.area;
    table.press_name("클립보드 열기");
    assert_eq!(
        table.chosen(),
        ["클립보드".to_owned(), format!("모두 {}", table.state.clips.len()), table.state.clips[0].title.clone()]
    );
    table.press_name("지금 한눈에");
    assert_eq!(table.chosen()[0], "지금 한눈에");
    assert_eq!(table.shown.area, area);
}

#[test]
fn tasks_are_written_changed_ticked_and_removed() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Notes, 1600.0, 900.0);
    let count = table.state.notes.todos.len();
    // The first word comes from the Korean input method, syllable by syllable.
    assert!(table.shown.compose(&table.state, &mut table.canvas, "화"));
    table.paint();
    assert!(table.shown.compose(&table.state, &mut table.canvas, "화부"));
    assert!(table.shown.commit(&table.state, &mut table.canvas, "화분"));
    table.write(" 옮기기");
    table.keys(&[Key::Enter]);
    assert_eq!(table.state.notes.todos.len(), count + 1);
    assert!(table.chosen().contains(&"화분 옮기기".to_owned()));
    let last = |table: &Table| table.state.notes.todos.iter().max_by_key(|todo| todo.id).unwrap().clone();

    // From the line to the row, and into its words.
    table.keys(&[Key::Down, Key::Enter, Key::End]);
    table.write(" 둘");
    table.keys(&[Key::Enter]);
    assert_eq!(last(&table).text, "화분 옮기기 둘");
    table.keys(&[Key::Enter]);
    table.write("아니");
    table.keys(&[Key::Escape]);
    assert_eq!(last(&table).text, "화분 옮기기 둘");

    table.keys(&[Key::Space]);
    assert!(last(&table).done);
    table.press_name("끝낸 일");
    table.keys(&[Key::End]);
    assert!(table.chosen().contains(&"화분 옮기기 둘".to_owned()));
    table.keys(&[Key::Delete]);
    assert_eq!(table.state.notes.todos.len(), count);
}

#[test]
fn appointments_are_written_changed_and_removed() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Calendar, 1600.0, 900.0);
    let count = table.state.notes.plans.len();
    table.press_name("12월 26일");
    table.press_name("일정 적기");
    table.write("오후 3시 온실 회의");
    table.keys(&[Key::Enter]);
    let plan = |table: &Table| table.state.notes.plans.iter().find(|plan| plan.title == "온실 회의").cloned();
    assert_eq!(plan(&table).map(|plan| (plan.date.day, plan.begin)), Some((26, Some(900))));

    // A time that says nothing is asked for again, and Escape leaves everything as it was.
    table.keys(&[Key::Down, Key::Enter, Key::Tab]);
    let all = Mods { ctrl: true, ..Mods::default() };
    table.shown.key(&table.state, &mut table.canvas, Key::Letter('A'), all);
    table.write("언젠가");
    table.keys(&[Key::Enter]);
    assert!(table.shown.caret().is_some() && plan(&table).unwrap().begin == Some(900));
    table.shown.key(&table.state, &mut table.canvas, Key::Letter('A'), all);
    table.write("12월 28일 오후 5시");
    table.keys(&[Key::Enter]);
    assert_eq!(plan(&table).map(|plan| (plan.date.day, plan.begin)), Some((28, Some(1020))));
    assert_eq!(table.state.notes.plans.len(), count + 1);
    assert!(table.chosen().contains(&"온실 회의".to_owned()));
    table.keys(&[Key::Delete]);
    assert_eq!((plan(&table), table.state.notes.plans.len()), (None, count));
}

#[test]
fn a_copied_piece_is_copied_again_kept_and_removed() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Clips, 1600.0, 900.0);
    let clip = table.state.clips.iter().find(|clip| !clip.pinned).unwrap().clone();
    table.press_name(&clip.title);
    assert!(!table.sent.iter().any(|command| matches!(command, Command::CopyAgain(_))));
    table.keys(&[Key::Enter]);
    assert!(table.sent.iter().any(|command| matches!(command, Command::PasteClip(id) if *id == clip.id)));
    assert!(!table.sent.iter().any(|command| matches!(command, Command::CopyAgain(_))));
    table.press_name("다시 복사");
    assert!(table.sent.iter().any(|command| matches!(command, Command::CopyAgain(id) if *id == clip.id)));
    let ctrl = Mods { ctrl: true, ..Mods::default() };
    assert_eq!(table.shown.key(&table.state, &mut table.canvas, Key::Letter('D'), ctrl), Pressed::Done);
    table.settle();
    assert!(table.sent.iter().any(|command| matches!(command, Command::AddClip(id) if *id == clip.id)));
    table.press_name("고정하기");
    assert!(table.state.clips.iter().any(|known| known.id == clip.id && known.pinned));
    table.press_name("삭제");
    assert!(!table.state.clips.iter().any(|known| known.id == clip.id));
    // The next piece has taken its place.
    assert_eq!(table.chosen().len(), 3);
}

#[test]
fn the_song_is_sought_when_the_slider_is_let_go() {
    let _turn = words::speak(Language::Korean);
    for part in [Part::Usual, Part::Clips] {
        let mut table = Table::new(part, 1600.0, 900.0);
        let at = table.find("재생 위치");
        table.point(Pointer::Down(at, Button::Left, 1));
        table.point(Pointer::Move(Point { x: at.x + 40.0, ..at }));
        assert!(!table.sent.iter().any(|command| matches!(command, Command::Media(_))));
        table.point(Pointer::Up(Point { x: at.x + 40.0, ..at }, Button::Left));
        let sought = |command: &&Command| matches!(command, Command::Media(tsuta_shell::system::media::MediaWish::Seek(_)));
        assert_eq!(table.sent.iter().filter(sought).count(), 1);
    }
}

#[test]
fn the_buttons_do_what_they_say() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Usual, 1600.0, 900.0);
    in_every_section(&mut table, |table, section| {
        let mut sheet = Sheet { section, ..Sheet::default() };
        table.shown.ask(&table.state, &mut table.canvas, |_, cx| {
            sheet.layers(cx);
            let deeds = sheet.deeds(&cx.view);
            assert_eq!(deeds.iter().filter(|(_, button)| button.main).count(), usize::from(section != Section::Glance));
            for (deed, _) in deeds.into_iter().filter(|(deed, _)| *deed != Deed::Edit) {
                cx.orders.commands.clear();
                sheet.do_deed(deed, cx);
                assert!(!cx.orders.commands.is_empty(), "{section:?} {deed:?}");
            }
            cx.orders.commands.clear();
        });
    });
}

#[test]
fn task_time_parts_are_independent_and_checked_before_saving() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Notes, 1280.0, 720.0);
    table.write("잎 사진 고르기");
    table.keys(&[Key::Enter, Key::Down, Key::Enter, Key::Tab]);
    let task = |table: &Table| table.state.notes.todos.last().unwrap().clone();
    let original = task(&table);
    table.press_name("저장");
    table.press_name("고치기");
    table.keys(&[Key::Tab]);
    assert_eq!(original.created, Some(crate::when::seconds(table.state.now)));
    table.write("2026-02-29");
    table.keys(&[Key::Enter]);
    assert_eq!(task(&table), original);
    table.paint();
    let day = table.find("날짜");
    assert_eq!(table.shown.caret().unwrap().center().y, day.y);
    let replace = |table: &mut Table, text: &str| {
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        table.shown.key(&table.state, &mut table.canvas, Key::Letter('A'), ctrl);
        if text.is_empty() {
            table.keys(&[Key::Delete]);
        } else {
            table.write(text);
        }
    };
    replace(&mut table, "2028-02-29");
    table.keys(&[Key::Tab]);
    table.write("24:00");
    table.keys(&[Key::Enter]);
    assert_eq!(task(&table), original);
    table.paint();
    assert_eq!(table.shown.caret().unwrap().center().y, table.find("시간").y);
    replace(&mut table, "00:00");
    table.keys(&[Key::Enter]);
    assert_eq!((task(&table).date, task(&table).minute), (Date::new(2028, 2, 29), Some(0)));
    table.keys(&[Key::Enter, Key::Tab, Key::Tab, Key::Delete, Key::Enter]);
    assert_eq!((task(&table).date, task(&table).minute), (Date::new(2028, 2, 29), None));
    table.keys(&[Key::Enter, Key::Tab, Key::Delete, Key::Tab]);
    table.write("23:59");
    table.keys(&[Key::Enter]);
    assert_eq!((task(&table).date, task(&table).minute, task(&table).created), (None, Some(1439), original.created));
}

#[test]
fn memos_have_a_title_and_text_and_never_tick_a_task() {
    let _turn = words::speak(Language::Korean);
    for (w, h) in [(1600.0, 900.0), (800.0, 480.0)] {
        let mut table = Table::new(Part::Notes, w, h);
        let tasks = table.state.notes.todos.clone();
        let count = table.state.notes.memos.len();
        table.press_name("짧은 메모");
        table.press_name("새 메모 쓰기");
        table.write("그만두기");
        table.press_name(&table.state.notes.memos[0].title.clone());
        assert!(table.shown.caret().is_none());
        assert_eq!(table.state.notes.memos.len(), count);
        table.press_name("새 메모 쓰기");
        table.write("사진");
        table.keys(&[Key::Tab]);
        table.paint();
        let body = table.find("메모 내용");
        let before = table.shown.caret().unwrap();
        assert_eq!(before.center().y, body.y);
        assert!(table.shown.compose(&table.state, &mut table.canvas, "온"));
        table.paint();
        assert!(table.shown.caret().unwrap().x > before.x);
        assert!(table.shown.commit(&table.state, &mut table.canvas, "온실"));
        table.keys(&[Key::Enter]);
        let id = table.state.notes.memos[0].id;
        assert_eq!(table.state.notes.memos.len(), count + 1);
        assert!(table.chosen().contains(&"사진".to_owned()));
        table.keys(&[Key::Space, Key::Enter, Key::Tab, Key::End]);
        table.write(" 사진");
        table.press_name("저장");
        let memo = &table.state.notes.memos[0];
        assert_eq!((memo.id, memo.text.as_str()), (id, "온실 사진"));
        table.keys(&[Key::Enter]);
        table.write("바꾸지 않음");
        table.keys(&[Key::Escape, Key::Delete]);
        assert_eq!(table.state.notes.memos.len(), count);
        assert!(table.state.notes.memos.iter().all(|m| m.id != id));
        assert_eq!(table.state.notes.todos, tasks);
        // Closing the sheet keeps what was written so far.
        table.press_name("새 메모 쓰기");
        table.write("덩굴");
        table.shown.ask(&table.state, &mut table.canvas, |panel, cx| panel.closing(cx));
        table.settle();
        assert_eq!(table.state.notes.memos[0].title, "덩굴");
    }
}

#[test]
fn memo_only_appointment_changes_preserve_time_and_identity() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Calendar, 1600.0, 900.0);
    let old = table.state.notes.plans.iter().find(|p| !p.memo.is_empty()).unwrap().clone();
    table.press_name(&old.title);
    table.keys(&[Key::Enter, Key::Tab, Key::Tab]);
    table.paint();
    let area = table.find("메모 내용");
    assert_eq!(table.shown.caret().unwrap().center().y, area.y);
    table.write("온실 사진 2장");
    table.keys(&[Key::Enter]);
    let changed = table.state.notes.plans.iter().find(|plan| plan.id == old.id).unwrap();
    assert_eq!(changed, &crate::notes::Plan { memo: "온실 사진 2장".into(), ..old });
    assert!(!table.sent.iter().any(|command| matches!(command, Command::RemovePlan(_))));
}

#[test]
fn calendars_between_the_month_the_list_and_the_appointment_editor() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Calendar, 1920., 1080.);
    demo::calendars(&mut table.state, "busy-day");
    table.everything_changed();
    table.paint();
    table.press_name("캘린더 연결");
    assert!(matches!(table.sent.last(), Some(Command::Open(Screen::Calendars, Part::Usual))));
    table.press_name("일정 적기");
    table.keys(&[Key::Tab, Key::Enter]);
    let Some(Command::Menu(menu)) = table.sent.last() else { panic!() };
    assert_eq!(menu.items.len(), 4);
    assert!(menu.items[2].ticked && menu.items[2].text.contains("온실 연구팀"));
    let choice = menu.items.last().unwrap().command.clone().unwrap();
    table.shown.orders.commands.push(choice);
    table.settle();
    assert!(matches!(table.state.settings.calendar, Some(crate::calendars::Destination::Kakao(_))));
    table.press_name("일정 적기");
    table.write("오후 4시 연구실 회의");
    table.keys(&[Key::Enter]);
    let id = table.state.plans().find(|p| p.title == "연구실 회의").unwrap().id;
    assert_eq!(table.state.calendars.event(id).unwrap().id.service, tsuta_agenda::Service::Kakao);
    assert!(table.chosen().iter().any(|s| s.starts_with("연구실 회의")));
    table.keys(&[Key::Down, Key::Enter]);
    let replace = |table: &mut Table, text: &str| {
        let all = Mods { ctrl: true, ..Mods::default() };
        table.shown.key(&table.state, &mut table.canvas, Key::Letter('A'), all);
        table.write(text);
    };
    replace(&mut table, "겨울 연구실 회의");
    table.keys(&[Key::Tab]);
    replace(&mut table, "12월 24일 오후 5시");
    table.keys(&[Key::Tab]);
    replace(&mut table, "온실 앞에서 만나요");
    table.keys(&[Key::Enter]);
    let plan = table.state.plan(id).unwrap();
    assert_eq!((&*plan.title, plan.begin, &*plan.memo), ("겨울 연구실 회의", Some(1020), "온실 앞에서 만나요"));
    table.keys(&[Key::Delete]);
    assert!(table.state.plan(id).is_none());
    assert!(table.state.notes.plans.iter().all(|p| !p.title.contains("연구실")));
    table.press_name("다음 달");
    assert!(matches!(table.sent.last(), Some(Command::Calendar(crate::calendars::Action::Month(day))) if day.month == 1));
}

#[test]
fn calendars_with_restricted_titles_and_events_that_changed_during_an_edit() {
    let _turn = words::speak(Language::Korean);
    let mut table = Table::new(Part::Calendar, 1920., 1080.);
    demo::calendars(&mut table.state, "busy-day");
    table.everything_changed();
    table.press_name("톡캘린더 일정");
    table.keys(&[Key::Enter, Key::Delete]);
    assert!(!table.sent.iter().any(|c| matches!(c, Command::RemovePlan(_))));
    assert!(!table.names().iter().any(|n| matches!(n.name.as_str(), "고치기" | "삭제")));
    assert!(table.chosen().iter().any(|s| s.contains("시간만 알려 줘요")));
    table.press_name("겨울철 온실");
    assert!(table.chosen().iter().any(|s| s.contains("이날 일정만")));
    table.keys(&[Key::Enter]);
    table.write("가");
    let service = tsuta_agenda::Service::Google;
    let mut events = table.state.calendars.events_of(service);
    events.iter_mut().find(|e| e.repeats).unwrap().memo = "도서관에서 만나요".to_owned();
    table.state.calendar_news(tsuta_agenda::News::Events(service, events.into()), &mut crate::engine::Reply::default());
    table.everything_changed();
    table.keys(&[Key::Enter]);
    assert!(!table.sent.iter().any(|c| matches!(c, Command::ChangePlan(_))));
    assert!(table.sent.iter().any(|c| matches!(c, Command::Say(s) if s.contains("최신 내용"))));
    table.press_name("12월 25일");
    for title in ["출장", "야간 관측"] {
        assert!(table.names().iter().any(|n| n.name.starts_with(title)));
    }
}
