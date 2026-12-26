//! The card of the first start. It offers what changes something of Windows. All of it is off until it is chosen here,
//! and nothing happens before the button is pressed.

use super::tidy::Switch;
use crate::panel::*;
use crate::parts::{self, body, plain, strong};
use crate::state::{Command, State};
use crate::words::{self, either};
use std::time::Duration;
use tsuta_ui::canvas::{Align, Canvas};
use tsuta_ui::desk::{BELOW_BAR, BUTTON_HEIGHT, BUTTON_RADIUS, ROW_RADIUS};
use tsuta_ui::emblems::Emblem;
use tsuta_ui::geometry::Rect;
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::Motion;
use tsuta_ui::motion::Curve;

const WIDTH: f32 = 420.0;
const SIDE: f32 = 22.0;
const TOP: f32 = 18.0;
const MARK: f32 = 30.0;
const ROW: f32 = 38.0;
const SWITCH: (f32, f32) = (32.0, 18.0);
const TURN: Motion = Motion::new(150, Curve::SETTLE);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    /// One of the switches, as in [Welcome::choices].
    Choice(usize),
    Begin,
    Close,
}

#[derive(Default)]
pub struct Welcome {
    placed: bool,
    /// How everything was when the card came.
    before: [bool; 5],
    on: [bool; 5],
    switches: Vec<Switch>,
    story: Rect,
    spots: Vec<(Spot, Rect)>,
    hot: Option<Spot>,
    down: Option<Spot>,
    focus: Option<Spot>,
}

impl Welcome {
    /// The last one needs a Tsuta Trellis beside this program.
    fn choices(state: &State) -> Vec<(Icon, &'static str)> {
        let folders = either("폴더와 Win+E를 Trellis로 열기", "Open folders and Win+E in Trellis");
        let all = [
            (Icon::Windows, words::with_windows()),
            (Icon::Desktop, words::instead()),
            (Icon::Picture, words::wallpaper()),
            (Icon::LeafLine, words::windows_colours()),
            (Icon::FolderLine, folders),
        ];
        all.into_iter().take(if state.trellis.is_some() { 5 } else { 4 }).collect()
    }

    fn arrange(&mut self, pane: Rect, story: f32, rows: usize) {
        self.story = Rect::new(pane.x + SIDE, pane.y + TOP + MARK + 10.0, pane.w - SIDE * 2.0, story);
        let first = self.story.bottom() + 12.0;
        let row = |index: usize| Rect::new(pane.x + SIDE - 10.0, first + ROW * index as f32, pane.w - SIDE * 2.0 + 20.0, ROW);
        let button = Rect::new(pane.right() - SIDE - 104.0, row(rows).y + 12.0, 104.0, BUTTON_HEIGHT);
        self.spots = (0..rows).map(|index| (Spot::Choice(index), row(index).inset(0.0, 1.0))).collect();
        self.spots.push((Spot::Begin, button));
        self.spots.push((Spot::Close, Rect::new(pane.right() - 38.0, pane.y + 12.0, 26.0, 26.0)));
    }

    fn area(&self, spot: Spot) -> Rect {
        self.spots.iter().find(|(known, _)| *known == spot).map(|(_, area)| *area).unwrap_or_default()
    }

    fn hit(&self, at: tsuta_ui::geometry::Point) -> Option<Spot> {
        self.spots.iter().find(|(_, area)| area.contains(at)).map(|(spot, _)| *spot)
    }

    fn damage(&self, spots: [Option<Spot>; 2], cx: &mut Cx) {
        for spot in spots.into_iter().flatten() {
            cx.orders.repaint_area(self.area(spot).inset(-4.0, -4.0));
        }
    }

    fn act(&mut self, spot: Spot, cx: &mut Cx) {
        match spot {
            Spot::Choice(index) => {
                self.on[index] = !self.on[index];
                if let Some(switch) = self.switches.get(index) {
                    switch.turn(Some(self.on[index]), TURN);
                }
                self.damage([Some(spot), None], cx);
            }
            Spot::Begin => self.end(self.on, cx),
            Spot::Close => self.end(self.before, cx),
        }
    }

    /// Whatever the user does with the card, it does not come again. What was not touched here can have changed
    /// elsewhere meanwhile, and stays as it is now.
    fn end(&mut self, wanted: [bool; 5], cx: &mut Cx) {
        let mut choice = Self::settings(cx.state);
        for ((choice, wanted), before) in choice.iter_mut().zip(wanted).zip(self.before) {
            if wanted != before {
                *choice = wanted;
            }
        }
        let [starts, instead, wallpaper, windows_colours, folders] = choice;
        cx.send(Command::Welcomed { starts, instead, wallpaper, windows_colours, folders });
        cx.orders.close();
    }

    fn settings(state: &State) -> [bool; 5] {
        let settings = &state.settings;
        [state.starts == Some(true), settings.instead, settings.wallpaper, settings.windows_colours, false]
    }

    fn step(&mut self, back: bool, cx: &mut Cx) {
        let count = self.spots.len();
        let at = self.focus.and_then(|focus| self.spots.iter().position(|(spot, _)| *spot == focus));
        let next = match at {
            Some(at) if back => (at + count - 1) % count,
            Some(at) => (at + 1) % count,
            None if back => count - 1,
            None => 0,
        };
        let old = self.focus.replace(self.spots[next].0);
        self.damage([old, self.focus], cx);
    }
}

fn story() -> &'static str {
    either(
        "모두 꺼져 있어요. 막대의 잎을 오른쪽 클릭하거나 Trellis 설정에서 바꿔요.\nTsuta Win을 끝내면 Windows 작업 표시줄이 돌아와요.",
        "All of these are off. Right-click the leaf on the bar or open the settings of Trellis to change them later. The \
         Windows taskbar comes back when Tsuta Win ends.",
    )
}

impl Panel for Welcome {
    fn place(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        let rows = Self::choices(state).len();
        let width = WIDTH.min(room.free().w - 16.0);
        let story = canvas.paragraph_height(story(), width - SIDE * 2.0, plain(13.0, state.dark));
        let height = TOP + MARK + 10.0 + story + 12.0 + ROW * rows as f32 + 12.0 + BUTTON_HEIGHT + 18.0;
        let area = parts::around(Room { anchor: None, ..*room }.beside_bar(width, height, BELOW_BAR));
        self.arrange(parts::inner(Rect { x: 0.0, y: 0.0, ..area }), story, rows);
        if !self.placed {
            // The installer may have asked already.
            self.before = Self::settings(state);
            (self.on, self.placed) = (self.before, true);
        }
        area
    }

    /// It waits until it is answered, and the user can look around meanwhile.
    fn manners(&self) -> Manners {
        Manners { focus: true, ..Manners::QUIET }
    }

    fn holds(&self, at: tsuta_ui::geometry::Point) -> bool {
        let first = self.area(Spot::Close);
        at.y > first.y - 12.0
            && at.x < first.right() + 12.0
            && at.x > self.story.x - SIDE
            && at.y < self.area(Spot::Begin).bottom() + 18.0
    }

    fn backdrop(&self, view: &View) -> Backdrop {
        parts::pane_backdrop(view)
    }

    fn layers(&mut self, cx: &mut Cx) {
        self.switches.clear();
        for index in 0..self.spots.len() - 2 {
            let row = self.area(Spot::Choice(index));
            let switch = Switch::new(track(row), cx);
            switch.turn(Some(self.on[index]), Motion::AT_ONCE);
            self.switches.push(switch);
        }
    }

    fn opened(&mut self, cx: &mut Cx) {
        cx.stage.all.fade_to(0.0, Motion::AT_ONCE);
        parts::appear(cx.stage);
        cx.orders.repaint();
    }

    fn closing(&mut self, cx: &mut Cx) -> Duration {
        parts::vanish(cx.stage)
    }

    fn paint(&mut self, canvas: &mut Canvas, _: Rect, view: &View) {
        parts::floating(canvas, view);
        let (desk, dark) = (view.desk, view.state.dark);
        let pane = parts::inner(view.area);
        let mark = Rect::new(pane.x + SIDE - 2.0, pane.y + TOP, MARK, MARK);
        canvas.emblem(if dark { Emblem::MarkDusk } else { Emblem::Mark }, mark, 1.0);
        let title = Rect::new(mark.right() + 9.0, mark.y, pane.w - SIDE * 2.0 - MARK - 40.0, MARK);
        canvas.text(either("Tsuta Win을 처음 켰어요", "Welcome to Tsuta Win"), title, parts::bold(18.0), desk.ink);
        canvas.paragraph(story(), self.story, plain(13.0, dark), desk.ink_soft);
        for (index, (icon, words)) in Self::choices(view.state).into_iter().enumerate() {
            let spot = Spot::Choice(index);
            let row = self.area(spot);
            if self.on[index] {
                canvas.round(row, ROW_RADIUS, desk.band);
            }
            parts::touch(canvas, row, ROW_RADIUS, self.hot == Some(spot), self.down == Some(spot), view);
            parts::sign(canvas, icon, Rect::new(row.x + 10.0, row.center().y - 8.5, 17.0, 17.0), desk.ink);
            let track = track(row);
            let line = Rect::new(row.x + 37.0, row.y, track.x - row.x - 45.0, row.h);
            canvas.text(words, line, if self.on[index] { strong() } else { body(dark) }, desk.ink);
            canvas.round(track, track.h / 2.0, desk.fill_strong);
            canvas.outline(track, track.h / 2.0, 1.0, desk.line);
        }
        let button = self.area(Spot::Begin);
        let part = match (self.hot == Some(Spot::Begin), self.down == Some(Spot::Begin)) {
            (_, true) => 0.22,
            (true, false) => 0.11,
            _ => 0.0,
        };
        canvas.round(button, BUTTON_RADIUS, desk.chosen.mix(desk.chosen_ink, part));
        canvas.text(either("시작하기", "Start"), button, strong().aligned(Align::Center), desk.chosen_ink);
        let close = self.area(Spot::Close);
        parts::touch(canvas, close, 6.0, self.hot == Some(Spot::Close), self.down == Some(Spot::Close), view);
        parts::sign(canvas, Icon::Close, close.centered(13.0, 13.0), desk.ink_soft);
        if let Some(focus) = self.focus {
            canvas.outline(self.area(focus).inset(-2.0, -2.0), BUTTON_RADIUS + 1.0, 1.5, desk.accent);
        }
    }

    fn pointer(&mut self, pointer: Pointer, _: Mods, cx: &mut Cx) {
        let hot = match pointer {
            Pointer::Move(at) | Pointer::Down(at, ..) | Pointer::Up(at, _) => self.hit(at),
            Pointer::Leave => None,
            Pointer::Wheel(..) => return,
        };
        if hot != self.hot {
            let old = std::mem::replace(&mut self.hot, hot);
            self.damage([old, hot], cx);
        }
        if hot.is_some() {
            cx.orders.cursor(Cursor::Hand);
        }
        match pointer {
            Pointer::Down(_, Button::Left, _) => {
                let old = self.focus.take();
                self.down = hot;
                self.damage([old, hot], cx);
            }
            Pointer::Up(_, Button::Left) => {
                let down = self.down.take();
                self.damage([down, None], cx);
                if let Some(spot) = down.filter(|down| hot == Some(*down)) {
                    self.act(spot, cx);
                }
            }
            Pointer::Leave => self.down = None,
            _ => {}
        }
    }

    fn key(&mut self, key: Key, mods: Mods, cx: &mut Cx) -> bool {
        match key {
            Key::Tab => self.step(mods.shift, cx),
            Key::Down => self.step(false, cx),
            Key::Up => self.step(true, cx),
            Key::Enter => self.act(self.focus.unwrap_or(Spot::Begin), cx),
            Key::Space => {
                if let Some(focus) = self.focus {
                    self.act(focus, cx);
                }
            }
            Key::Escape => self.act(Spot::Close, cx),
            _ => return false,
        }
        true
    }

    fn names(&self, view: &View) -> Vec<Named> {
        let choices = Self::choices(view.state);
        let name = |(spot, area): &(Spot, Rect)| {
            let (name, role) = match *spot {
                Spot::Choice(index) => (choices.get(index)?.1, Role::Switch(self.on[index])),
                Spot::Begin => (either("시작하기", "Start"), Role::Button),
                Spot::Close => (either("닫기", "Close"), Role::Button),
            };
            Some(Named { area: *area, name: name.to_owned(), role })
        };
        let told = Named { area: self.story, name: story().to_owned(), role: Role::Text };
        std::iter::once(told).chain(self.spots.iter().filter_map(name)).collect()
    }
}

fn track(row: Rect) -> Rect {
    Rect::new(row.right() - 10.0 - SWITCH.0, row.center().y - SWITCH.1 / 2.0, SWITCH.0, SWITCH.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use crate::shown::Shown;
    use crate::state::Part;
    use tsuta_ui::graphics::Device;
    use tsuta_ui::layers::Stage;

    fn shown(state: &State, canvas: &mut Canvas) -> Shown {
        let screen = Rect::new(0.0, 0.0, 1600.0, 900.0);
        let room =
            Room { screen, work: screen, bar: Rect { h: tsuta_ui::desk::BAR_HEIGHT, ..screen }, monitor: 1, ..Room::default() };
        let stage = Stage::without_window(&canvas.device, 1.0);
        let mut shown = Shown::new(Some(super::super::Screen::Welcome), Box::<Welcome>::default(), stage, room, 1.0, Part::Usual);
        shown.place(state, canvas);
        shown.layers(state, canvas);
        shown
    }

    #[test]
    fn nothing_changes_before_it_is_chosen() {
        let _turn = crate::words::speak(trellis_words::Language::Korean);
        let mut state = demo::state(false);
        state.trellis = None;
        let mut canvas = crate::assets::canvas(Device::new().unwrap()).unwrap();
        let ends = |keys: &[Key], state: &State, canvas: &mut Canvas| {
            let mut shown = shown(state, canvas);
            let mut sent = Vec::new();
            for key in keys {
                sent.extend(shown.ask(state, canvas, |panel, cx| {
                    panel.key(*key, Mods::default(), cx);
                    std::mem::take(&mut cx.orders.commands)
                }));
            }
            match &sent[..] {
                [Command::Welcomed { starts, instead, wallpaper, windows_colours, folders }] => {
                    (*starts, *instead, *wallpaper, *windows_colours, *folders)
                }
                other => panic!("{} commands", other.len()),
            }
        };
        assert_eq!(ends(&[Key::Enter], &state, &mut canvas), (false, false, false, false, false));
        assert_eq!(ends(&[Key::Tab, Key::Space, Key::Escape], &state, &mut canvas), (false, false, false, false, false));
        let second = [Key::Tab, Key::Tab, Key::Space, Key::Tab, Key::Tab, Key::Tab, Key::Enter];
        assert_eq!(ends(&second, &state, &mut canvas), (false, true, false, false, false));
        let wall = [Key::Down, Key::Down, Key::Down, Key::Space, Key::Down, Key::Down, Key::Enter];
        assert_eq!(ends(&wall, &state, &mut canvas), (false, false, true, false, false));
        let colours = [Key::Down, Key::Down, Key::Down, Key::Down, Key::Space, Key::Down, Key::Enter];
        assert_eq!(ends(&colours, &state, &mut canvas), (false, false, false, true, false));
        let cancel = [Key::Down, Key::Down, Key::Down, Key::Space, Key::Escape];
        assert_eq!(ends(&cancel, &state, &mut canvas), (false, false, false, false, false));
        state.trellis = Some("tsuta-trellis.exe".into());
        let last = [Key::Down, Key::Space, Key::Down, Key::Down, Key::Down, Key::Down, Key::Space, Key::Down, Key::Enter];
        assert_eq!(ends(&last, &state, &mut canvas), (true, false, false, false, true));
    }
}
