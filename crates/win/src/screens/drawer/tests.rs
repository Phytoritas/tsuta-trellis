use super::*;
use crate::{demo, screens::Screen, shown::Shown, state::Part};
use tsuta_ui::{graphics::Device, layers::Stage};

fn open() -> (Shown, State, Canvas) {
    let state = demo::state_of(Some(Screen::Drawer), Part::Usual, false);
    let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
    let stage = Stage::without_window(&canvas.device, 1.0);
    let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let room = Room { screen, work: screen, bar: Rect { h: 40.0, ..screen }, ..Room::default() };
    let mut shown = Shown::new(Some(Screen::Drawer), Screen::Drawer.panel(), stage, room, 1.0, Part::Usual);
    shown.place(&state, &mut canvas);
    shown.layers(&state, &mut canvas);
    shown.ask(&state, &mut canvas, |panel, cx| panel.opened(cx));
    assert!(matches!(shown.orders.commands.as_slice(), [Command::RefreshDrawer]));
    shown.orders = Orders::default();
    (shown, state, canvas)
}

#[test]
fn pictures_reach_both_edges_in_a_stack_and_keep_a_single_screenshot_whole() {
    use std::sync::Arc;
    use trellis_files::api::Picture;
    let (mut shown, mut state, mut canvas) = open();
    let inks = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    state.drawer[0].pictures =
        inks.iter().map(|ink| Arc::new(Picture { width: 80, height: 80, pixels: ink.repeat(80 * 80) })).collect();
    for count in [3, 2, 1] {
        state.drawer[0].paths.truncate(count);
        state.drawer[0].pictures.truncate(count);
        shown.ask(&state, &mut canvas, |p, cx| p.changed(What::Drawer, cx));
        let view = shown.view(&state);
        let row = shown.panel.names(&view).into_iter().find(|n| matches!(n.role, Role::Entry(_))).unwrap().area;
        let card = canvas.picture_of((292, 84), 1.0, |c| c.moved(-row.x, -row.y, |c| shown.panel.paint(c, row, &view))).unwrap();
        let pixel = |x: usize, y: usize| {
            let start = 4 * (y * 292 + x);
            &card.pixels[start..start + 4]
        };
        if count > 1 {
            let pitch = if count == 3 { 94 } else { 141 };
            for (i, ink) in inks.iter().take(count).enumerate() {
                assert_eq!(pixel(i * pitch + 3, 30), ink);
            }
            assert_eq!(pixel(288, 30), inks[count - 1]);
        } else {
            // The square fits at its own size inside the two dip inset, with round corners.
            assert_eq!(pixel(106, 42), inks[0]);
            assert_eq!(pixel(185, 42), inks[0]);
            assert_eq!(pixel(146, 2), inks[0]);
            assert_ne!(pixel(105, 42), inks[0]);
            assert_ne!(pixel(106, 2), inks[0]);
        }
    }
}

#[test]
fn the_last_row_and_controls_survive_a_short_screen_and_two_hundred_items() {
    let (mut shown, mut state, mut canvas) = open();
    assert_eq!(parts::inner(shown.area), Rect::new(948.0, 52.0, 320.0, 656.0));
    assert_eq!(shown.panel.manners(), Manners { focus: true, ..Manners::QUIET });
    state.drawer =
        state.drawer.iter().cycle().take(200).enumerate().map(|(i, t)| Thing { id: i as u64 + 1, ..t.clone() }).collect();
    shown.ask(&state, &mut canvas, |p, cx| p.changed(What::Drawer, cx));
    shown.key(&state, &mut canvas, Key::End, Mods::default());
    let names = shown.panel.names(&shown.view(&state));
    assert!(names.iter().filter(|n| matches!(n.role, Role::Entry(_))).count() < 12);
    assert_eq!(names.iter().filter(|n| n.role == Role::Entry(true)).count(), 1);
    shown.key(&state, &mut canvas, Key::Up, Mods { alt: true, ..Mods::default() });
    shown.key(&state, &mut canvas, Key::Delete, Mods::default());
    assert!(matches!(shown.orders.commands.as_slice(), [Command::OrderThing(200, 198), Command::RemoveThing(200)]));
    state.drawer.clear();
    shown.ask(&state, &mut canvas, |p, cx| p.changed(What::Drawer, cx));
    shown.orders = Orders::default();
    shown.key(&state, &mut canvas, Key::Enter, Mods::default());
    shown.key(&state, &mut canvas, Key::Letter('Z'), Mods { ctrl: true, shift: true, alt: false });
    assert!(shown.orders.commands.is_empty());
    assert_eq!(shown.panel.names(&shown.view(&state)).iter().filter(|n| n.role == Role::Button).count(), 1);
}

#[test]
fn keys_and_named_buttons_request_the_same_actions() {
    let (mut shown, state, mut canvas) = open();
    shown.key(&state, &mut canvas, Key::Enter, Mods::default());
    shown.key(&state, &mut canvas, Key::Letter('Z'), Mods { ctrl: true, shift: true, alt: false });
    assert!(matches!(
        shown.orders.commands.as_slice(),
        [Command::RefreshDrawer, Command::Collect(None), Command::RefreshDrawer, Command::Pack(None)]
    ));
    shown.orders = Orders::default();
    let buttons = shown.panel.names(&shown.view(&state));
    for b in buttons.into_iter().filter(|n| n.role == Role::Button) {
        let at = b.area.center();
        shown.pointer(&state, &mut canvas, Pointer::Down(at, Button::Left, 1), Mods::default());
        shown.pointer(&state, &mut canvas, Pointer::Up(at, Button::Left), Mods::default());
    }
    assert!(shown.orders.close);
    assert!(matches!(
        shown.orders.commands.as_slice(),
        [Command::RefreshDrawer, Command::Collect(None), Command::RefreshDrawer, Command::Pack(None), Command::ClearDrawer]
    ));
}

#[test]
fn drop_feedback_and_progress_follow_real_events() {
    use tsuta_shell::workspace::link::{Deed, Work};
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    let (mut shown, mut state, mut canvas) = open();
    for on in [true, false] {
        shown.ask(&state, &mut canvas, |p, cx| p.done(Box::new(DragOver(on)), cx));
        let names = shown.panel.names(&shown.view(&state));
        assert_eq!(names.iter().any(|n| n.name.contains("Drop here") || n.name.contains("놓으면")), on);
    }
    let mut work = Work {
        id: 34,
        title: words::packing().into(),
        text: "notes".into(),
        done: 1,
        total: 4,
        bytes_per_second: 1,
        state: WorkState::Running,
        window: 0,
    };
    state.moments.update(Id::Trellis(34), work.clone());
    assert!(Status::of(&state).title.is_empty());
    state.moments.update(Id::Win(34), work.clone());
    assert!(Status::of(&state).title.contains("25%"));
    work.state = WorkState::Finished;
    state.moments.update(Id::Win(34), work);
    let folder = std::env::temp_dir();
    let result = folder.join("notes (2).zip");
    state.moments.done(
        Id::Win(34),
        Deed {
            id: 34,
            kind: Some(DeedKind::Pack),
            title: "Archive".into(),
            text: folder.to_string_lossy().into_owned(),
            when: 0,
            files: vec![result],
        },
    );
    shown.ask(&state, &mut canvas, |p, cx| p.changed(What::Moments, cx));
    let names = shown.panel.names(&shown.view(&state));
    let at = names.iter().find(|n| n.role == Role::Button && n.name.contains("notes (2).zip")).unwrap().area.center();
    shown.pointer(&state, &mut canvas, Pointer::Down(at, Button::Left, 1), Mods::default());
    shown.pointer(&state, &mut canvas, Pointer::Up(at, Button::Left), Mods::default());
    assert!(matches!(shown.orders.commands.as_slice(),[Command::OpenFile(path)] if *path==folder));
}

#[test]
fn the_handle_counts_only_while_folded() {
    let (shown, mut state, mut canvas) = open();
    let mut handle = Screen::Handle.panel();
    assert_eq!(handle.place(&shown.room, &state, &mut canvas), Rect::new(1256.0, 346.0, 24.0, 68.0));
    state.open.push(Screen::Drawer);
    handle.place(&shown.room, &state, &mut canvas);
    assert!(!handle.holds(Point { x: 6.0, y: 20.0 }));
    assert!(handle.names(&shown.view(&state)).is_empty());
    state.open.clear();
    state.drawer.clear();
    assert_eq!(handle.place(&shown.room, &state, &mut canvas).w, 10.0);
}

#[test]
#[ignore = "Simulates a drag inside an offscreen panel. Never calls OLE or the clipboard."]
fn reorder_inside_and_export_once_on_leaving() {
    let (mut shown, state, mut canvas) = open();
    let names = shown.panel.names(&shown.view(&state));
    let mut rows = names.iter().filter(|n| matches!(n.role, Role::Entry(_)));
    let first = rows.next().unwrap().area.center();
    let second = rows.next().unwrap().area;
    let below = Point { x: first.x, y: second.bottom() - 1.0 };
    let mut send = |event| shown.pointer(&state, &mut canvas, event, Mods::default());
    send(Pointer::Down(first, Button::Left, 1));
    send(Pointer::Move(below));
    send(Pointer::Up(below, Button::Left));
    send(Pointer::Down(first, Button::Left, 1));
    send(Pointer::Move(Point::default()));
    send(Pointer::Move(Point::default()));
    send(Pointer::Up(below, Button::Left));
    assert!(matches!(shown.orders.commands.as_slice(),[Command::OrderThing(1,1),Command::DragThings(ids)] if ids==&[1]));
}

#[test]
#[ignore = "Offscreen mouse paths only. No system input, OLE or clipboard."]
fn a_file_and_text_leave_once_and_the_drawer_stops_at_release_or_cancel() {
    let (mut shown, mut state, mut canvas) = open();
    state.drawer.retain(|item| matches!(item.kind, Kind::File | Kind::Text));
    shown.ask(&state, &mut canvas, |p, cx| p.changed(What::Drawer, cx));
    for (kind, dx, dy) in [(Kind::File, -1190.0, 186.0), (Kind::Text, -1408.0, -73.0)] {
        let (index, item) = state.drawer.iter().enumerate().find(|(_, t)| t.kind == kind).unwrap();
        let names = shown.panel.names(&shown.view(&state));
        let at = names.iter().filter(|n| matches!(n.role, Role::Entry(_))).nth(index).unwrap().area.center();
        shown.orders = Orders::default();
        shown.pointer(&state, &mut canvas, Pointer::Down(at, Button::Left, 1), Mods::default());
        for i in 1..=40 {
            let t = i as f32 / 40.0;
            let point = Point { x: at.x + dx * t, y: at.y + dy * t };
            shown.pointer(&state, &mut canvas, Pointer::Move(point), Mods::default());
        }
        assert!(matches!(shown.orders.commands.as_slice(), [Command::DragThings(ids)] if ids == &[item.id]));
        assert!(shown.orders.wake.is_none());
        shown.orders = Orders::default();
        // Capture is lost to OLE. The source window need not receive button-up.
        shown.pointer(&state, &mut canvas, Pointer::Leave, Mods::default());
        shown.ask(&state, &mut canvas, |p, cx| p.woke(cx));
        assert!(shown.orders.commands.is_empty() && shown.orders.paint.is_none() && shown.orders.wake.is_none());
    }
}
