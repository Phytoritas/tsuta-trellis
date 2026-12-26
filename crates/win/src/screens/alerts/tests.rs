use super::*;
use crate::{demo, screens::Screen, shown::Shown, state::Part};
use trellis_words::Language;
use tsuta_ui::{desk::BAR_HEIGHT, graphics::Device, layers::Stage};

fn panel() -> (Shown, Canvas, State) {
    let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
    let state = demo::state_of(Some(Screen::Alerts), Part::Usual, false);
    let screen = Rect::new(0., 0., 1280., 720.);
    let room = Room {
        screen,
        work: screen,
        bar: Rect::new(0., 0., 1280., BAR_HEIGHT),
        anchor: Some(Rect::new(973., 0., 28., BAR_HEIGHT)),
        ..Default::default()
    };
    let stage = Stage::without_window(&canvas.device, 1.);
    let mut shown = Shown::new(Some(Screen::Alerts), Screen::Alerts.panel(), stage, room, 1., Part::Usual);
    shown.place(&state, &mut canvas);
    shown.layers(&state, &mut canvas);
    shown.ask(&state, &mut canvas, |p, cx| p.opened(cx));
    assert!(matches!(shown.orders.commands.as_slice(), [Command::VisitAlerts(true)]));
    shown.orders.commands.clear();
    (shown, canvas, state)
}

#[test]
fn names_and_actions_disappear_during_screen_sharing() {
    let _turn = crate::words::speak(Language::Korean);
    let (mut shown, mut canvas, mut state) = panel();
    let pane = parts::inner(shown.area);
    assert_eq!((pane.right(), pane.y), (1001., BAR_HEIGHT + BELOW_BAR));
    let first = &state.alerts.rows[0];
    let names = shown.panel.names(&shown.view(&state));
    let remove = names.iter().find(|a| a.name.contains(&first.title) && a.name.contains("지우기")).unwrap().area.center();
    shown.pointer(&state, &mut canvas, Pointer::Down(remove, Button::Left, 1), Mods::default());
    state.tidying.sharing = true;
    shown.ask(&state, &mut canvas, |p, cx| p.changed(What::Tidying, cx));
    shown.pointer(&state, &mut canvas, Pointer::Up(remove, Button::Left), Mods::default());
    shown.key(&state, &mut canvas, Key::Enter, Mods::default());
    assert!(matches!(shown.orders.commands.as_slice(), [Command::VisitAlerts(false)]));
    let names = shown.panel.names(&shown.view(&state));
    assert_eq!(names.len(), 2);
    assert!(
        names.iter().all(|n| !n.name.contains(&first.title) && !n.name.contains(&first.body) && !n.name.contains(&first.name))
    );
    assert!(names.iter().any(|n| n.name.contains("공유")));
}

#[test]
fn a_long_list_scrolls_by_key_and_actions_keep_their_identity() {
    let _turn = crate::words::speak(Language::Korean);
    let (mut shown, mut canvas, mut state) = panel();
    for id in 10..70 {
        let mut row = state.alerts.rows.last().unwrap().clone();
        row.key.id = id;
        row.title = format!("알림 {id}");
        row.body = "가나다라 ".repeat(50);
        state.alerts.rows.push(row);
    }
    shown.place(&state, &mut canvas);
    let names = shown.panel.names(&shown.view(&state));
    assert!(!names.iter().any(|n| n.name.contains("알림 69")));
    shown.key(&state, &mut canvas, Key::End, Mods::default());
    let names = shown.panel.names(&shown.view(&state));
    assert!(names.iter().any(|n| n.name.contains("알림 69")));
    shown.key(&state, &mut canvas, Key::Tab, Mods::default());
    shown.key(&state, &mut canvas, Key::Enter, Mods::default());
    assert!(matches!(shown.orders.commands.pop(),Some(Command::Alert(Wish::Remove(id))) if id.id==69));
    shown.key(&state, &mut canvas, Key::Home, Mods::default());
    shown.key(&state, &mut canvas, Key::Enter, Mods::default());
    assert!(matches!(shown.orders.commands.pop(),Some(Command::Alert(Wish::Open(id,None))) if id.id==1));
}

#[test]
fn only_a_matched_press_and_release_can_clear_or_dismiss() {
    let _turn = crate::words::speak(Language::Korean);
    let (mut shown, mut canvas, state) = panel();
    let names = shown.panel.names(&shown.view(&state));
    let clear = names.iter().find(|n| n.name == "모두 지우기").unwrap().area.center();
    let remove = names.iter().find(|n| n.name.contains("알림 지우기")).unwrap().area.center();
    for (a, b) in [(clear, remove), (remove, remove), (clear, clear)] {
        shown.pointer(&state, &mut canvas, Pointer::Down(a, Button::Left, 1), Mods::default());
        shown.pointer(&state, &mut canvas, Pointer::Up(b, Button::Left), Mods::default());
    }
    assert!(matches!(shown.orders.commands.as_slice(), [Command::Alert(Wish::Remove(_)), Command::Alert(Wish::Clear)]));
}

#[test]
fn missing_access_offers_settings_and_never_a_destructive_action() {
    let _turn = crate::words::speak(Language::Korean);
    let (mut shown, mut canvas, mut state) = panel();
    state.alerts.rows.clear();
    state.alerts.problem = Some(Problem::Access);
    shown.place(&state, &mut canvas);
    let names = shown.panel.names(&shown.view(&state));
    assert!(names.iter().all(|n| !n.name.contains("지우기")));
    let access = names.iter().find(|n| n.name == "권한 설정").unwrap().area.center();
    shown.pointer(&state, &mut canvas, Pointer::Down(access, Button::Left, 1), Mods::default());
    shown.pointer(&state, &mut canvas, Pointer::Up(access, Button::Left), Mods::default());
    assert!(matches!(shown.orders.commands.as_slice(), [Command::AlertAccess]));
}

#[test]
fn a_first_visit_offers_to_request_permission() {
    let _turn = crate::words::speak(Language::Korean);
    let (mut shown, mut canvas, mut state) = panel();
    state.alerts.rows.clear();
    state.alerts.problem = Some(Problem::Unspecified);
    shown.place(&state, &mut canvas);
    let names = shown.panel.names(&shown.view(&state));
    let request = names.iter().find(|n| n.name == "권한 요청").unwrap().area.center();
    shown.pointer(&state, &mut canvas, Pointer::Down(request, Button::Left, 1), Mods::default());
    shown.pointer(&state, &mut canvas, Pointer::Up(request, Button::Left), Mods::default());
    assert!(matches!(shown.orders.commands.as_slice(), [Command::AlertAccess]));
}

#[test]
fn the_bell_keeps_its_monitor_anchor_and_right_click_opens_settings() {
    let _turn = crate::words::speak(Language::Korean);
    let (test, mut canvas, mut state) = panel();
    state.alerts.unread = true;
    let stage = Stage::without_window(&canvas.device, 1.);
    let mut bar = Shown::new(None, Box::new(crate::bar::Bar::new(false)), stage, test.room, 1., Part::Usual);
    bar.place(&state, &mut canvas);
    bar.layers(&state, &mut canvas);
    let names = bar.panel.names(&bar.view(&state));
    let area = names.iter().find(|n| n.name == "새 알림").unwrap().area;
    for button in [Button::Left, Button::Right] {
        bar.pointer(&state, &mut canvas, Pointer::Down(area.center(), button, 1), Mods::default());
        bar.pointer(&state, &mut canvas, Pointer::Up(area.center(), button), Mods::default());
        assert_eq!(bar.orders.anchor, Some(area));
        let command = bar.orders.commands.pop().unwrap();
        assert!(matches!((button, command), (Button::Left, Command::Alerts) | (Button::Right, Command::AlertSettings)));
    }
    state.tidying.sharing = true;
    assert!(bar.panel.names(&bar.view(&state)).iter().all(|n| n.name != "새 알림"));
}
