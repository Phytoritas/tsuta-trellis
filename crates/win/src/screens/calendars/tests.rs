use super::*;
use crate::state::Part;
use crate::{
    demo,
    screens::Screen,
    shown::{Pressed, Shown},
};
use trellis_words::Language;
use tsuta_ui::{desk::BAR_HEIGHT, graphics::Device, layers::Stage};

struct Walk {
    state: State,
    canvas: Canvas,
    pane: Shown,
}

impl Walk {
    fn new(mode: &str, height: f32) -> Self {
        let mut state = demo::state(false);
        demo::calendars(&mut state, mode);
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let screen = Rect::new(0., 0., 880., height);
        let room = Room { screen, work: screen, bar: Rect::new(0., 0., screen.w, BAR_HEIGHT), ..Default::default() };
        let mut pane = Shown::new(
            Some(Screen::Calendars),
            Box::<Pane>::default(),
            Stage::without_window(&canvas.device, 1.),
            room,
            1.,
            Part::Usual,
        );
        pane.place(&state, &mut canvas);
        pane.ask(&state, &mut canvas, |panel, cx| panel.opened(cx));
        pane.place(&state, &mut canvas);
        Self { state, canvas, pane }
    }

    fn names(&self) -> Vec<Named> {
        self.pane.panel.names(&self.pane.view(&self.state))
    }

    fn point(&self, label: &str) -> Point {
        self.names().into_iter().find(|n| n.name.starts_with(label)).unwrap_or_else(|| panic!("missing {label}")).area.center()
    }

    fn pointer(&mut self, ptr: Pointer) {
        self.pane.pointer(&self.state, &mut self.canvas, ptr, Mods::default());
    }

    fn click(&mut self, label: &str) {
        let p = self.point(label);
        self.pointer(Pointer::Down(p, Button::Left, 1));
        self.pointer(Pointer::Up(p, Button::Left));
        self.pane.place(&self.state, &mut self.canvas);
    }

    fn key(&mut self, key: Key) {
        assert!(matches!(self.pane.key(&self.state, &mut self.canvas, key, Mods::default()), Pressed::Done));
        self.pane.place(&self.state, &mut self.canvas);
    }
}

#[test]
fn setup_pastes_both_keys_without_exposing_them_to_accessibility_or_command_debug() {
    let _turn = words::speak(Language::Korean);
    let mut w = Walk::new("", 810.);
    w.click("붙여넣기 · 클라이언트 ID");
    assert!(w.pane.orders.paste && w.pane.request_paste());
    assert!(w.pane.paste(&w.state, &mut w.canvas, "example-id"));
    assert!(!format!("{:?}", w.pane.orders.commands).contains("example-"));
    assert!(matches!(
        &w.pane.orders.commands[..],
        [Command::Calendar(Action::TakingKeys(true)), Command::Calendar(Action::KeyPasted(Private(id)))] if id == "example-id"
    ));
    w.key(Key::Enter);
    assert!(w.pane.letters(&w.state, &mut w.canvas, "example-secret"));
    assert_eq!(w.names().iter().filter(|n| n.role == Role::Field(String::new())).count(), 2);
    assert!(w.names().iter().all(|n| !n.name.contains("example-")));
    w.key(Key::Enter);
    let command = w.pane.orders.commands.pop().unwrap();
    assert!(!format!("{command:?}").contains("example-"));
    assert!(matches!(command, Command::Calendar(Action::Register(Service::Google, Private(keys)))
        if keys.id == "example-id" && keys.secret == "example-secret"));
    assert!(w.pane.panel.field().unwrap().text().is_empty());
    w.pane.ask(&w.state, &mut w.canvas, |panel, cx| panel.closing(cx));
    assert!(matches!(w.pane.orders.commands.pop(), Some(Command::Calendar(Action::TakingKeys(false)))));
}

#[test]
fn the_return_address_is_exact_and_the_browser_can_be_opened_again_or_cancelled() {
    let _turn = words::speak(Language::Korean);
    let mut w = Walk::new("", 810.);
    assert!(matches!(w.pane.orders.commands.pop(), Some(Command::Calendar(Action::TakingKeys(true)))));
    w.click("톡캘린더");
    w.click("주소 복사");
    assert!(
        matches!(&w.pane.orders.commands[..], [Command::CopyText(address), Command::Say(_)] if address == tsuta_agenda::KAKAO_RETURN)
    );
    let mut w = Walk::new("asking", 810.);
    w.click("다시 열기");
    w.click("취소");
    assert!(matches!(
        &w.pane.orders.commands[..],
        [Command::Calendar(Action::Connect(Service::Google)), Command::Calendar(Action::Cancel(Service::Google))]
    ));
}

#[test]
fn calendar_switches_scroll_and_disconnecting_takes_confirmation() {
    let _turn = words::speak(Language::Korean);
    let mut w = Walk::new("connected", 420.);
    w.click("온실 연구팀");
    assert!(
        matches!(w.pane.orders.commands.pop(), Some(Command::Calendar(Action::Show(Service::Google, id, false))) if id == "glass")
    );
    let p = w.point("온실 연구팀");
    w.pointer(Pointer::Wheel(p, -9.));
    assert!(w.names().iter().any(|n| n.name == "주말 산책 모임" && n.role == Role::Switch(true)));
    w.click("연결 끊기 · 톡캘린더");
    assert!(w.pane.orders.commands.is_empty());
    w.click("연결을 끊을까요? · 톡캘린더");
    assert!(matches!(w.pane.orders.commands.pop(), Some(Command::Calendar(Action::Disconnect(Service::Kakao)))));
    w.key(Key::Home);
    w.key(Key::Space);
    assert!(
        matches!(w.pane.orders.commands.pop(), Some(Command::Calendar(Action::Show(Service::Google, id, false))) if id == "primary")
    );
}
