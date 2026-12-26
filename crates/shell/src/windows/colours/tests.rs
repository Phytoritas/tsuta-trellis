use super::*;
use crate::store::TestFolder;

const FRONT: Frame = Frame {
    caption: 1,
    text: 2,
    border: 3,
};
const BACK: Frame = Frame {
    caption: 4,
    text: 5,
    border: 6,
};
const SCHEME: Scheme = Scheme {
    dark: true,
    front: FRONT,
    back: BACK,
};
const FIRST: WindowId = WindowId(20);
const SECOND: WindowId = WindowId(21);
const DIALOG: WindowId = WindowId(22);

#[derive(Default)]
struct Fake {
    windows: BTreeMap<WindowId, Before>,
    writes: Vec<(WindowId, DWMWINDOWATTRIBUTE, u32)>,
    refuse: Option<WindowId>,
}

impl Fake {
    fn add(&mut self, id: WindowId, born: u64, border_only: bool) {
        let owner = Owner {
            process: id.0 as u32,
            born,
        };
        self.windows.insert(
            id,
            Before {
                owner,
                dark: false,
                border_only,
            },
        );
    }
}

impl Desktop for Fake {
    fn owner(&self, id: WindowId) -> Option<Owner> {
        self.windows.get(&id).map(|w| w.owner)
    }

    fn before(&self, id: WindowId) -> Option<Before> {
        self.windows.get(&id).copied()
    }

    fn dark(&self, id: WindowId) -> Option<bool> {
        self.windows.get(&id).map(|w| w.dark)
    }

    fn set(&mut self, id: WindowId, attribute: DWMWINDOWATTRIBUTE, value: u32) -> bool {
        if self.refuse == Some(id) {
            return false;
        }
        if attribute == DWMWA_USE_IMMERSIVE_DARK_MODE {
            self.windows.get_mut(&id).unwrap().dark = value != 0;
        }
        self.writes.push((id, attribute, value));
        true
    }
}

#[test]
fn opening_a_dialog_and_moving_focus_keep_the_original_frame() {
    let place = TestFolder::new("colours-focus");
    let mut desk = Fake::default();
    desk.add(FIRST, 10, false);
    desk.add(SECOND, 11, true);
    let mut frames = Frames::new(&place.0, SCHEME, FIRST);
    frames
        .update(&mut desk, [FIRST, SECOND].into_iter())
        .unwrap();
    assert!(
        desk.writes
            .contains(&(FIRST, DWMWA_CAPTION_COLOR, FRONT.caption))
    );
    assert!(
        desk.writes
            .contains(&(SECOND, DWMWA_BORDER_COLOR, BACK.border))
    );
    assert_eq!(
        desk.writes.iter().filter(|(id, ..)| *id == SECOND).count(),
        1
    );
    desk.add(DIALOG, 12, false);
    frames.front = DIALOG;
    frames
        .update(&mut desk, [FIRST, DIALOG].into_iter())
        .unwrap();
    assert!(desk.writes.contains(&(FIRST, DWMWA_TEXT_COLOR, BACK.text)));
    assert!(
        desk.writes
            .contains(&(DIALOG, DWMWA_TEXT_COLOR, FRONT.text))
    );
    drop(frames);
    desk.writes.clear();
    Frames::give_back(&mut desk, &place.0.join(FILE)).unwrap();
    assert_eq!(desk.dark(FIRST), Some(false));
    assert_eq!(desk.dark(DIALOG), Some(false));
    assert_eq!(desk.writes.len(), 9);
    assert!(desk.writes.iter().all(|(_, attribute, value)| {
        *attribute == DWMWA_USE_IMMERSIVE_DARK_MODE || *value == DWMWA_COLOR_DEFAULT
    }));
    assert!(!Frames::pending(&place.0));
}

#[test]
fn a_reused_handle_and_a_closed_window_are_left_alone_after_a_crash() {
    let place = TestFolder::new("colours-crash");
    let mut desk = Fake::default();
    desk.add(FIRST, 100, false);
    desk.add(SECOND, 101, false);
    desk.add(DIALOG, 102, false);
    let mut frames = Frames::new(&place.0, SCHEME, FIRST);
    frames
        .update(&mut desk, [FIRST, SECOND, DIALOG].into_iter())
        .unwrap();
    drop(frames);
    desk.writes.clear();
    desk.windows.remove(&FIRST);
    desk.add(SECOND, 103, false);
    desk.refuse = Some(DIALOG);
    assert!(Frames::give_back(&mut desk, &place.0.join(FILE)).is_err());
    assert!(Frames::pending(&place.0));
    assert!(desk.writes.is_empty());
    desk.refuse = None;
    Frames::give_back(&mut desk, &place.0.join(FILE)).unwrap();
    assert_eq!(desk.writes.len(), 4);
    assert!(desk.writes.iter().all(|(id, ..)| *id == DIALOG));
}

#[test]
fn no_frame_changes_until_the_journal_is_safe() {
    let place = TestFolder::new("colours-write");
    fs::create_dir(place.0.join(FILE)).unwrap();
    let mut desk = Fake::default();
    desk.add(FIRST, 10, false);
    let mut frames = Frames::new(&place.0, SCHEME, FIRST);
    assert!(frames.update(&mut desk, [FIRST].into_iter()).is_err());
    assert!(desk.writes.is_empty());
    assert_eq!(frames.count(), 0);
}
#[test]
fn a_refused_window_is_never_left_in_the_restore_list() {
    let place = TestFolder::new("colours-refused");
    let mut desk = Fake::default();
    desk.add(FIRST, 20, false);
    desk.add(SECOND, 21, false);
    desk.refuse = Some(FIRST);
    let mut frames = Frames::new(&place.0, SCHEME, SECOND);
    frames
        .update(&mut desk, [FIRST, SECOND].into_iter())
        .unwrap();
    assert_eq!(frames.count(), 1);
    assert!(desk.writes.iter().all(|(id, ..)| *id == SECOND));
    Frames::give_back(&mut desk, &place.0.join(FILE)).unwrap();
    assert!(!Frames::pending(&place.0));
}
