//! A Win press belongs to Start until another key or button joins it.
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const BUTTONS: [VIRTUAL_KEY; 5] = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];

/// Win down already read all five buttons. A short click may have ended before the hook was ready.
pub(super) fn clicked_since_down(read: impl Fn(VIRTUAL_KEY) -> i16) -> bool {
    BUTTONS.into_iter().any(|button| {
        let state = read(button);
        state < 0 || state & 1 != 0
    })
}

#[derive(Clone, Copy, Default)]
pub(super) struct Take {
    pub start: bool,
    pub trellis: bool,
    pub folders: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Pass,
    Mask,
    Start,
    Trellis,
    Explorer,
    Eat,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Press {
    win: Option<VIRTUAL_KEY>,
    alone: bool,
    /// Even after Win comes up, its E must not repeat into another window.
    swallowed: Option<u32>,
}

impl Press {
    pub fn alone(&self) -> Option<VIRTUAL_KEY> {
        self.win.filter(|_| self.alone)
    }

    pub fn interrupt(&mut self) {
        self.alone = false;
    }

    pub fn key(
        &mut self,
        take: Take,
        key: VIRTUAL_KEY,
        down: bool,
        time: u32,
        held: impl Fn(VIRTUAL_KEY) -> bool,
    ) -> Act {
        use Act::*;
        // A missed release must not eat the next word. Even the slowest repeat starts within a second.
        if down
            && self
                .swallowed
                .is_some_and(|last| time.wrapping_sub(last) > 1500)
        {
            self.swallowed = None;
        }
        let modified = || held(VK_CONTROL) || held(VK_SHIFT) || held(VK_MENU);
        if matches!(key, VK_LWIN | VK_RWIN) {
            if down {
                // The asynchronous state still describes the previous event.
                if held(key) {
                    return Pass;
                }
                let other = if key == VK_LWIN { VK_RWIN } else { VK_LWIN };
                self.win = Some(key);
                self.alone = take.start
                    && !held(other)
                    && !modified()
                    && self.swallowed.is_none()
                    && !held(VK_E)
                    && !BUTTONS.into_iter().any(&held);
                return if self.alone { Mask } else { Pass };
            }
            let start = self.win == Some(key) && self.alone && !modified();
            self.win = None;
            self.interrupt();
            return if start && take.start { Start } else { Pass };
        }
        self.interrupt();
        if key != VK_E {
            return Pass;
        }
        if self.swallowed.take().is_some() {
            if down {
                self.swallowed = Some(time);
            }
            return Eat;
        }
        if down
            && (take.trellis || take.folders)
            && !held(VK_E)
            && self.win.is_some_and(&held)
            && !(held(VK_LWIN) && held(VK_RWIN))
            && !modified()
        {
            if !take.trellis {
                return Explorer;
            }
            self.swallowed = Some(time);
            return Trellis;
        }
        Pass
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Act::*;

    const BOTH: Take = Take {
        start: true,
        trellis: true,
        folders: true,
    };

    #[test]
    fn the_mouse_is_needed_only_during_a_lone_press() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut press = Press::default();
            let held = |key| key == win;
            for key in [win, VK_D, VK_SHIFT, VK_E] {
                assert_eq!(press.key(BOTH, win, true, 0, |_| false), Mask);
                assert_eq!(press.key(BOTH, win, true, 1, held), Pass);
                assert_eq!(press.alone(), Some(win));
                press.key(BOTH, key, key != win, 2, held);
                assert_eq!(press.alone(), None);
                if key != win {
                    press.key(BOTH, key, false, 3, held);
                    assert_eq!(press.key(BOTH, win, false, 4, held), Pass);
                }
            }
            press.key(BOTH, win, true, 5, |_| false);
            press.interrupt();
            assert_eq!(press.alone(), None);
            assert_eq!(press.key(BOTH, win, false, 6, held), Pass);
            let take = Take {
                start: false,
                ..BOTH
            };
            assert_eq!(press.key(take, win, true, 7, |_| false), Pass);
            assert_eq!(press.alone(), None);
        }
    }

    #[test]
    fn a_button_can_go_down_and_up_before_the_mouse_hook_is_installed() {
        assert!(!clicked_since_down(|_| 0));
        assert!(!clicked_since_down(|_| 2));
        for button in BUTTONS {
            for state in [i16::MIN, 1, i16::MIN | 1] {
                assert!(clicked_since_down(|key| if key == button {
                    state
                } else {
                    0
                }));
            }
        }
    }

    #[test]
    fn only_a_lone_press_opens_start() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut press = Press::default();
            assert_eq!(press.key(BOTH, win, true, 0, |_| false), Mask);
            assert_eq!(press.key(BOTH, win, true, 1, |k| k == win), Pass);
            assert_eq!(press.key(BOTH, win, false, 2, |k| k == win), Start);
            assert_eq!(press.key(BOTH, win, false, 3, |_| false), Pass);
            for modifier in [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LBUTTON, VK_RBUTTON, VK_E] {
                assert_eq!(press.key(BOTH, win, true, 4, |k| k == modifier), Pass);
                assert_eq!(press.key(BOTH, win, false, 5, |k| k == win), Pass);
            }
            for key in [VK_L, VK_D, VK_LEFT, VK_V, VK_1, VK_X, VK_SHIFT] {
                press.key(BOTH, win, true, 0, |_| false);
                for down in [true, false] {
                    assert_eq!(press.key(BOTH, key, down, 1, |k| k == win), Pass);
                }
                assert_eq!(press.key(BOTH, win, false, 2, |k| k == win), Pass);
            }
            press.key(BOTH, win, true, 0, |_| false);
            press.interrupt();
            assert_eq!(press.key(BOTH, win, false, 2, |k| k == win), Pass);
        }
    }

    #[test]
    fn only_the_first_e_down_opens_a_tab_and_its_up_follows_it() {
        let mut press = Press::default();
        let take = Take {
            start: false,
            trellis: true,
            folders: false,
        };
        assert_eq!(press.key(take, VK_RWIN, true, 0, |_| false), Pass);
        let win = |k| k == VK_RWIN;
        assert_eq!(press.key(take, VK_E, true, 1, win), Trellis);
        assert_eq!(press.key(take, VK_E, true, 2, win), Eat);
        assert_eq!(press.key(take, VK_E, false, 3, win), Eat);
        assert_eq!(press.key(take, VK_E, true, 4, win), Trellis);
        assert_eq!(press.key(take, VK_RWIN, false, 5, win), Pass);
        assert_eq!(press.key(take, VK_E, true, 6, |_| false), Eat);
        assert_eq!(press.key(take, VK_E, false, 7, |_| false), Eat);
        assert_eq!(press.key(take, VK_E, true, 8, |_| false), Pass);
        assert_eq!(press.key(take, VK_RWIN, true, 9, |_| false), Pass);
        assert_eq!(press.key(take, VK_E, true, 10, win), Trellis);
        assert_eq!(press.key(take, VK_E, false, 3010, win), Eat);
    }

    #[test]
    fn lost_releases_and_other_shortcuts() {
        let mut press = Press::default();
        press.key(BOTH, VK_LWIN, true, 0, |_| false);
        for also in [VK_SHIFT, VK_MENU, VK_CONTROL, VK_RWIN, VK_E] {
            assert_eq!(
                press.key(BOTH, VK_E, true, 1, |k| k == VK_LWIN || k == also),
                Pass
            );
        }
        assert_eq!(
            press.key(
                Take {
                    start: true,
                    trellis: false,
                    folders: false,
                },
                VK_E,
                true,
                1,
                |k| k == VK_LWIN
            ),
            Pass
        );
        assert_eq!(press.key(BOTH, VK_E, true, 2, |_| false), Pass);
        assert_eq!(press.key(BOTH, VK_E, true, 3, |k| k == VK_LWIN), Trellis);
        assert_eq!(press.key(BOTH, VK_E, true, 3000, |_| false), Pass);
        assert_eq!(press.key(BOTH, VK_LWIN, true, 3010, |_| false), Mask);
        assert_eq!(
            press.key(BOTH, VK_LWIN, false, 3011, |k| k == VK_LWIN),
            Start
        );
    }

    #[test]
    fn switching_only_win_e_off_leaves_its_window_in_explorer() {
        let take = Take {
            trellis: false,
            ..BOTH
        };
        let mut press = Press::default();
        assert_eq!(press.key(take, VK_LWIN, true, 0, |_| false), Mask);
        let win = |k| k == VK_LWIN;
        assert_eq!(press.key(take, VK_E, true, 1, win), Explorer);
        assert_eq!(press.key(take, VK_E, false, 2, win), Pass);
        assert_eq!(press.key(take, VK_LWIN, false, 3, win), Pass);
    }
}
