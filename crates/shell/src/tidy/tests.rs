use super::*;
use crate::windows::seen_frame;
use crate::windows::tests::TestWindow;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

const SOON: Duration = Duration::from_secs(5);

fn started() -> (Tidy, Receiver<TidyChange>) {
    let (tell, told) = channel();
    let sink: Sink = Arc::new(move |event| {
        if let Event::Tidy(change) = event {
            let _ = tell.send(change);
        }
    });
    (Tidy::new(sink), told)
}

/// A place far outside of all monitors, so that nobody sees the test.
fn far_away() -> Monitor {
    let area = Rect::new(-30_000, -30_000, 1_600, 900);
    let probe = TestWindow::new("Tsuta probe");
    let nearest = crate::monitors::monitor_of(probe.id.handle());
    let monitor = monitors()
        .into_iter()
        .find(|monitor| monitor.handle == nearest)
        .unwrap();
    Monitor {
        area,
        work: area,
        primary: false,
        ..monitor
    }
}

#[test]
fn windows_go_to_their_places_and_back() {
    let monitor = far_away();
    let windows = [
        TestWindow::new("Tsuta one"),
        TestWindow::new("Tsuta two"),
        TestWindow::new("Tsuta three"),
    ];
    let ids: Vec<WindowId> = windows.iter().map(|window| window.id).collect();
    let _pixels = crate::monitors::TruePixels::new();
    let before: Vec<_> = ids
        .iter()
        .map(|id| place::whole(id.handle()).unwrap())
        .collect();
    let wanted = frames(
        Layout::Wide,
        monitor.work,
        12,
        false,
        &[Smallest::default(); 3],
    );
    let places: Vec<_> = ids.iter().copied().zip(wanted.clone()).collect();
    let gone = (WindowId(0x7fff_fff0), wanted[0]);
    let places: Vec<_> = places.into_iter().chain([gone]).collect();
    let moved = move_all(&places, &monitor);
    assert!(moved.refused.is_empty());
    assert_eq!(moved.gone, [gone.0]);
    let known = moved.before;
    let now: Vec<_> = ids
        .iter()
        .map(|id| seen_frame(id.handle()).unwrap())
        .collect();
    assert_eq!(now, wanted);
    assert!(
        known
            .iter()
            .all(|known| known.is_same() && known.restore().is_ok())
    );
    std::thread::sleep(Duration::from_millis(100));
    let after: Vec<_> = ids
        .iter()
        .map(|id| place::whole(id.handle()).unwrap())
        .collect();
    assert_eq!(after, before);
}

#[test]
fn the_smallest_size_is_asked_for() {
    let _pixels = crate::monitors::TruePixels::new();
    let window = TestWindow::new("Tsuta small");
    let smallest = place::smallest(window.id);
    assert!((60..600).contains(&smallest.width), "{smallest:?}");
    assert!((10..200).contains(&smallest.height), "{smallest:?}");
}

#[test]
fn a_hanging_window_does_not_stop_the_others() {
    let monitor = far_away();
    let (hangs, moves) = (
        TestWindow::made("Tsuta hangs", true),
        TestWindow::new("Tsuta moves"),
    );
    let _pixels = crate::monitors::TruePixels::new();
    let before = std::time::Instant::now();
    assert!(place::smallest(hangs.id).width > 0);
    let place = Rect::new(-29_900, -29_900, 500, 400);
    move_all(&[(hangs.id, place), (moves.id, place)], &monitor);
    assert!(
        before.elapsed() < Duration::from_secs(1),
        "{:?}",
        before.elapsed()
    );
    assert_eq!(seen_frame(moves.id.handle()).unwrap(), place);
}

#[test]
fn a_window_stays_on_top_until_it_is_let_go() {
    let (tidy, told) = started();
    let window = TestWindow::new("Tsuta on top");
    let is_on_top = || {
        std::thread::sleep(Duration::from_millis(80));
        super::is_on_top(window.id)
    };
    tidy.keep_on_top(window.id, true);
    assert!(matches!(
        told.recv_timeout(SOON).unwrap(),
        TidyChange::OnTop { on: true, .. }
    ));
    assert!(is_on_top());
    drop(tidy);
    assert!(!is_on_top());
}

#[test]
fn our_windows_leave_recordings_in_sharing_mode() {
    let (mut tidy, told) = started();
    let window = TestWindow::new("Tsuta hidden from recordings");
    let affinity = || {
        let mut now = 0u32;
        unsafe { GetWindowDisplayAffinity(window.id.handle(), &mut now) }.unwrap();
        now
    };
    tidy.add_own_window(window.id).unwrap();
    assert_eq!(affinity(), WDA_NONE.0);
    tidy.share(true);
    assert!(matches!(
        told.recv_timeout(SOON).unwrap(),
        TidyChange::Sharing(true)
    ));
    assert_eq!(affinity(), WDA_EXCLUDEFROMCAPTURE.0);
    tidy.share(false);
    assert_eq!(affinity(), WDA_NONE.0);
}

#[test]
fn two_groups_leave_one_step_even_with_a_missing_window() {
    let monitor = far_away();
    let one = TestWindow::new("Tsuta first group");
    let two = TestWindow::new("Tsuta second group");
    let frame = Rect::new(-29_900, -29_900, 500, 400);
    let mut together = move_all(&[(one.id, frame)], &monitor);
    let missing = WindowId(0x7fff_fff0);
    together.include(move_all(&[(two.id, frame), (missing, frame)], &monitor));
    let steps = Mutex::default();
    let change = together.remembered(&steps);
    assert!(matches!(change, TidyChange::Arranged { left: 1, gone, .. } if gone == [missing]));
    let mut steps = lock(&steps);
    assert_eq!(steps.pop().unwrap().len(), 2);
    assert!(steps.is_empty());
}
