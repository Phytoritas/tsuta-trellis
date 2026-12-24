//! The input language of the window in front, and whether the Korean input method writes 한 or 영.

use crate::pump::{Ear, Listener, Pump, WM_SEEN, Watch};
use crate::{Event, Sink, Trouble};
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Globalization::{LCIDToLocaleName, MAX_LOCALE_NAME};
use windows::Win32::UI::Input::Ime::{IME_CMODE_NATIVE, ImmGetDefaultIMEWnd};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

const ASK: usize = 1;
/// The program in front handles the key first.
const ASK_AFTER: u32 = 40;
/// Messages of the input method, known to the headers of Windows but not to the crate.
const WM_IME_CONTROL: u32 = 0x283;
const IMC_GETCONVERSIONMODE: usize = 1;
const KOREAN: u16 = 0x12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputState {
    /// Like ko-KR or en-US.
    pub language: String,
    /// True for 한 and false for 영. None for languages without the two states, or when the program does not tell.
    pub hangul: Option<bool>,
}

pub struct Input {
    _pump: Pump<Keys>,
}

impl Input {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<Input> {
        let pump = Pump::start(
            "input",
            Ear::Broadcasts,
            |window| Keys::new(window, sink),
            trouble,
        )?;
        Ok(Input { _pump: pump })
    }
}

struct Keys {
    window: HWND,
    sink: Sink,
    shell_hook: u32,
    shift: bool,
    state: Option<InputState>,
    _watch: Watch,
}

impl Keys {
    fn new(window: HWND, sink: Sink) -> Result<Keys> {
        listen(window, RIDEV_INPUTSINK)?;
        let shell_hook = unsafe {
            RegisterShellHookWindow(window).ok()?;
            RegisterWindowMessageW(w!("SHELLHOOK"))
        };
        let front = (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND);
        let _watch = Watch::new(window, 0, &[front]);
        let keys = Keys {
            window,
            sink,
            shell_hook,
            shift: false,
            state: None,
            _watch,
        };
        keys.ask_soon();
        Ok(keys)
    }

    fn ask_soon(&self) {
        unsafe { SetTimer(Some(self.window), ASK, ASK_AFTER, None) };
    }

    fn ask(&mut self) {
        let Some(state) = now() else { return };
        if self.state.as_ref() != Some(&state) {
            self.state = Some(state.clone());
            (self.sink)(Event::Input(state));
        }
    }
}

impl Listener for Keys {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_INPUT => {
                if let Some(key) = key_of(HRAWINPUT(lparam.0 as *mut _)) {
                    if matches!(VIRTUAL_KEY(key.VKey), VK_SHIFT | VK_LSHIFT | VK_RSHIFT) {
                        self.shift = is_down(&key);
                    }
                    if switches(&key, self.shift) {
                        self.ask_soon();
                    }
                }
                // Windows cleans up behind this message itself.
                return None;
            }
            WM_SEEN => self.ask_soon(),
            WM_TIMER => {
                let _ = unsafe { KillTimer(Some(window), wparam.0) };
                self.ask();
            }
            message if message == self.shell_hook => {
                if wparam.0 as u32 == HSHELL_LANGUAGE {
                    self.ask_soon();
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        let _ = listen(HWND::default(), RIDEV_REMOVE);
        let _ = unsafe { DeregisterShellHookWindow(self.window) };
    }
}

/// Windows has no event for 한 and 영. This hears the keys after the program in front got them, so it cannot
/// slow down typing, and only the switching key is looked at.
fn listen(window: HWND, how: RAWINPUTDEVICE_FLAGS) -> Result<()> {
    let keyboard = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: how,
        hwndTarget: window,
    };
    unsafe { RegisterRawInputDevices(&[keyboard], size_of::<RAWINPUTDEVICE>() as u32) }
}

fn key_of(input: HRAWINPUT) -> Option<RAWKEYBOARD> {
    let mut about = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let place = Some((&raw mut about).cast::<c_void>());
    let read = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            place,
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    let is_key = read != u32::MAX && about.header.dwType == RIM_TYPEKEYBOARD.0;
    is_key.then_some(unsafe { about.data.keyboard })
}

fn is_down(key: &RAWKEYBOARD) -> bool {
    u32::from(key.Flags) & RI_KEY_BREAK == 0
}

/// The key for 한/영, the right Alt key that stands in for it, or Shift with the space bar. Counted when the
/// key comes up again.
fn switches(key: &RAWKEYBOARD, shift: bool) -> bool {
    let is_right = u32::from(key.Flags) & RI_KEY_E0 != 0;
    !is_down(key)
        && match VIRTUAL_KEY(key.VKey) {
            VK_HANGUL => true,
            VK_MENU => is_right,
            VK_SPACE => shift,
            _ => false,
        }
}

fn now() -> Option<InputState> {
    let mut about = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(0, &mut about) }.ok()?;
    let window = [about.hwndFocus, about.hwndActive]
        .into_iter()
        .find(|window| !window.is_invalid())?;
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(window, None)) };
    let language = (layout.0 as usize & 0xFFFF) as u16;
    let hangul = if language & 0x3FF == KOREAN {
        mode(window)
    } else {
        None
    };
    Some(InputState {
        language: name_of(language),
        hangul,
    })
}

/// Asks the input method of the program, which has a tenth of a second to answer.
fn mode(window: HWND) -> Option<bool> {
    let mut answer = 0usize;
    let how = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT;
    unsafe {
        let method = ImmGetDefaultIMEWnd(window);
        if method.is_invalid() {
            return None;
        }
        let (what, place) = (WPARAM(IMC_GETCONVERSIONMODE), Some(&raw mut answer));
        let answered =
            SendMessageTimeoutW(method, WM_IME_CONTROL, what, LPARAM(0), how, 100, place);
        (answered.0 != 0).then_some(answer as u32 & IME_CMODE_NATIVE.0 != 0)
    }
}

fn name_of(language: u16) -> String {
    let mut letters = [0u16; MAX_LOCALE_NAME as usize];
    unsafe { LCIDToLocaleName(language.into(), Some(&mut letters), 0) };
    crate::text::until_end(&letters)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: VIRTUAL_KEY, flags: u32) -> RAWKEYBOARD {
        RAWKEYBOARD {
            VKey: code.0,
            Flags: flags as u16,
            ..Default::default()
        }
    }

    #[test]
    fn only_the_switching_keys_matter() {
        assert!(switches(&key(VK_HANGUL, RI_KEY_BREAK), false));
        assert!(!switches(&key(VK_HANGUL, 0), false));
        assert!(switches(&key(VK_MENU, RI_KEY_BREAK | RI_KEY_E0), false));
        assert!(!switches(&key(VK_MENU, RI_KEY_BREAK), false));
        assert!(switches(&key(VK_SPACE, RI_KEY_BREAK), true));
        assert!(!switches(&key(VK_SPACE, RI_KEY_BREAK), false));
        assert!(!switches(&key(VK_A, RI_KEY_BREAK), true));
    }

    #[test]
    fn languages_have_their_usual_names() {
        assert_eq!(name_of(0x0412), "ko-KR");
        assert_eq!(name_of(0x0409), "en-US");
    }
}
