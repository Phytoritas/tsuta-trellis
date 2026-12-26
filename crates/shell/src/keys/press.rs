//! A Win press belongs to Start until another key or button joins it.
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const BUTTONS: [VIRTUAL_KEY; 5] = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];
const LETTERS: [VIRTUAL_KEY; 3] = [VK_E, VK_N, VK_A];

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
    pub panels: bool,
    pub trellis: bool,
    pub folders: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Pass,
    Mask,
    Start,
    Notifications,
    QuickSettings,
    Trellis,
    Explorer,
    Eat,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Press {
    win: Option<VIRTUAL_KEY>,
    alone: bool,
    /// Releases and repeats can interleave, even after Win comes up.
    swallowed: [Option<u32>; LETTERS.len()],
}

impl Press {
    pub fn alone(&self) -> Option<VIRTUAL_KEY> {
        self.win.filter(|_| self.alone)
    }

    pub fn interrupt(&mut self) {
        self.alone = false;
    }

    pub fn pass(&mut self, key: VIRTUAL_KEY) {
        if let Some(i) = LETTERS.iter().position(|&letter| letter == key) {
            self.swallowed[i] = None;
        }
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
        if down {
            for previous in &mut self.swallowed {
                if previous.is_some_and(|last| time.wrapping_sub(last) > 1500) {
                    *previous = None;
                }
            }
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
                    && self.swallowed.iter().all(Option::is_none)
                    && !held(VK_E)
                    && !(take.panels && (held(VK_N) || held(VK_A)))
                    && !BUTTONS.into_iter().any(&held);
                return if self.alone { Mask } else { Pass };
            }
            let start = self.win == Some(key) && self.alone && !modified();
            self.win = None;
            self.interrupt();
            return if start && take.start { Start } else { Pass };
        }
        self.interrupt();
        let Some(i) = LETTERS.iter().position(|&letter| letter == key) else {
            return Pass;
        };
        if self.swallowed[i].take().is_some() {
            if down {
                self.swallowed[i] = Some(time);
            }
            return Eat;
        }
        if down
            && self.win.is_some_and(&held)
            && !held(key)
            && !(held(VK_LWIN) && held(VK_RWIN))
            && !modified()
        {
            let action = match key {
                VK_E if take.trellis => Trellis,
                VK_E if take.folders => return Explorer,
                VK_N if take.panels => Notifications,
                VK_A if take.panels => QuickSettings,
                _ => return Pass,
            };
            self.swallowed[i] = Some(time);
            return action;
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
        panels: true,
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
            panels: false,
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
                    panels: false,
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
    fn panel_shortcuts_take_only_unmodified_chords_and_match_each_release() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut press = Press::default();
            let held = |key| key == win;
            let off = Take {
                panels: false,
                ..BOTH
            };
            assert_eq!(press.key(BOTH, win, true, 0, |_| false), Mask);
            for (letter, action, time) in [(VK_A, QuickSettings, 1), (VK_N, Notifications, 5)] {
                assert_eq!(press.key(off, letter, true, time, held), Pass);
                for other in [VK_CONTROL, VK_MENU, VK_SHIFT, letter, VK_LWIN, VK_RWIN] {
                    if other != win {
                        assert_eq!(
                            press.key(BOTH, letter, true, time + 1, |k| held(k) || k == other),
                            Pass
                        );
                    }
                }
                assert_eq!(press.key(BOTH, letter, true, time + 2, held), action);
                assert_eq!(press.key(BOTH, letter, true, time + 3, held), Eat);
            }
            assert_eq!(press.key(BOTH, VK_E, true, 9, held), Trellis);
            assert_eq!(press.key(BOTH, win, false, 10, held), Pass);
            for (time, letter) in [(11, VK_N), (14, VK_E), (17, VK_A)] {
                assert_eq!(press.key(off, letter, true, time, |_| false), Eat);
                assert_eq!(press.key(off, letter, false, time + 1, |_| false), Eat);
                assert_eq!(press.key(off, letter, true, time + 2, |_| false), Pass);
            }
        }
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
