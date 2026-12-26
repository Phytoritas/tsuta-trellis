//! An open panel without the window it is in. The host puts it into a window, the examples into a picture, and both
//! talk to it in the same way.

use crate::panel::*;
use crate::screens::Screen;
use crate::state::{Part, State};
use std::collections::VecDeque;
use tsuta_shell::WindowId;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::layers::{self, Stage};
use tsuta_ui::text_field::{Step, TextField};

pub struct Shown {
    /// None for a bar.
    pub screen: Option<Screen>,
    pub panel: Box<dyn Panel>,
    pub stage: Stage,
    pub room: Room,
    /// On the monitor of its room, on whole pixels.
    pub area: Rect,
    pub scale: f32,
    pub part: Part,
    /// 0 without a window.
    pub window: WindowId,
    pub orders: Orders,
    /// What the pointer looks like since its last move.
    pub cursor: Option<Cursor>,
    /// The colours it was painted in.
    pub dark: bool,
    /// The pointer went down in the text field and selects.
    selecting: bool,
    /// The field the input method writes in.
    composing: Option<Place>,
    /// It was told to stop there.
    stopping: bool,
    /// The fields that asked for the text of the clipboard, in their order.
    pasting: VecDeque<Place>,
}

/// Tells the fields of one panel apart. Never read through.
type Place = *const TextField;

/// What a key means beyond the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Done,
    /// Nobody wanted the key.
    Unused,
    /// Escape that nobody wanted closes the panel.
    Leave,
    Copy(String),
    Paste,
}

impl Shown {
    pub fn new(screen: Option<Screen>, panel: Box<dyn Panel>, stage: Stage, room: Room, scale: f32, part: Part) -> Shown {
        stage.set_scale(scale);
        let (area, window, orders) = (Rect::default(), WindowId::default(), Orders::default());
        Shown {
            screen,
            panel,
            stage,
            room,
            area,
            scale,
            part,
            window,
            orders,
            cursor: None,
            dark: false,
            selecting: false,
            composing: None,
            stopping: false,
            pasting: VecDeque::new(),
        }
    }

    fn writes_in(&mut self) -> Option<Place> {
        self.panel.field().map(|field| std::ptr::from_ref(field))
    }

    /// Whether the panel went on to another field or changed the text in the middle of a syllable.
    fn is_late(&mut self) -> bool {
        let Some(place) = self.composing else { return false };
        self.panel.field().is_none_or(|field| !std::ptr::eq(place, field) || field.composing().is_none())
    }

    /// True once when the input method has to stop.
    pub fn stops_ime(&mut self) -> bool {
        self.is_late() && !std::mem::replace(&mut self.stopping, true)
    }

    /// The window, beginning at 0, 0.
    pub fn inside(&self) -> Rect {
        Rect::new(0.0, 0.0, self.area.w, self.area.h)
    }

    pub fn view<'a>(&self, state: &'a State) -> View<'a> {
        View {
            state,
            desk: state.desk(),
            now: layers::now(),
            scale: self.scale,
            area: self.inside(),
            room: self.room,
            part: self.part,
            window: self.window,
        }
    }

    /// Calls the panel. What it wants is in [Shown::orders] afterwards.
    pub fn ask<R>(&mut self, state: &State, canvas: &mut Canvas, answer: impl FnOnce(&mut dyn Panel, &mut Cx) -> R) -> R {
        let view = self.view(state);
        let mut cx = Cx { view, stage: &self.stage, canvas, orders: &mut self.orders };
        answer(&mut *self.panel, &mut cx)
    }

    /// Asks for the place. Returns true when it is another one.
    pub fn place(&mut self, state: &State, canvas: &mut Canvas) -> bool {
        // Texts are measured for the monitor they will be on.
        canvas.begin(self.scale);
        let area = self.panel.place(&self.room, state, canvas);
        let snap = |length: f32| (length * self.scale).round() / self.scale;
        let (x, y) = (snap(area.x), snap(area.y));
        let area = Rect::new(x, y, snap(area.w.max(1.0)), snap(area.h.max(1.0)));
        let moved = area != self.area;
        self.area = area;
        moved
    }

    /// Makes the layers anew.
    pub fn layers(&mut self, state: &State, canvas: &mut Canvas) {
        self.stage.clear();
        self.stage.set_scale(self.scale);
        self.ask(state, canvas, |panel, cx| panel.layers(cx));
    }

    pub fn paint(&mut self, state: &State, canvas: &mut Canvas, area: Rect) {
        let view = self.view(state);
        canvas.begin(self.scale);
        self.panel.paint(canvas, area, &view);
    }

    pub fn backdrop(&self, state: &State) -> Backdrop {
        self.panel.backdrop(&self.view(state))
    }

    pub fn pointer(&mut self, state: &State, canvas: &mut Canvas, pointer: Pointer, mods: Mods) {
        self.cursor = None;
        self.ask(state, canvas, |panel, cx| panel.pointer(pointer, mods, cx));
        let selecting = self.selecting;
        let Some(field) = self.panel.field() else {
            self.selecting = false;
            return;
        };
        match pointer {
            Pointer::Down(at, Button::Left, clicks) if field.area.contains(at) => {
                if clicks == 2 {
                    field.select_word_at(at.x)
                } else {
                    field.press(at.x, mods.shift)
                }
                self.selecting = clicks != 2;
            }
            Pointer::Move(at) if selecting => field.press(at.x, true),
            Pointer::Move(at) if field.area.contains(at) => {
                self.orders.cursor = self.orders.cursor.or(Some(Cursor::Text));
                return;
            }
            Pointer::Up(..) | Pointer::Leave => {
                self.selecting = false;
                return;
            }
            _ => return,
        }
        self.ask(state, canvas, |panel, cx| panel.edited(cx));
    }

    pub(crate) fn request_paste(&mut self) -> bool {
        let Some(field) = self.writes_in() else { return false };
        self.pasting.push_back(field);
        true
    }

    pub fn key(&mut self, state: &State, canvas: &mut Canvas, key: Key, mods: Mods) -> Pressed {
        if self.ask(state, canvas, |panel, cx| panel.key(key, mods, cx)) {
            return Pressed::Done;
        }
        let Some(field) = self.panel.field() else {
            return if key == Key::Escape { Pressed::Leave } else { Pressed::Unused };
        };
        let step = if mods.ctrl { Step::Word } else { Step::Letter };
        let mut copied = None;
        match key {
            Key::Left => field.move_back(step, mods.shift),
            Key::Right => field.move_on(step, mods.shift),
            Key::Home => field.move_back(Step::Line, mods.shift),
            Key::End => field.move_on(Step::Line, mods.shift),
            Key::Backspace => field.delete_back(step),
            Key::Delete => field.delete_on(step),
            Key::Letter(letter) if mods.ctrl && !mods.alt => match letter {
                'A' => field.select_all(),
                'Z' => field.undo(),
                'V' => {
                    self.pasting.push_back(std::ptr::from_ref(field));
                    return Pressed::Paste;
                }
                'C' | 'X' => {
                    if field.selected().is_empty() {
                        return Pressed::Done;
                    }
                    copied = Some(field.selected().to_owned());
                    if letter == 'X' {
                        field.delete_back(Step::Letter);
                    }
                }
                _ => return Pressed::Unused,
            },
            Key::Escape => return Pressed::Leave,
            _ => return Pressed::Unused,
        }
        self.ask(state, canvas, |panel, cx| panel.edited(cx));
        copied.map_or(Pressed::Done, Pressed::Copy)
    }

    /// Letters that were typed or pasted. Returns false when nobody takes them.
    pub fn letters(&mut self, state: &State, canvas: &mut Canvas, letters: &str) -> bool {
        let clean: String = letters.chars().filter(|letter| !letter.is_control()).collect();
        self.write(state, canvas, |field| field.insert(&clean), !clean.is_empty())
    }

    /// The text of the clipboard, for the field that asked for it.
    pub fn paste(&mut self, state: &State, canvas: &mut Canvas, letters: &str) -> bool {
        let asked = self.pasting.pop_front();
        if asked.is_none() || asked != self.writes_in() {
            return false;
        }
        self.ask(state, canvas, |panel, cx| panel.pasted(letters, cx));
        self.letters(state, canvas, letters)
    }

    /// The syllable the input method is working on. Empty when it was called off.
    pub fn compose(&mut self, state: &State, canvas: &mut Canvas, letters: &str) -> bool {
        let (late, new) = (self.is_late(), self.composing.is_none());
        if letters.is_empty() {
            (self.composing, self.stopping) = (None, false);
        }
        if late {
            return false;
        }
        if !letters.is_empty() {
            self.composing = self.writes_in();
        }
        let known = self.panel.field().is_some_and(|field| field.composing().is_some());
        let compose = |field: &mut TextField| {
            if new {
                // An earlier syllable was left here unfinished.
                field.settle();
            }
            field.compose(letters);
        };
        self.write(state, canvas, compose, known || !letters.is_empty())
    }

    /// The input method finished these.
    pub fn commit(&mut self, state: &State, canvas: &mut Canvas, letters: &str) -> bool {
        let (late, new) = (self.is_late(), self.composing.is_none());
        // The next syllable can begin with the same message.
        (self.composing, self.stopping) = (None, false);
        if late {
            return false;
        }
        let commit = |field: &mut TextField| {
            if new {
                field.settle();
            }
            field.commit(letters);
        };
        self.write(state, canvas, commit, true)
    }

    fn write(
        &mut self,
        state: &State,
        canvas: &mut Canvas,
        change: impl FnOnce(&mut tsuta_ui::text_field::TextField),
        something: bool,
    ) -> bool {
        let Some(field) = self.panel.field().filter(|_| something) else { return false };
        change(field);
        self.ask(state, canvas, |panel, cx| panel.edited(cx));
        true
    }

    /// Where the caret is, for the window of the input method.
    pub fn caret(&mut self) -> Option<Rect> {
        let field = self.panel.field()?;
        let x = field.area.x + field.caret_x() - field.scroll;
        Some(Rect::new(x, field.area.y, 1.0, field.area.h))
    }

    /// Whether this place of the monitor belongs to the panel.
    pub fn holds(&self, at: Point) -> bool {
        self.area.contains(at) && self.panel.holds(Point { x: at.x - self.area.x, y: at.y - self.area.y })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Command;
    use tsuta_ui::graphics::Device;

    struct Line(TextField);

    impl Panel for Line {
        fn place(&mut self, _: &Room, _: &State, _: &mut Canvas) -> Rect {
            Rect::new(10.3, 5.0, 200.0, 40.0)
        }

        fn paint(&mut self, _: &mut Canvas, _: Rect, _: &View) {}

        fn key(&mut self, key: Key, _: Mods, cx: &mut Cx) -> bool {
            if key == Key::Enter {
                cx.send(Command::CloseAll);
            }
            key == Key::Enter
        }

        fn field(&mut self) -> Option<&mut TextField> {
            Some(&mut self.0)
        }
    }

    #[test]
    fn a_line_is_written_and_left() {
        let state = crate::demo::state(false);
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let stage = Stage::without_window(&canvas.device, 1.5);
        let panel = Box::new(Line(TextField::default()));
        let mut shown = Shown::new(None, panel, stage, Room::default(), 1.5, Part::Usual);
        assert!(shown.place(&state, &mut canvas));
        assert_eq!(shown.area.x * 1.5, (shown.area.x * 1.5).round());
        let (plain, ctrl) = (Mods::default(), Mods { ctrl: true, ..Mods::default() });
        assert!(shown.letters(&state, &mut canvas, "지난\u{8}주 "));
        assert!(shown.compose(&state, &mut canvas, "오"));
        assert!(shown.compose(&state, &mut canvas, "온"));
        assert!(shown.commit(&state, &mut canvas, "온실"));
        assert_eq!(shown.panel.field().unwrap().text(), "지난주 온실");
        assert_eq!(shown.key(&state, &mut canvas, Key::Letter('A'), ctrl), Pressed::Done);
        assert_eq!(shown.key(&state, &mut canvas, Key::Letter('X'), ctrl), Pressed::Copy("지난주 온실".into()));
        assert_eq!(shown.key(&state, &mut canvas, Key::Letter('V'), ctrl), Pressed::Paste);
        assert_eq!(shown.panel.field().unwrap().text(), "");
        assert_eq!(shown.key(&state, &mut canvas, Key::Enter, plain), Pressed::Done);
        assert_eq!(shown.orders.commands.len(), 1);
        assert_eq!(shown.key(&state, &mut canvas, Key::Escape, plain), Pressed::Leave);
    }

    struct Two([TextField; 2], usize);

    impl Panel for Two {
        fn place(&mut self, _: &Room, _: &State, _: &mut Canvas) -> Rect {
            Rect::new(0.0, 0.0, 200.0, 40.0)
        }

        fn paint(&mut self, _: &mut Canvas, _: Rect, _: &View) {}

        fn key(&mut self, key: Key, _: Mods, _: &mut Cx) -> bool {
            match key {
                Key::Tab => self.1 = 1 - self.1,
                Key::Escape => self.0[self.1] = TextField::default(),
                _ => return false,
            }
            true
        }

        fn field(&mut self) -> Option<&mut TextField> {
            Some(&mut self.0[self.1])
        }
    }

    #[test]
    fn a_late_syllable_and_a_late_paste_stay_out_of_the_next_field() {
        let state = crate::demo::state(false);
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let stage = Stage::without_window(&canvas.device, 1.0);
        let panel = Box::new(Two(Default::default(), 0));
        let mut shown = Shown::new(None, panel, stage, Room::default(), 1.0, Part::Usual);
        let (plain, ctrl) = (Mods::default(), Mods { ctrl: true, ..Mods::default() });
        let text = |shown: &mut Shown| shown.panel.field().unwrap().text().to_owned();

        shown.compose(&state, &mut canvas, "시");
        assert!(!shown.stops_ime());
        shown.key(&state, &mut canvas, Key::Tab, plain);
        assert!(shown.stops_ime() && !shown.stops_ime());
        assert!(!shown.commit(&state, &mut canvas, "시"));
        assert!(!shown.compose(&state, &mut canvas, ""));
        assert_eq!(text(&mut shown), "");
        // What comes next belongs here, also when both parts come at once.
        shown.compose(&state, &mut canvas, "가");
        shown.commit(&state, &mut canvas, "가");
        shown.compose(&state, &mut canvas, "나");
        shown.commit(&state, &mut canvas, "나");
        assert_eq!(text(&mut shown), "가나");
        // The first field kept its syllable, and the next one goes behind it.
        shown.key(&state, &mut canvas, Key::Tab, plain);
        shown.compose(&state, &mut canvas, "금");
        shown.commit(&state, &mut canvas, "금");
        assert_eq!(text(&mut shown), "시금");

        shown.compose(&state, &mut canvas, "치");
        shown.key(&state, &mut canvas, Key::Escape, plain);
        assert!(shown.stops_ime());
        shown.commit(&state, &mut canvas, "치");
        assert_eq!(text(&mut shown), "");

        assert_eq!(shown.key(&state, &mut canvas, Key::Letter('V'), ctrl), Pressed::Paste);
        shown.key(&state, &mut canvas, Key::Tab, plain);
        assert_eq!(shown.key(&state, &mut canvas, Key::Letter('V'), ctrl), Pressed::Paste);
        assert!(!shown.paste(&state, &mut canvas, "잎"));
        assert!(shown.paste(&state, &mut canvas, "잎"));
        assert!(!shown.paste(&state, &mut canvas, "잎"));
        assert_eq!(text(&mut shown), "가나잎");
    }
}
