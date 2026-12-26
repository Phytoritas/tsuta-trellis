//! The board without a window, used with the pointer and with the keys.

use super::*;
use crate::demo;
use crate::shown::{Pressed, Shown};
use crate::state::Part as Begin;
use tsuta_shell::tidy::WIDE_SHARE;
use tsuta_ui::desk::BAR_HEIGHT;
use tsuta_ui::graphics::Device;
use tsuta_ui::layers::Stage;

struct Board {
    shown: Shown,
    state: State,
    canvas: Canvas,
}

const PLAIN: Mods = Mods { ctrl: false, shift: false, alt: false };
const CTRL: Mods = Mods { ctrl: true, ..PLAIN };
const SHIFT: Mods = Mods { shift: true, ..PLAIN };

impl Board {
    /// The one of the picture, after a change of its state.
    fn new(change: impl FnOnce(&mut State)) -> Board {
        let mut state = demo::state_of(Some(Screen::Tidy), Begin::Usual, true);
        change(&mut state);
        let screen = Rect::new(0.0, 0.0, 1600.0, 900.0);
        let room = Room { screen, work: screen, bar: Rect::new(0.0, 0.0, 1600.0, BAR_HEIGHT), ..Room::default() };
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let stage = Stage::without_window(&canvas.device, 1.0);
        let mut shown = Shown::new(Some(Screen::Tidy), Box::new(Tidy::default()), stage, room, 1.0, Begin::Usual);
        shown.place(&state, &mut canvas);
        shown.layers(&state, &mut canvas);
        shown.ask(&state, &mut canvas, |panel, cx| panel.opened(cx));
        Board { shown, state, canvas }
    }

    fn key(&mut self, key: Key, mods: Mods) -> Vec<Command> {
        self.shown.orders.commands.clear();
        assert_eq!(self.shown.key(&self.state, &mut self.canvas, key, mods), Pressed::Done, "{key:?}");
        std::mem::take(&mut self.shown.orders.commands)
    }

    fn click(&mut self, at: Point) -> Vec<Command> {
        for pointer in [Pointer::Move(at), Pointer::Down(at, Button::Left, 1), Pointer::Up(at, Button::Left)] {
            if matches!(pointer, Pointer::Down(..)) {
                self.shown.orders.commands.clear();
            }
            self.shown.pointer(&self.state, &mut self.canvas, pointer, PLAIN);
        }
        std::mem::take(&mut self.shown.orders.commands)
    }

    fn letters(&mut self, letters: &str) -> Vec<Command> {
        self.shown.orders.commands.clear();
        self.shown.letters(&self.state, &mut self.canvas, letters);
        std::mem::take(&mut self.shown.orders.commands)
    }

    fn names(&self) -> Vec<Named> {
        self.shown.panel.names(&self.shown.view(&self.state))
    }

    fn plan(&self) -> Plan {
        plan(&self.shown.view(&self.state))
    }
}

fn arranges(commands: &[Command], wanted: Layout) -> bool {
    commands.iter().any(|command| matches!(command, Command::Arrange(layout) if *layout == wanted))
}

#[test]
fn only_the_plus_is_visible_until_there_are_other_desktops() {
    use crate::session::Action;
    use trellis_words::Language;
    use tsuta_shell::desktops::Action as Change;
    let _turn = words::speak(Language::Korean);
    let mut board = Board::new(|_| {});
    let first = board.names();
    let plus = first.iter().find(|name| name.name == "새 데스크톱").unwrap();
    assert!(matches!(board.click(plus.area.center()).as_slice(), [Command::System(Action::Desktop(Change::Add))]));
    let mut board = Board::new(|state| demo::virtual_desktops(state, true));
    let names = board.names();
    let current = names.iter().find(|name| name.name.contains("다음 학기")).unwrap();
    assert!(current.name.contains("12개") && matches!(current.role, Role::Entry(true)));
    assert!(matches!(board.click(current.area.center()).as_slice(), [Command::Menu(_)]));
    let other = names.iter().find(|name| name.name.starts_with("온실 관찰")).unwrap();
    assert!(matches!(board.click(other.area.center()).as_slice(), [Command::System(Action::Desktop(Change::Go(_)))]));
    assert!(names.iter().any(|name| name.name == "모든 데스크톱"));
}

#[test]
fn the_keys_reach_every_part() {
    let mut board = Board::new(|state| state.tidying.undo = 1);
    // The first key begins at the layout in use.
    board.key(Key::Tab, PLAIN);
    assert!(arranges(&board.key(Key::Enter, PLAIN), Layout::Middle));
    let shows = board.key(Key::Left, PLAIN);
    assert!(shows.iter().any(|command| matches!(command, Command::Open(Screen::Landing, _))));
    assert!(arranges(&board.key(Key::Space, PLAIN), Layout::Columns));
    let mut found = Vec::new();
    for _ in 0..12 {
        board.key(Key::Tab, PLAIN);
        found.extend(board.key(Key::Enter, PLAIN));
    }
    for (name, there) in [
        ("undo", found.iter().any(|command| matches!(command, Command::UndoArrange))),
        ("on top", found.iter().any(|command| matches!(command, Command::KeepOnTop(..)))),
        ("list", found.iter().any(|command| matches!(command, Command::Menu(_)))),
        ("sharing", found.iter().any(|command| matches!(command, Command::Share(true)))),
        ("side", found.iter().any(|command| matches!(command, Command::MainRight(_)))),
    ] {
        assert!(there, "{name}");
    }
}

#[test]
fn shortcuts_take_back_and_change_the_main_window() {
    let mut board = Board::new(|state| (state.tidying.undo, state.tidying.layout) = (1, Some(Layout::Wide)));
    assert!(matches!(board.key(Key::Letter('Z'), CTRL)[..], [Command::UndoArrange, ..]));
    let mut board = Board::new(|state| state.tidying.layout = Some(Layout::Wide));
    board.key(Key::Tab, PLAIN);
    // The main window stands on the right, so it grows when its border goes to the left.
    let share = board.key(Key::Left, SHIFT);
    assert!(share.iter().any(|command| matches!(command, Command::MainShare(Some(share)) if *share > WIDE_SHARE)));
    let side = board.key(Key::Left, CTRL);
    assert!(matches!(side[0], Command::MainRight(false)) && arranges(&side, Layout::Wide));
    assert!(board.key(Key::Right, CTRL).is_empty(), "it is there already");
    assert_eq!(board.shown.key(&board.state, &mut board.canvas, Key::Escape, PLAIN), Pressed::Leave);
}

#[test]
fn a_digit_arranges_at_once() {
    let mut board = Board::new(|_| {});
    for (digit, layout) in ["1", "2", "3", "4"].into_iter().zip(LAYOUTS) {
        assert!(arranges(&board.letters(digit), layout), "{digit}");
    }
    for other in ["0", "5", "ㅁ", "한 줄"] {
        assert!(board.letters(other).is_empty(), "{other}");
    }
    // Nothing of it is left for the next one, and nothing is pasted.
    assert!(arranges(&board.letters("2"), Layout::Wide));
    assert!(board.key(Key::Letter('V'), CTRL).is_empty());
}

#[test]
fn the_pointer_uses_what_it_presses() {
    let mut board = Board::new(|_| {});
    let plan = board.plan();
    let at = plan.entry(0).center();
    assert!(arranges(&board.click(at), Layout::Halves));
    assert!(matches!(board.click(plan.switch(0).center())[..], [Command::KeepOnTop(WindowId(4), false), ..]));
    assert!(matches!(board.click(plan.switch(1).center())[..], [Command::Share(true), ..]));
    let (pane, beside) = (plan.pane.center(), Point { x: plan.pane.x - 4.0, y: 100.0 });
    assert!(board.shown.panel.holds(pane) && !board.shown.panel.holds(beside));
}

#[test]
fn everything_has_a_name_of_its_own() {
    let board = Board::new(|state| state.tidying.undo = 1);
    let names = board.names();
    for (index, named) in names.iter().enumerate() {
        assert!(!named.name.trim().is_empty() && named.area.w > 0.0 && named.area.h > 0.0);
        assert!(names[..index].iter().all(|other| other.name != named.name), "{}", named.name);
    }
}

#[test]
fn an_empty_desktop_offers_no_layout() {
    let _turn = words::speak(trellis_words::Language::Korean);
    let mut board = Board::new(|state| {
        state.apps.clear();
        state.tidying.windows.clear();
        state.tidying.on_top.clear();
    });
    let names = board.names();
    assert_eq!(names.len(), 2);
    assert!(names.iter().any(|named| named.name == "새 데스크톱"));
    assert!(names.iter().any(|named| named.name == words::share()));
    assert!(board.letters("1").is_empty());
    let at = board.plan().entry(1).center();
    assert!(board.click(at).is_empty());
    board.key(Key::Tab, PLAIN);
    assert!(matches!(board.key(Key::Enter, PLAIN)[..], [Command::Share(true), ..]));
}

fn mixed(state: &mut State) {
    demo::tidy_monitors(state, "mixed", (1600, 900), 1.0);
    state.tidying.start = Some(1);
}

impl Board {
    fn named(&self, label: &str) -> Named {
        self.names().into_iter().find(|one| one.name == label).unwrap()
    }
}

#[test]
fn the_map_selects_only_its_own_windows_and_the_keys_reach_all() {
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    let mut board = Board::new(mixed);
    assert_eq!(board.named("모니터 1").role, Role::Entry(true));
    let third = board.named("모니터 3").area;
    let gap = board.named("모든 모니터").area.x - third.right();
    assert!((0.0..=12.0).contains(&gap));
    let two = board.named("모니터 2");
    assert!(two.area.h > two.area.w && two.area.right() < board.named("모니터 1").area.x);
    board.click(two.area.center());
    assert_eq!(board.named("모니터 2").role, Role::Entry(true));
    assert!(matches!(board.letters("2").as_slice(), [Command::ArrangeOn(Layout::Wide, screens), ..] if screens == &[2]));
    assert_eq!(board.state.order_on(Layout::Wide, 2).windows, [WindowId(5), WindowId(6)]);
    assert!(board.names().iter().all(|name| !name.name.contains("사진")));
    // Begin on Wide, go up to the current monitor, then past the third monitor to All.
    board.key(Key::Tab, PLAIN);
    board.key(Key::Up, PLAIN);
    board.key(Key::Right, PLAIN);
    board.key(Key::Right, PLAIN);
    board.key(Key::Enter, PLAIN);
    assert_eq!(board.named("모든 모니터").role, Role::Entry(true));
    assert!(matches!(board.letters("1").as_slice(), [Command::ArrangeOn(Layout::Halves, screens), ..] if screens == &[1,2,3]));
}

#[test]
fn each_monitor_has_its_own_scale_and_order_and_a_missing_one_is_forgotten() {
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    let mut board = Board::new(mixed);
    let mut tidy = Tidy::default();
    let view = board.shown.view(&board.state);
    tidy.start(&view);
    tidy.all = true;
    tidy.read(&view);
    tidy.reckon(&view);
    assert_eq!(tidy.windows, [1, 2, 3, 5, 6, 7].map(WindowId));
    assert_eq!(tidy.pinned, [WindowId(4)]);
    for (monitor, range) in &tidy.groups {
        for layout in &tidy.frames {
            let area = monitor.work.inset(tsuta_shell::pixels(GAP, monitor.dpi));
            assert!(layout[range.clone()].iter().all(|frame| area.contains(frame)));
        }
    }
    assert_eq!(tidy.frames[0][5].left, 1600 + 18);
    assert!(tidy.frames[0][3].bottom < tidy.frames[0][4].top);
    board.state.apply(&Command::ArrangeOn(Layout::Wide, vec![2]));
    assert_eq!(board.state.tidying.layouts.get("2"), Some(&Layout::Wide));
    assert_eq!(board.state.tidying.layouts.get("1"), Some(&Layout::Middle));
    board.click(board.named("모니터 2").area.center());
    board.state.tidying.monitors.remove(1);
    board.shown.ask(&board.state, &mut board.canvas, |panel, cx| panel.changed(What::Tidying, cx));
    assert_eq!(board.named("모니터 1").role, Role::Entry(true));
    assert!(matches!(board.letters("2").as_slice(), [Command::ArrangeOn(Layout::Wide,screens), ..] if screens == &[1]));
}

#[test]
fn dragging_a_picture_to_a_screen_moves_just_that_window() {
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    let mut board = Board::new(mixed);
    let from = board.plan().entry(0).center();
    let from = Point { x: from.x + 34.0, y: from.y - 10.0 };
    let to = board.named("모니터 2").area.center();
    for pointer in [Pointer::Down(from, Button::Left, 1), Pointer::Move(to), Pointer::Up(to, Button::Left)] {
        board.shown.pointer(&board.state, &mut board.canvas, pointer, PLAIN);
    }
    assert!(
        board
            .shown
            .orders
            .commands
            .iter()
            .any(|command| matches!(command, Command::SendTo { window: WindowId(1), from: 1, to: 2 }))
    );
    assert!(!board.shown.orders.commands.iter().any(|command| matches!(command, Command::ArrangeOn(..))));
}

#[test]
fn the_keys_offer_only_windows_of_the_source_monitor() {
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    let mut board = Board::new(mixed);
    board.key(Key::Tab, PLAIN);
    board.key(Key::Up, PLAIN);
    board.key(Key::Right, PLAIN);
    let commands = board.key(Key::Enter, SHIFT);
    let [Command::Menu(menu)] = commands.as_slice() else { panic!("expected window choices") };
    let ids: Vec<_> = menu
        .items
        .iter()
        .map(|item| {
            let Some(Command::SendTo { window, from: 1, to: 2 }) = item.command else { panic!("expected a move") };
            window
        })
        .collect();
    assert_eq!(ids, [WindowId(1), WindowId(2), WindowId(3)]);
}
