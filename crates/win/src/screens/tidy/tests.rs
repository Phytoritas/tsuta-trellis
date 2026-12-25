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
    let mut board = Board::new(|state| {
        state.apps.clear();
        state.tidying.windows.clear();
        state.tidying.on_top.clear();
    });
    assert_eq!(board.names().len(), 1);
    assert!(board.letters("1").is_empty());
    let at = board.plan().entry(1).center();
    assert!(board.click(at).is_empty());
    board.key(Key::Tab, PLAIN);
    assert!(matches!(board.key(Key::Enter, PLAIN)[..], [Command::Share(true), ..]));
}
