//! This thread has no other work. In particular it never waits for Explorer or Trellis.
use super::press::{Act, Press, Take};
use crate::pump::{Ear, Listener, Pump, WM_OWN, WM_SEEN, Watch};
use crate::{Event, Sink, WindowId};
use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

const MASK: u32 = WM_OWN;
const START: u32 = WM_OWN + 1;
const TRELLIS: u32 = WM_OWN + 2;
const EXPLORER: u32 = WM_OWN + 3;
const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);
const ACTIVATE: i32 = 1;

#[derive(Clone, Copy)]
struct State {
    window: HWND,
    take: Take,
    press: Press,
}
thread_local! {
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
}

unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && let Some(mut state) = STATE.get()
    {
        let event = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        let key = VIRTUAL_KEY(event.vkCode as u16);
        if !event.flags.contains(LLKHF_INJECTED) {
            let down = !event.flags.contains(LLKHF_UP);
            let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) < 0 };
            let act = state.press.key(state.take, key, down, event.time, held);
            STATE.set(Some(state));
            let post = |message| unsafe {
                PostMessageW(Some(state.window), message, WPARAM(0), LPARAM(0)).is_ok()
            };
            match act {
                Act::Mask => {
                    post(MASK);
                }
                Act::Start => {
                    post(START);
                }
                Act::Explorer => {
                    post(EXPLORER);
                }
                Act::Trellis if post(TRELLIS) => return LRESULT(1),
                Act::Trellis => {
                    state.press = Press::default();
                    STATE.set(Some(state));
                }
                Act::Eat => return LRESULT(1),
                Act::Pass => {}
            }
        } else if key != UNUSED {
            state.press.interrupt();
            STATE.set(Some(state));
        }
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(
            w.0 as u32,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_LBUTTONUP
                | WM_RBUTTONUP
                | WM_MBUTTONUP
                | WM_XBUTTONUP
        )
        && let Some(mut state) = STATE.get()
    {
        state.press.interrupt();
        STATE.set(Some(state));
    }
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Windows sees a chord even when the user lets go of Win alone.
fn mask() -> bool {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: UNUSED,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let keys = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    let count = unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
    if count == 1 {
        unsafe { SendInput(&keys[1..], size_of::<INPUT>() as i32) };
    }
    count != 0
}

pub(super) struct Hook {
    window: HWND,
    target: WindowId,
    take: Take,
    hooks: Vec<HHOOK>,
    masked: bool,
    waiting: Option<u32>,
    _desktop: Watch,
    sink: Sink,
}

impl Hook {
    pub fn start(take: Take, target: WindowId, sink: Sink) -> std::io::Result<Pump<Self>> {
        let told = sink.clone();
        let make = move |window| {
            let change = EVENT_SYSTEM_DESKTOPSWITCH;
            let mut hook = Hook {
                window,
                target,
                take,
                hooks: Vec::new(),
                masked: false,
                waiting: None,
                sink,
                _desktop: Watch::new(window, 0, &[(change, change)]),
            };
            let _ = unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) };
            hook.renew(take);
            Ok(hook)
        };
        Pump::start("Win key", Ear::Broadcasts, make, move |error| {
            told(Event::Refused {
                service: crate::Service::Keys,
                error,
            });
        })
    }

    fn stop(&mut self) {
        STATE.set(None);
        self.masked = false;
        self.cancel();
        for hook in self.hooks.drain(..) {
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
    }

    fn listen(&mut self) -> Result<()> {
        self.stop();
        unsafe {
            let own = Some(GetModuleHandleW(None)?.into());
            if self.take.start {
                self.hooks
                    .push(SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), own, 0)?);
            }
            self.hooks
                .push(SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), own, 0)?);
        }
        STATE.set(Some(State {
            window: self.window,
            take: self.take,
            press: Press::default(),
        }));
        Ok(())
    }

    pub fn renew(&mut self, take: Take) {
        self.take = take;
        if let Err(error) = self.listen() {
            self.stop();
            (self.sink)(Event::Refused {
                service: crate::Service::Keys,
                error,
            });
        }
    }

    fn cancel(&mut self) -> Option<u32> {
        let action = self.waiting.take()?;
        unsafe {
            let _ = UnregisterHotKey(Some(self.window), ACTIVATE);
            let _ = KillTimer(Some(self.window), ACTIVATE as usize);
        }
        Some(action)
    }

    /// A registered shortcut makes this process the recipient of the input. The hook alone does not.
    /// Only borrow the unused key for the duration of this press.
    fn activate(&mut self, action: u32) {
        self.deliver();
        let win = unsafe {
            GetAsyncKeyState(VK_LWIN.0.into()) < 0 || GetAsyncKeyState(VK_RWIN.0.into()) < 0
        };
        let modifiers = if win {
            MOD_WIN
        } else {
            HOT_KEY_MODIFIERS::default()
        };
        self.waiting = Some(action);
        let registered =
            unsafe { RegisterHotKey(Some(self.window), ACTIVATE, modifiers, UNUSED.0.into()) }
                .is_ok();
        if registered
            && mask()
            && unsafe { SetTimer(Some(self.window), ACTIVATE as usize, 80, None) } != 0
        {
            return;
        }
        if !registered && action == TRELLIS && !self.masked {
            mask();
        }
        self.deliver();
    }

    fn deliver(&mut self) {
        match self.cancel() {
            Some(START) => (self.sink)(Event::Start),
            Some(TRELLIS) => {
                let _ = unsafe {
                    PostMessageW(
                        Some(self.target.handle()),
                        super::OPEN,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
            _ => {}
        }
    }
}

impl Listener for Hook {
    fn message(&mut self, _: HWND, message: u32, w: WPARAM, _: LPARAM) -> Option<LRESULT> {
        match message {
            MASK if self.take.start => self.masked = mask(),
            START if std::mem::take(&mut self.masked) => self.activate(START),
            EXPLORER => {
                let _ = unsafe {
                    PostMessageW(
                        Some(self.target.handle()),
                        super::LEAVE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
            TRELLIS if self.take.trellis => {
                self.activate(TRELLIS);
                self.masked = false;
            }
            WM_HOTKEY | WM_TIMER if w.0 == ACTIVATE as usize => self.deliver(),
            // Also replace a hook Windows silently removed after a timeout.
            WM_WTSSESSION_CHANGE | WM_SEEN => self.renew(self.take),
            WM_POWERBROADCAST
                if matches!(w.0 as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) =>
            {
                self.renew(self.take)
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        self.stop();
        let _ = unsafe { WTSUnRegisterSessionNotification(self.window) };
    }
}
