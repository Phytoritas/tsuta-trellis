use super::*;
use crate::{
    demo::{self, Demo},
    engine::Reply,
    host::{Host, Options, Stand},
    shown::Shown,
    state::Part,
};
use tsuta_ui::{
    graphics::Device,
    layers::{self, Stage},
};

fn room(w: f32, h: f32) -> Room {
    let screen = Rect::new(0., 0., w, h);
    Room { screen, work: screen, bar: Rect::new(0., 0., w, 40.), ..Room::default() }
}

#[test]
fn the_tray_and_other_screens_keep_their_space() {
    let mut state = demo::state_of(Some(Screen::Moments), Part::Usual, false);
    let mut r = room(1280., 720.);
    state.moments.show(Moment::Work(Id::Trellis(1)));
    r.anchor = Some(Rect::new(640., 5., 24., 24.));
    let pane = |r: &Room, state: &State| layout::dock(r, state, 368., 192.).0;
    assert_eq!(pane(&r, &state).y, 40. + tsuta_ui::desk::BELOW_BAR);
    state.open = vec![Screen::Sheet];
    assert!(pane(&r, &state).y > 498.);
    state.open.push(Screen::Drawer);
    assert_eq!(pane(&r, &state).x, 16.);
    state.open = vec![Screen::Find];
    assert!(pane(&r, &state).y > 535.);
    state.open = vec![Screen::Sheet];
    r.at_bottom = true;
    r.bar.y = 680.;
    assert!(pane(&r, &state).bottom() < 222.);
    state.open = vec![Screen::Drawer];
    assert_eq!(pane(&room(1600., 900.), &state).right(), 1256.);
}

struct DemoPane {
    shown: Shown,
    state: State,
    canvas: Canvas,
}

impl DemoPane {
    fn new(item: Option<Moment>) -> Self {
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let mut state = demo::state_of(Some(Screen::Moments), Part::Usual, false);
        if let Some(item) = item {
            state.moments.show(item)
        }
        let stage = Stage::without_window(&canvas.device, 1.);
        let mut shown = Shown::new(Some(Screen::Moments), Box::<Moments>::default(), stage, room(1600., 900.), 1., Part::Usual);
        shown.place(&state, &mut canvas);
        shown.layers(&state, &mut canvas);
        shown.ask(&state, &mut canvas, |panel, cx| panel.opened(cx));
        Self { shown, canvas, state }
    }
    fn pointer(&mut self, pointer: Pointer) {
        self.shown.pointer(&self.state, &mut self.canvas, pointer, Mods::default());
    }
    fn wake(&mut self, after: Duration) {
        layers::pass(after);
        self.shown.orders.wake = None;
        self.shown.ask(&self.state, &mut self.canvas, |panel, cx| panel.woke(cx));
    }
}

#[test]
fn a_missing_demo_thumbnail_needs_no_second_frame_or_repeated_delivery() {
    use crate::engine::Engine;
    let mut demo = Demo::new(None);
    let mut d = DemoPane::new(None);
    for opening in 0..2 {
        if opening != 0 {
            d.shown.ask(&d.state, &mut d.canvas, |p, cx| p.opened(cx));
        }
        let mut orders = std::mem::take(&mut d.shown.orders);
        assert!(orders.paint.is_some());
        let request = orders.commands.pop().unwrap();
        assert!(matches!(request, Command::Thumbnails(_)));
        let reply = demo.carry_out(&mut d.state, request);
        assert_eq!(reply.changed.contains(&What::Files), opening == 0);
        for change in reply.changed {
            d.shown.ask(&d.state, &mut d.canvas, |p, cx| p.changed(change, cx));
        }
        assert!(d.shown.orders.paint.is_none());
    }
    let thumbnail = d.state.thumbnails.values_mut().next().unwrap();
    *thumbnail = Some(std::sync::Arc::new(trellis_files::api::Picture { width: 1, height: 1, pixels: vec![255; 4] }));
    d.shown.ask(&d.state, &mut d.canvas, |p, cx| p.changed(What::Files, cx));
    assert!(d.shown.orders.paint.is_some());
}

#[test]
fn a_download_waits_under_the_pointer_and_never_moves_on_timeout() {
    let mut d = DemoPane::new(None);
    let at = d.shown.inside().center();
    d.pointer(Pointer::Move(at));
    d.wake(OFFER);
    assert!(d.shown.orders.wake.is_none());
    assert!(!d.shown.orders.commands.iter().any(|c| matches!(c, Command::DismissMoment)));
    d.pointer(Pointer::Leave);
    d.wake(OFFER);
    assert!(d.shown.orders.commands.iter().any(|c| matches!(c, Command::DismissMoment)));
    assert!(!d.shown.orders.commands.iter().any(|c| matches!(c, Command::MoveDownload { .. })));
}

#[test]
fn only_a_matched_press_and_release_moves_the_file() {
    let mut d = DemoPane::new(None);
    let view = d.shown.view(&d.state);
    let buttons = d.shown.panel.names(&view);
    let button = buttons.iter().find(|c| c.role == Role::Button).unwrap().area.center();
    d.pointer(Pointer::Up(button, Button::Left));
    assert!(!d.shown.orders.commands.iter().any(|c| matches!(c, Command::MoveDownload { .. })));
    d.pointer(Pointer::Down(button, Button::Left, 1));
    assert!(d.shown.orders.keyboard);
    d.pointer(Pointer::Up(button, Button::Left));
    assert!(matches!(d.shown.orders.commands.iter().rev().nth(1), Some(Command::MoveDownload { into: Some(_), .. })));
}

#[test]
fn opening_the_picker_does_not_discard_the_offer() {
    let mut d = DemoPane::new(None);
    d.shown.orders = Orders::default();
    d.shown.key(&d.state, &mut d.canvas, Key::Tab, Mods::default());
    d.shown.key(&d.state, &mut d.canvas, Key::Tab, Mods::default());
    d.shown.key(&d.state, &mut d.canvas, Key::Enter, Mods::default());
    assert!(matches!(&d.shown.orders.commands[..], [Command::MoveDownload { into: None, .. }]));
}

#[test]
fn work_updates_coalesce_and_finish_with_one_dismissal() {
    let id = Id::Trellis(1);
    let mut d = DemoPane::new(Some(Moment::Work(id)));
    let mut w = d.state.moments.work(id).unwrap().work.clone();
    w.total = 0;
    d.shown.orders = Orders::default();
    for _ in 0..10 {
        d.state.moments.update(id, w.clone());
        d.shown.ask(&d.state, &mut d.canvas, |p, cx| p.changed(What::Moments, cx));
    }
    let names = d.shown.panel.names(&d.shown.view(&d.state));
    assert!(names.iter().all(|name| !name.name.contains('%')));
    assert!(d.shown.orders.paint.is_none());
    d.wake(STEP);
    assert!(d.shown.orders.paint.is_some());
    assert!(d.shown.orders.wake.is_none());
    w.state = WorkState::Finished;
    d.state.moments.update(id, w);
    d.shown.ask(&d.state, &mut d.canvas, |p, cx| p.changed(What::Moments, cx));
    assert!(d.state.moments.works.is_empty());
    d.wake(LAST);
    assert!(matches!(d.shown.orders.commands.as_slice(), [Command::DismissMoment]));
}

#[test]
fn undo_uses_the_owner_and_is_not_repeated() {
    let mut d = DemoPane::new(Some(Moment::Deeds));
    let view = d.shown.view(&d.state);
    let point = d.shown.panel.names(&view)[1].area.center();
    assert!(d.shown.orders.wake.is_none());
    for _ in 0..2 {
        d.pointer(Pointer::Down(point, Button::Left, 1));
        d.pointer(Pointer::Up(point, Button::Left));
    }
    assert!(matches!(d.shown.orders.commands.as_slice(), [Command::UndoDeed(Id::Trellis(1))]));
}

#[test]
fn every_action_title_fits_the_actual_history_row_in_both_languages() {
    use trellis_words::Language;
    use tsuta_shell::workspace::link::DeedKind::*;
    let mut d = DemoPane::new(Some(Moment::Deeds));
    d.state.moments.deeds.truncate(1);
    d.state.open.push(Screen::Drawer);
    d.shown.room = room(1280., 720.);
    for &language in Language::ALL {
        let words = language.words();
        for n in [1, 3, 10_000, u64::MAX] {
            for (kind, title) in [
                (Move, (words.moved)(n)),
                (Copy, (words.copied)(n)),
                (Rename, (words.renamed_many)(n)),
                (Recycle, (words.recycled)(n)),
                (Pack, if language == Language::Korean { format!("ZIP으로 묶음 ({n})") } else { format!("Created ZIP ({n})") }),
                (NewFolder, words.new_folder.into()),
            ] {
                let deed = &mut d.state.moments.deeds[0].1;
                deed.kind = Some(kind);
                deed.title = title.clone();
                d.shown.place(&d.state, &mut d.canvas);
                let pane = parts::inner(d.shown.inside());
                let line = layout::title_line(layout::row(pane, 0));
                assert!(line.w > 0. && d.shown.area.right() - parts::SHADOW <= 1280. - 344.);
                d.canvas
                    .picture_of((640, 160), 1., |canvas| {
                        assert!(!canvas.text(&title, line, parts::strong(), d.state.desk().ink), "{title}");
                    })
                    .unwrap();
            }
        }
    }
}

#[test]
fn quiet_hours_allow_explicit_undo_and_view_of_a_missed_download() {
    use tsuta_shell::system::quiet::Quiet;
    let _turn = crate::words::speak(trellis_words::Language::Korean);
    for quiet in [Quiet::Priority, Quiet::Alarms] {
        let mut d = DemoPane::new(None);
        d.state.quiet = quiet;
        let download = d.state.moments.front().unwrap().clone();
        d.state.moments.queue.truncate(1);
        d.state.moments.deeds.retain(|(id, _)| *id == Id::Trellis(3));
        d.state.moments.quiet_hours(true);
        d.state.apply(&Command::ShowMoment(Moment::Deeds));
        d.shown.orders = Orders::default();
        d.shown.place(&d.state, &mut d.canvas);
        d.shown.ask(&d.state, &mut d.canvas, |panel, cx| panel.opened(cx));
        assert!(!d.shown.orders.close);
        let names = d.shown.panel.names(&d.shown.view(&d.state));
        assert_eq!(names.len(), 4);
        assert!(names[1].name.starts_with(words::take_back()));
        assert!(names[2].name.starts_with(either("보기", "View")));
        for button in &names[1..=2] {
            assert_eq!(button.role, Role::Button);
            let at = button.area.center();
            d.pointer(Pointer::Down(at, Button::Left, 1));
            d.pointer(Pointer::Up(at, Button::Left));
        }
        assert!(
            matches!(&d.shown.orders.commands[..], [Command::UndoDeed(Id::Trellis(3)), Command::ShowMoment(m)] if *m == download)
        );
    }
}

#[test]
fn opening_a_missed_reading_from_recent_actions_preserves_its_text() {
    let mut d = DemoPane::new(None);
    d.state.moments.defer();
    d.state.moments.deeds.clear();
    let reading = Moment::Reading("글자\n다음 줄".into());
    d.state.moments.enqueue(reading.clone());
    assert!(d.state.moments.defer());
    d.state.moments.show(Moment::Deeds);
    d.shown.orders = Orders::default();
    d.shown.ask(&d.state, &mut d.canvas, |panel, cx| panel.changed(What::Moments, cx));
    d.shown.place(&d.state, &mut d.canvas);
    let names = d.shown.panel.names(&d.shown.view(&d.state));
    assert!(names[1].name.contains("글자"));
    d.shown.key(&d.state, &mut d.canvas, Key::Tab, Mods::default());
    d.shown.key(&d.state, &mut d.canvas, Key::Enter, Mods::default());
    assert!(matches!(&d.shown.orders.commands[..], [Command::ShowMoment(item)] if *item==reading));
}

#[test]
fn reading_stays_until_closed_or_sharing_begins() {
    let text = "글자\n".repeat(40);
    let mut d = DemoPane::new(Some(Moment::Reading(text.clone())));
    d.wake(OFFER);
    assert!(d.shown.orders.commands.is_empty() && d.shown.orders.wake.is_none());
    d.shown.key(&d.state, &mut d.canvas, Key::End, Mods::default());
    d.shown.key(&d.state, &mut d.canvas, Key::Enter, Mods::default());
    assert!(matches!(&d.shown.orders.commands[..],[Command::CopyText(s)] if *s==text));
    d.state.tidying.sharing = true;
    d.shown.ask(&d.state, &mut d.canvas, |p, cx| p.changed(What::Tidying, cx));
    assert!(d.shown.orders.close);
    assert!(d.shown.panel.names(&d.shown.view(&d.state)).is_empty());
}

/// Like bench_win, with a demo transfer on the offscreen bar. No input is sent to Windows.
#[test]
#[ignore = "times the offscreen WARP window, run in release on its own"]
fn measure_work() {
    trellis_words::Language::Korean.select();
    let options = Options { stand: Stand::Aside { width: 2560, height: 1600, dpi: 144 }, keys: false, monitor: None };
    let id = Id::Trellis(1);
    let mut host = Host::start(options, |_| {
        let mut state = demo::state_of(Some(Screen::Moments), Part::Usual, false);
        state.moments.show(Moment::Work(id));
        let mut demo = Demo::new(None);
        demo.dress(&mut state);
        Ok((Box::new(demo), state))
    })
    .unwrap();
    let run = |host: &mut Host, time: Duration| {
        let end = Instant::now() + time;
        while Instant::now() < end {
            host.turn(Some(end), None);
        }
    };
    let wait_for_draw = |host: &mut Host| {
        while {
            let p = host.program.borrow();
            p.waits_to_paint(p.screen(Screen::Moments).unwrap())
        } {
            host.turn(Some(Instant::now() + Duration::from_millis(1)), None);
        }
    };
    let open = |host: &mut Host| {
        let start = Instant::now();
        host.program.borrow_mut().command(Command::Open(Screen::Moments, Part::Usual));
        wait_for_draw(host);
        start.elapsed()
    };
    run(&mut host, Duration::from_secs(10));
    let first = open(&mut host);
    let mut steps = Vec::new();
    for i in 0..16 {
        run(&mut host, Duration::from_millis(213));
        let start = Instant::now();
        {
            let mut p = host.program.borrow_mut();
            let mut w = p.state.moments.work(id).unwrap().work.clone();
            w.done += w.total / 100;
            w.bytes_per_second = (69 + i) << 20;
            p.state.moments.update(id, w);
            let mut reply = Reply::default();
            reply.change(What::Moments);
            p.take_over(reply);
            p.settle();
            p.paint();
        }
        wait_for_draw(&mut host);
        steps.push(start.elapsed().as_micros());
    }
    let mut warm = Vec::new();
    for _ in 0..4 {
        host.program.borrow_mut().command(Command::Close(Screen::Moments));
        run(&mut host, Duration::from_millis(160));
        warm.push(open(&mut host).as_micros());
        run(&mut host, Duration::from_millis(215));
    }
    println!("moment_us {} {:?} {:?}", first.as_micros(), steps, warm);
    host.program.borrow_mut().command(Command::Quit);
    host.run(None);
}
