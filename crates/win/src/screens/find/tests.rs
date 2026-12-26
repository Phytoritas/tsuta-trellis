//! The screen with the contents of the pictures and a real search, but without a window.

use super::*;
use crate::demo::{self, Demo};
use crate::engine::Engine;
use crate::screens::Screen;
use crate::shown::{Pressed, Shown};
use crate::state::Part;
use trellis_words::Language;
use tsuta_ui::graphics::Device;
use tsuta_ui::layers::Stage;

struct Desk {
    shown: Shown,
    canvas: Canvas,
    state: State,
    demo: Demo,
    /// Everything that was wanted beside searches and pictures.
    done: Vec<Command>,
    closed: bool,
}

impl Desk {
    fn open() -> Desk {
        Self::at(1600.0, 900.0)
    }

    fn at(width: f32, height: f32) -> Desk {
        let canvas = crate::assets::canvas(Device::quick().unwrap()).unwrap();
        let stage = Stage::without_window(&canvas.device, 1.0);
        let screen = Rect::new(0.0, 0.0, width, height);
        let room = Room { screen, work: screen, bar: Rect::new(0.0, 0.0, width, tsuta_ui::desk::BAR_HEIGHT), ..Room::default() };
        let shown = Shown::new(Some(Screen::Sheet), Screen::Sheet.panel(), stage, room, 1.0, Part::Usual);
        let (state, demo) = (demo::state(false), Demo::new(None));
        let mut desk = Desk { shown, canvas, state, demo, done: Vec::new(), closed: false };
        desk.shown.place(&desk.state, &mut desk.canvas);
        desk.shown.layers(&desk.state, &mut desk.canvas);
        desk.shown.ask(&desk.state, &mut desk.canvas, |panel, cx| panel.opened(cx));
        desk.settle();
        desk.done.retain(|command| !matches!(command, Command::AskWeather));
        desk
    }

    /// Lets the engine answer until nothing is left, then paints.
    fn settle(&mut self) {
        loop {
            self.closed |= self.shown.orders.close;
            let commands = std::mem::take(&mut self.shown.orders.commands);
            if commands.is_empty() {
                break;
            }
            // Only the newest question gets an answer, as with the engine of this PC.
            let newest = commands.iter().rposition(|command| matches!(command, Command::Find { .. }));
            for (index, command) in commands.into_iter().enumerate() {
                if matches!(command, Command::Find { .. }) && Some(index) != newest {
                    continue;
                }
                let reply = self.demo.carry_out(&mut self.state, command.clone());
                if !matches!(command, Command::Find { .. } | Command::StopFinding | Command::Thumbnails(_) | Command::Preview(..))
                {
                    self.done.push(command);
                }
                for what in reply.changed {
                    self.shown.ask(&self.state, &mut self.canvas, |panel, cx| panel.changed(what, cx));
                }
            }
        }
    }

    fn letters(&mut self, letters: &str) {
        for letter in letters.chars() {
            self.shown.letters(&self.state, &mut self.canvas, &letter.to_string());
        }
    }

    fn key(&mut self, key: Key, ctrl: bool) -> Pressed {
        self.shown.key(&self.state, &mut self.canvas, key, Mods { ctrl, ..Mods::default() })
    }

    fn text(&mut self) -> String {
        self.shown.panel.field().unwrap().text().to_owned()
    }
}

#[test]
fn run_uses_the_same_line_and_an_empty_backspace_goes_back_to_search() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.shown.orders.jobs.clear();
    desk.shown.letters(&desk.state, &mut desk.canvas, ">not");
    assert_eq!(desk.text(), "not");
    desk.shown.ask(&desk.state, &mut desk.canvas, |panel, cx| assert!(panel.demo("run-list", cx)));
    assert_eq!(desk.key(Key::Tab, false), Pressed::Done);
    assert_eq!(desk.text(), "notepad");
    let admin = Mods { ctrl: true, shift: true, alt: false };
    assert_eq!(desk.shown.key(&desk.state, &mut desk.canvas, Key::Enter, admin), Pressed::Done);
    let names = desk.shown.panel.names(&desk.shown.view(&desk.state));
    assert!(names.iter().any(|entry| entry.name.contains("시험 실행")));
    assert!(desk.shown.orders.jobs.is_empty() && !desk.shown.orders.close);
    desk.key(Key::Escape, false);
    assert_eq!(desk.text(), "");
    desk.key(Key::Backspace, false);
    assert_eq!(desk.shown.panel.names(&desk.shown.view(&desk.state))[0].name, words::find_line());
    desk.letters("온실");
    desk.settle();
    assert_eq!(desk.text(), "온실");
}

#[test]
fn run_history_removal_needs_another_press_and_tab_completes_a_folder() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.shown.part = Part::Run;
    desk.shown.ask(&desk.state, &mut desk.canvas, |panel, cx| {
        panel.opened(cx);
        assert!(panel.demo("run-list", cx));
    });
    let entries = |d: &Desk| {
        let names = d.shown.panel.names(&d.shown.view(&d.state));
        // The rail has its own entries, left of the field.
        let x = names[0].area.x;
        names.iter().filter(|name| matches!(name.role, Role::Entry(_)) && name.area.right() > x).count()
    };
    assert_eq!(entries(&desk), 5);
    desk.key(Key::Down, false);
    let shift = Mods { shift: true, ..Mods::default() };
    desk.shown.key(&desk.state, &mut desk.canvas, Key::Delete, shift);
    assert_eq!(entries(&desk), 5);
    desk.key(Key::Escape, false);
    assert_eq!(entries(&desk), 5);
    desk.shown.key(&desk.state, &mut desk.canvas, Key::Delete, shift);
    desk.key(Key::Enter, false);
    assert_eq!(entries(&desk), 4);
    desk.letters("D:\\");
    desk.shown.ask(&desk.state, &mut desk.canvas, |panel, cx| assert!(panel.demo("run-paths", cx)));
    desk.key(Key::Tab, false);
    assert_eq!(desk.text(), "D:\\온실 사진\\");
}

#[test]
fn power_and_recycle_bin_confirm_in_place_and_escape_cancels() {
    use crate::session::Action;
    use tsuta_shell::session::Power;
    let _turn = words::speak(Language::Korean);
    for line in ["로그아웃", "restart", "시스템 종료", "휴지통 비우기", "empty recycle bin"] {
        let mut desk = Desk::open();
        desk.letters(line);
        desk.settle();
        desk.key(Key::Enter, false);
        desk.settle();
        assert!(!desk.closed && desk.done.is_empty() && desk.shown.panel.confirming(), "{line} {:?}", desk.done);
        desk.key(Key::Escape, false);
        assert!(!desk.shown.panel.confirming() && !desk.text().is_empty());
        desk.key(Key::Enter, false);
        desk.key(Key::Enter, false);
        desk.settle();
        assert!(desk.closed);
        assert!(matches!(
            desk.done.as_slice(),
            [Command::System(Action::Power(Power::SignOut | Power::Restart | Power::ShutDown))] | [Command::EmptyBin(_)]
        ));
    }
    for line in ["잠금", "sleep", "hibernate"] {
        let mut desk = Desk::open();
        desk.letters(line);
        desk.settle();
        desk.key(Key::Enter, false);
        desk.settle();
        assert!(
            desk.closed
                && matches!(
                    desk.done.as_slice(),
                    [Command::System(Action::Power(Power::Lock | Power::Sleep | Power::Hibernate))]
                ),
            "{line} {:?}",
            desk.done
        );
    }
}

#[test]
fn end_by_name_only_offers_open_programs_and_first_asks_windows_to_close() {
    let _turn = words::speak(Language::Korean);
    for line in ["메모장 끝내기", "kill notepad", "kill Notepad.exe"] {
        let mut desk = Desk::open();
        let app = desk.state.apps.iter_mut().find(|app| !app.windows.is_empty()).unwrap();
        app.name = "메모장".into();
        app.key = "notepad".into();
        desk.letters(line);
        desk.settle();
        desk.key(Key::Enter, false);
        desk.settle();
        assert!(desk.shown.panel.confirming() && desk.done.is_empty() && !desk.closed, "{line}");
        desk.key(Key::Enter, false);
        desk.settle();
        assert!(!desk.shown.panel.confirming() && desk.done.is_empty());
    }
    let mut desk = Desk::open();
    desk.letters("kill excel");
    desk.settle();
    desk.key(Key::Enter, false);
    desk.settle();
    assert!(!desk.shown.panel.confirming() && !desk.closed && desk.done.is_empty());
}

#[test]
fn enter_waits_for_the_answer_to_the_whole_line() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("3840 / 2.4");
    assert_eq!(desk.key(Key::Enter, false), Pressed::Done);
    assert!(!desk.closed && desk.done.is_empty());
    desk.settle();
    assert!(desk.closed);
    assert!(matches!(&desk.done[0], Command::CopyText(text) if text == "1,600"));
}

#[test]
fn enter_in_a_syllable_finishes_it_once() {
    let _turn = words::speak(Language::Korean);
    // The input method gives the syllable before the key, after it, or not at all.
    for order in 0..3 {
        let mut desk = Desk::open();
        desk.letters("온");
        for part in ["ㅅ", "시", "실"] {
            desk.shown.compose(&desk.state, &mut desk.canvas, part);
        }
        desk.settle();
        assert_eq!(desk.text(), "온실");
        if order == 0 {
            desk.shown.commit(&desk.state, &mut desk.canvas, "실");
        }
        desk.key(Key::Enter, false);
        if order == 1 {
            desk.shown.commit(&desk.state, &mut desk.canvas, "");
        }
        assert_eq!(desk.text(), "온실");
        desk.settle();
        assert!(matches!(&desk.done[..], [Command::OpenHit(path)] if path.ends_with("온실")), "{order} {:?}", desk.done);
        assert!(desk.closed);
    }
}

#[test]
fn escape_empties_the_line_before_it_closes() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("온실");
    desk.settle();
    assert_eq!(desk.key(Key::Escape, false), Pressed::Done);
    assert_eq!(desk.text(), "");
    assert_eq!(desk.key(Key::Escape, false), Pressed::Leave);
}

#[test]
fn a_file_is_opened_found_and_copied_with_keys() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("지난주 온실 사진");
    desk.settle();
    desk.key(Key::Down, false);
    desk.key(Key::Letter('C'), true);
    desk.settle();
    assert!(matches!(&desk.done[0], Command::CopyText(path) if path.ends_with("익어 가는 화방.jpg")));
    assert!(!desk.closed);
    desk.key(Key::Enter, true);
    desk.settle();
    assert!(matches!(desk.done.last(), Some(Command::OpenFolderOf(path)) if path.ends_with("익어 가는 화방.jpg")));
    assert!(desk.closed);
}

#[test]
fn everything_that_can_be_pressed_has_a_name() {
    let _turn = words::speak(Language::Korean);
    for line in ["", "지난주 온실 사진", "3840 / 2.4", "내일 오전 9시 회의", "없는 이름 파일"] {
        let mut desk = Desk::open();
        if line.is_empty() {
            desk.key(Key::Down, false);
        }
        desk.letters(line);
        desk.settle();
        let area = desk.shown.inside();
        desk.shown.paint(&desk.state, &mut desk.canvas, area);
        let names = desk.shown.panel.names(&desk.shown.view(&desk.state));
        assert!(names.iter().all(|named| !named.name.trim().is_empty() && !named.area.is_empty()), "{line}");
        let mut reached = 0;
        for named in names.iter().filter(|named| matches!(named.role, Role::Button | Role::Entry(_))) {
            let center = named.area.center();
            desk.shown.pointer(&desk.state, &mut desk.canvas, Pointer::Move(center), Mods::default());
            assert_eq!(desk.shown.cursor.or(desk.shown.orders.cursor), Some(Cursor::Hand), "{} in {line}", named.name);
            reached += 1;
        }
        assert!(reached >= 5, "{line}");
    }
}

#[test]
fn only_visible_rows_have_a_picture() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("사진");
    desk.settle();
    let (mut find, mut orders) = (Find { sent: "사진".to_owned(), limit: MOST, ..Find::default() }, Orders::default());
    let view = desk.shown.view(&desk.state);
    let mut cx = Cx { view, stage: &desk.shown.stage, canvas: &mut desk.canvas, orders: &mut orders };
    find.layers(parts::inner(cx.area), &mut cx);
    find.take(desk.state.find.answer.clone().unwrap(), &mut cx);
    assert!(find.demo("many:5000", &mut cx));
    assert_eq!(find.list.rows.len(), 5001);
    for place in [0.0, 1000.0, 200_000.0, f32::MAX] {
        find.scroll_to(place, Motion::AT_ONCE, &mut cx);
        let visible = (find.places.list.h / (L.row + L.row_apart)).ceil() as usize;
        assert!((visible - 1..=visible + 1).contains(&find.layers.as_ref().unwrap().rows.len()));
    }
}

#[test]
fn the_chosen_row_never_rests_in_a_soft_end() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("사진");
    desk.settle();
    let (mut find, mut orders) = (Find { sent: "사진".to_owned(), limit: MOST, ..Find::default() }, Orders::default());
    let view = desk.shown.view(&desk.state);
    let mut cx = Cx { view, stage: &desk.shown.stage, canvas: &mut desk.canvas, orders: &mut orders };
    find.layers(parts::inner(cx.area), &mut cx);
    find.take(desk.state.find.answer.clone().unwrap(), &mut cx);
    find.demo("many:200", &mut cx);
    let (room, furthest) = (find.places.list.h, find.furthest(&find.places));
    for by in [1, 1, 8, 8, 1, -1, 8, -8, -8, -1, 150, -1, 60, -300] {
        find.step(by, &mut cx);
        let (top, height) = find.list.span(find.at);
        let (above, below) = (top - find.scroll, room - (top + height - find.scroll));
        assert!(above >= EDGE - 0.5 || find.scroll == 0.0 && above >= 0.0, "{by} {above}");
        assert!(below >= EDGE - 0.5 || find.scroll == furthest && below >= 0.0, "{by} {below}");
    }
}

#[test]
fn the_drawer_keeps_the_chosen_file_and_the_search_open() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("지난주 온실 사진");
    desk.settle();
    desk.key(Key::Down, false);
    assert_eq!(desk.key(Key::Letter('D'), true), Pressed::Done);
    desk.settle();
    let area = desk.shown.inside();
    desk.shown.paint(&desk.state, &mut desk.canvas, area);
    let button =
        desk.shown.panel.names(&desk.shown.view(&desk.state)).into_iter().find(|named| named.name == "서랍에 담기").unwrap();
    let at = button.area.center();
    for pointer in [Pointer::Down(at, Button::Left, 1), Pointer::Up(at, Button::Left)] {
        desk.shown.pointer(&desk.state, &mut desk.canvas, pointer, Mods::default());
    }
    desk.settle();
    assert!(!desk.closed);
    assert_eq!(desk.done.len(), 2);
    assert!(desk.done.iter().all(|command| matches!(command, Command::AddToDrawer(files)
        if files.len() == 1 && files[0].ends_with("익어 가는 화방.jpg"))));
}

#[test]
fn all_four_file_actions_fit_beside_the_results() {
    for language in [Language::English, Language::Korean] {
        let _turn = words::speak(language);
        for (width, height) in [(1600.0, 900.0), (800.0, 480.0)] {
            let mut desk = Desk::at(width, height);
            desk.key(Key::Down, false);
            desk.settle();
            let area = desk.shown.inside();
            desk.shown.paint(&desk.state, &mut desk.canvas, area);
            let pane = parts::inner(area);
            let line = desk.shown.panel.field().unwrap().area;
            let bottom = pane.bottom() - L.foot - 12.0;
            let buttons = desk.shown.panel.names(&desk.shown.view(&desk.state));
            let actions: Vec<_> = buttons
                .iter()
                .filter(|item| matches!(item.role, Role::Button) && item.area.x > line.x && item.area.bottom() == bottom)
                .collect();
            assert_eq!(actions.len(), 4);
            for action in actions {
                assert!(action.area.right() <= pane.right() - L.side_right + 0.1, "{}", action.name);
            }
        }
    }
}

#[test]
fn the_drawer_waits_for_a_new_question_and_ignores_non_files() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("3840 / 2.4");
    desk.key(Key::Letter('D'), true);
    desk.settle();
    assert!(desk.done.is_empty());
    desk.letters(" + 2");
    desk.key(Key::Escape, false);
    desk.letters("온실");
    desk.key(Key::Letter('D'), true);
    desk.settle();
    assert!(matches!(&desk.done[..], [Command::AddToDrawer(files)] if files[0].ends_with("온실")));
    // Clearing the field must not put the stale, still visible result in the drawer.
    desk.key(Key::Escape, false);
    desk.key(Key::Down, false);
    desk.key(Key::Letter('D'), true);
    desk.settle();
    assert!(matches!(&desk.done[1..], [Command::AddToDrawer(files)] if files[0].ends_with("토마토 안내서.docx")));
}

#[test]
fn unchanged_rows_follow_a_new_answer_and_the_details_stay_put() {
    let _turn = words::speak(Language::Korean);
    let mut desk = Desk::open();
    desk.letters("지난주 온실 사진");
    desk.settle();
    let mut find = Find { sent: "지난주 온실 사진".to_owned(), limit: FIRST, ..Find::default() };
    let mut orders = Orders::default();
    let view = desk.shown.view(&desk.state);
    let mut cx = Cx { view, stage: &desk.shown.stage, canvas: &mut desk.canvas, orders: &mut orders };
    find.layers(parts::inner(cx.area), &mut cx);
    assert!(find.layers.is_none());
    let answer = desk.state.find.answer.clone().unwrap();
    find.take(answer.clone(), &mut cx);
    let row = find.layers.as_ref().unwrap().rows[&2].0.clone();
    let places = find.places;
    find.paint_side(cx.canvas, &places, cx.area, &cx.view);
    cx.orders.paint = None;
    let mut new = (*answer).clone();
    new.hits.swap(1, 2);
    new.hits[0].points += 1;
    find.take(Arc::new(new), &mut cx);
    assert!(find.layers.as_ref().unwrap().rows[&3].0.is_same(&row));
    assert!(matches!(cx.orders.paint, Some(Paint::Only(parts)) if parts.all().iter().all(|area| !overlap(*area, places.side))));
    cx.orders.paint = None;
    find.changed(What::Files, &mut cx);
    find.changed(What::Icons, &mut cx);
    assert!(cx.orders.paint.is_none());
}
