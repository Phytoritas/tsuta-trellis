use super::*;
use crate::{
    demo,
    screens::Screen,
    shown::{Pressed, Shown},
    words,
};
use trellis_words::Language;
use tsuta_ui::{desk::BAR_HEIGHT, graphics::Device, layers::Stage};

struct Walk {
    state: State,
    canvas: Canvas,
    pane: Shown,
}

impl Walk {
    fn new(count: usize, part: Part, height: f32) -> Self {
        let mut state = demo::state_of(Some(Screen::Load), part, false);
        demo::programs(&mut state, count);
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let screen = Rect::new(0., 0., 1024., height);
        let room = Room {
            screen,
            work: screen,
            bar: Rect::new(0., 0., 1024., BAR_HEIGHT),
            anchor: Some(Rect::new(674., 0., 52., BAR_HEIGHT)),
            ..Default::default()
        };
        let mut pane =
            Shown::new(Some(Screen::Load), Box::<Pane>::default(), Stage::without_window(&canvas.device, 1.), room, 1., part);
        pane.place(&state, &mut canvas);
        pane.ask(&state, &mut canvas, |p, cx| p.opened(cx));
        pane.place(&state, &mut canvas);
        Self { state, canvas, pane }
    }
    fn names(&self) -> Vec<Named> {
        self.pane.panel.names(&self.pane.view(&self.state))
    }
    fn point(&self, label: &str) -> Point {
        self.names().iter().find(|n| n.name.starts_with(label)).unwrap_or_else(|| panic!("missing {label}")).area.center()
    }
    fn pointer(&mut self, p: Pointer) {
        self.pane.pointer(&self.state, &mut self.canvas, p, Mods::default());
    }
    fn click(&mut self, label: &str) {
        let at = self.point(label);
        self.pointer(Pointer::Down(at, Button::Left, 1));
        self.pointer(Pointer::Up(at, Button::Left));
        self.pane.place(&self.state, &mut self.canvas);
    }
    fn key(&mut self, key: Key) -> Pressed {
        self.pane.key(&self.state, &mut self.canvas, key, Mods::default())
    }
    fn refresh(&mut self) {
        self.pane.ask(&self.state, &mut self.canvas, |p, cx| p.changed(What::Programs, cx));
        self.pane.place(&self.state, &mut self.canvas);
    }
}

#[test]
fn empty_five_and_eighty_fit_a_short_display() {
    let _turn = words::speak(Language::Korean);
    for part in [Part::Processor, Part::Startup] {
        for count in [0, 5, 80] {
            let mut w = Walk::new(count, part, 380.);
            let pane = parts::inner(w.pane.area);
            assert_eq!(pane.center().x, 700.);
            assert_eq!(pane.y, BAR_HEIGHT + tsuta_ui::desk::BELOW_BAR);
            assert!(pane.bottom() <= 372.);
            let names = w.names();
            assert!(names.iter().all(|n| !n.area.is_empty() && !n.name.is_empty()));
            assert!(names.iter().all(|n| n.area.x >= parts::SHADOW && n.area.right() <= parts::SHADOW + pane.w));
            if count == 0 {
                assert!(names.iter().any(|n| n.name.contains("없어요")));
            } else {
                assert!(matches!(w.key(Key::PageDown), Pressed::Done));
                w.pointer(Pointer::Wheel(Point { x: 300., y: 250. }, -200.));
                assert_ne!(w.names(), names);
            }
        }
    }
}

#[test]
fn the_order_waits_for_the_pointer_and_keeps_a_hole_for_a_departed_group() {
    let _turn = words::speak(Language::Korean);
    let mut walk = Walk::new(5, Part::Processor, 840.);
    let at = walk.point("Microsoft Edge");
    let below = walk.point("Tsuta Trellis");
    walk.pointer(Pointer::Move(at));
    let groups = walk.state.programs.running.as_mut().unwrap();
    groups[1].usage.cpu = Some(0.);
    groups[2].usage.cpu = Some(1.);
    walk.refresh();
    assert_eq!(at, walk.point("Microsoft Edge"));
    walk.state.programs.running.as_mut().unwrap().remove(1);
    walk.refresh();
    assert_eq!(below, walk.point("Tsuta Trellis"));
    walk.pointer(Pointer::Leave);
    assert_eq!(at, walk.point("Google Chrome"));
    walk.click("CPU  내림차순");
    assert_ne!(at, walk.point("Google Chrome"));
    walk.click("RAM  정렬");
    assert_eq!(at, walk.point("Excel"));
}

#[test]
fn a_second_press_is_required_and_a_reused_pid_cancels_it() {
    let _turn = words::speak(Language::Korean);
    let mut walk = Walk::new(5, Part::Memory, 850.);
    walk.click("Microsoft Edge");
    assert!(walk.names().iter().any(|n| n.name.contains("PID")));
    walk.click("강제 종료");
    let closing = |cmd: &Command| matches!(cmd, Command::Programs(Wish::Close(..)));
    assert!(!walk.pane.orders.commands.iter().any(closing));
    walk.state.programs.running.as_mut().unwrap()[1].members[0].id.started += 1;
    walk.refresh();
    assert!(!walk.names().iter().any(|n| n.name == "강제 종료 확인"));
    assert!(!walk.pane.orders.commands.iter().any(closing));
    walk.pointer(Pointer::Leave);
    walk.click("강제 종료");
    walk.click("강제 종료 확인");
    assert!(walk.pane.orders.commands.iter().any(|cmd| matches!(cmd,Command::Programs(Wish::Close(_,ids,true)) if ids.len()==3)));
    walk.click("Excel");
    assert!(!walk.names().iter().any(|n| n.name == "강제 종료" || n.name == "창 닫기"));
}

#[test]
fn a_switch_names_its_state_and_uses_the_original_key() {
    let _turn = words::speak(Language::Korean);
    let mut walk = Walk::new(5, Part::Startup, 640.);
    assert!(walk.names().iter().any(|n| n.role == Role::Switch(true)));
    walk.click("Tsuta Trellis");
    assert!(
        walk.pane
            .orders
            .commands
            .iter()
            .any(|cmd| matches!(cmd,Command::Programs(Wish::Switch(k,false)) if k.name==demo::TRELLIS))
    );
    walk.pane.ask(&walk.state, &mut walk.canvas, |p, cx| {
        p.closing(cx);
    });
    assert!(matches!(walk.pane.orders.commands.last(), Some(Command::Programs(Wish::Visit(None)))));
}

#[test]
fn one_line_opens_both_tabs_in_both_languages() {
    use tsuta_index::{Reader, Reading};
    let _turn = words::speak(Language::Korean);
    let commands = crate::deeds::commands();
    let now = demo::state(false).now;
    let reader = Reader { now, folder: &|_| None, commands: &commands };
    for (name, wanted) in [
        ("실행 중인 프로그램", Part::Processor),
        ("Running programs", Part::Processor),
        ("시작 프로그램", Part::Startup),
        ("Startup programs", Part::Startup),
    ] {
        let line = reader.read(name);
        assert_eq!(line.reading, Reading::Command);
        let result = crate::deeds::deed(line.commands[0].id).unwrap();
        assert!(matches!(result.command,Command::Open(Screen::Load,part) if part==wanted));
    }
}
