//! The input language of the window in front, and whether the Korean input method writes 한 or 영.

use crate::counts::{Woke, woke};
use crate::pump::{Ear, Listener, Pump, WM_OWN, WM_SEEN, Watch};
use crate::{Event, Sink, Trouble};
use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WAIT_TIMEOUT, WPARAM};
use windows::Win32::Globalization::{LCIDToLocaleName, MAX_LOCALE_NAME};
use windows::Win32::UI::Input::Ime::{IME_CMODE_NATIVE, ImmGetDefaultIMEWnd};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

const ASK: usize = 1;
/// The program in front handles the key first.
const ASK_AFTER: u32 = 40;
/// Someone who types sends twenty of these events a second. The thread sleeps through that and then reads all of them
/// together. A switch in the middle of a word is therefore seen a little later, and one after a pause at once.
const PAUSE: Duration = Duration::from_millis(300);
/// Messages of the input method, known to the headers of Windows but not to the crate.
const WM_IME_CONTROL: u32 = 0x283;
const IMC_GETCONVERSIONMODE: usize = 1;
const KOREAN: u16 = 0x12;
/// The keyboard hook came or went.
const LISTEN: u32 = WM_OWN;
/// The keyboard hook heard a key that can switch the input.
const SWITCHED: u32 = WM_OWN + 1;

/// The window that waits for keys, 0 for none.
static EAR: AtomicIsize = AtomicIsize::new(0);
static HOOKED: AtomicBool = AtomicBool::new(false);

/// While a window of this process is in front, Windows leaves out the keyboard hook of a process that also listens to
/// raw keys. So only one of the two is in use, and the hook passes on what matters here.
pub(crate) fn hooked(on: bool) {
    HOOKED.store(on, SeqCst);
    tell(LISTEN);
}

fn tell(message: u32) {
    let ear = EAR.load(SeqCst);
    if ear != 0 {
        let ear = Some(HWND(ear as *mut _));
        let _ = unsafe { PostMessageW(ear, message, WPARAM(0), LPARAM(0)) };
    }
}

/// What the keyboard hook heard, on its thread.
pub(crate) fn hear(code: VIRTUAL_KEY, down: bool, extended: bool) {
    thread_local! {
        static HELD: Cell<Held> = const { Cell::new(Held { shift: false, alt: false, ctrl: false }) };
    }
    let (code, right) = match code {
        VK_LSHIFT | VK_RSHIFT => (VK_SHIFT, false),
        VK_LCONTROL | VK_RCONTROL => (VK_CONTROL, extended),
        VK_LMENU | VK_RMENU => (VK_MENU, extended),
        code => (code, extended),
    };
    let mut held = HELD.get();
    if held.switches(code, down, right) {
        tell(SWITCHED);
    }
    HELD.set(held);
}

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
            Ear::Messages,
            |window| Keys::new(window, sink),
            trouble,
        )?;
        Ok(Input { _pump: pump })
    }
}

struct Keys {
    window: HWND,
    sink: Sink,
    held: Held,
    state: Option<InputState>,
    _watch: Watch,
}

impl Keys {
    fn new(window: HWND, sink: Sink) -> Result<Keys> {
        EAR.store(window.0 as isize, SeqCst);
        listen_unless_hooked(window)?;
        let front = (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND);
        let _watch = Watch::new(window, 0, &[front]);
        let keys = Keys {
            window,
            sink,
            held: Held::default(),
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

    /// Only ordinary presses start another batch. After a release the pump can
    /// wait indefinitely for real input instead of waking once more on a timeout.
    fn key(&mut self, key: &RAWKEYBOARD) -> bool {
        woke(Woke::Key);
        let is_right = u32::from(key.Flags) & RI_KEY_E0 != 0;
        if self
            .held
            .switches(VIRTUAL_KEY(key.VKey), is_down(key), is_right)
        {
            self.ask_soon();
        }
        gather_after(key)
    }

    /// Sleeps while somebody types.
    fn sleep(&mut self) {
        let others = QS_POSTMESSAGE | QS_SENDMESSAGE | QS_TIMER;
        loop {
            let time = PAUSE.as_millis() as u32;
            let waited = unsafe { MsgWaitForMultipleObjects(None, false, time, others) };
            woke(Woke::Typing);
            let mut gather = false;
            keys_waiting(|key| gather = self.key(key));
            if waited != WAIT_TIMEOUT || !gather {
                return;
            }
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
                woke(Woke::Typing);
                let key = key_of(HRAWINPUT(lparam.0 as *mut _));
                // Windows cleans up behind this message itself.
                unsafe { DefWindowProcW(window, message, wparam, lparam) };
                if key.is_some_and(|key| self.key(&key)) {
                    self.sleep();
                }
            }
            WM_SEEN => {
                woke(Woke::Window);
                self.ask_soon();
            }
            SWITCHED => {
                woke(Woke::Key);
                self.ask_soon();
            }
            LISTEN => {
                self.held = Held::default();
                let _ = listen_unless_hooked(window);
            }
            WM_TIMER => {
                woke(Woke::Timer);
                let _ = unsafe { KillTimer(Some(window), wparam.0) };
                self.ask();
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        EAR.store(0, SeqCst);
        let _ = listen(HWND::default(), RIDEV_REMOVE);
    }
}

fn listen_unless_hooked(window: HWND) -> Result<()> {
    if HOOKED.load(SeqCst) {
        // Windows answers with an error when nobody listened before.
        let _ = listen(HWND::default(), RIDEV_REMOVE);
        return Ok(());
    }
    listen(window, RIDEV_INPUTSINK)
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

/// The keys that were pressed meanwhile, without a message for each of them.
fn keys_waiting(mut read: impl FnMut(&RAWKEYBOARD)) {
    let mut room = [RAWINPUT::default(); 32];
    loop {
        let mut size = size_of_val(&room) as u32;
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let count = unsafe { GetRawInputBuffer(Some(room.as_mut_ptr()), &mut size, header) };
        if count == 0 || count == u32::MAX {
            return;
        }
        let mut place = room.as_ptr().cast::<u8>();
        for _ in 0..count {
            // Every entry is as long as it says, and the next one begins at a multiple of eight.
            let about = unsafe { place.cast::<RAWINPUT>().read_unaligned() };
            if about.header.dwType == RIM_TYPEKEYBOARD.0 {
                read(unsafe { &about.data.keyboard });
            }
            place = place.wrapping_add((about.header.dwSize as usize).next_multiple_of(8));
        }
    }
}

fn is_down(key: &RAWKEYBOARD) -> bool {
    u32::from(key.Flags) & RI_KEY_BREAK == 0
}

fn gather_after(key: &RAWKEYBOARD) -> bool {
    is_down(key) && !begins(key)
}

/// Keys that take part in a switch of the input.
fn begins(key: &RAWKEYBOARD) -> bool {
    is_down(key)
        && matches!(
            VIRTUAL_KEY(key.VKey),
            VK_HANGUL | VK_MENU | VK_SHIFT | VK_CONTROL | VK_LWIN | VK_RWIN
        )
}

/// The keys that are down and matter here.
#[derive(Clone, Copy, Default)]
struct Held {
    shift: bool,
    alt: bool,
    ctrl: bool,
}

impl Held {
    /// The key for 한/영, the right Alt key that stands in for it, Shift with the space bar, and the keys that
    /// go to another language. Those are Windows with the space bar, and Shift with Alt or Ctrl. Counted when the
    /// key comes up again.
    fn switches(&mut self, key: VIRTUAL_KEY, down: bool, is_right: bool) -> bool {
        let before = (self.shift, self.alt || self.ctrl);
        match key {
            VK_SHIFT => self.shift = down,
            VK_MENU => self.alt = down,
            VK_CONTROL => self.ctrl = down,
            _ => {}
        }
        !down
            && match key {
                VK_HANGUL | VK_LWIN | VK_RWIN => true,
                VK_MENU => is_right || before.0,
                VK_CONTROL => before.0,
                VK_SHIFT => before.1,
                VK_SPACE => before.0,
                _ => false,
            }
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
        let last = |keys: &[(VIRTUAL_KEY, u32)]| {
            let mut held = Held::default();
            keys.iter().fold(false, |_, (code, flags)| {
                held.switches(*code, flags & RI_KEY_BREAK == 0, flags & RI_KEY_E0 != 0)
            })
        };
        assert!(last(&[(VK_HANGUL, 0), (VK_HANGUL, RI_KEY_BREAK)]));
        assert!(!last(&[(VK_HANGUL, 0)]));
        assert!(last(&[(VK_MENU, RI_KEY_BREAK | RI_KEY_E0)]));
        assert!(!last(&[(VK_MENU, 0), (VK_MENU, RI_KEY_BREAK)]));
        assert!(last(&[
            (VK_SHIFT, 0),
            (VK_SPACE, 0),
            (VK_SPACE, RI_KEY_BREAK)
        ]));
        assert!(!last(&[(VK_SPACE, 0), (VK_SPACE, RI_KEY_BREAK)]));
        assert!(!last(&[(VK_SHIFT, 0), (VK_A, 0), (VK_A, RI_KEY_BREAK)]));
        assert!(last(&[
            (VK_MENU, 0),
            (VK_SHIFT, 0),
            (VK_SHIFT, RI_KEY_BREAK)
        ]));
        assert!(last(&[
            (VK_LWIN, 0),
            (VK_SPACE, 0),
            (VK_SPACE, RI_KEY_BREAK),
            (VK_LWIN, RI_KEY_BREAK)
        ]));
        assert!(begins(&key(VK_HANGUL, 0)) && !begins(&key(VK_HANGUL, RI_KEY_BREAK)));
        assert!(!begins(&key(VK_A, 0)));
    }

    #[test]
    fn a_finished_batch_sleeps_until_input_and_a_switch_does_not_wait() {
        for code in [VK_HANGUL, VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN, VK_RWIN] {
            assert!(!gather_after(&key(code, 0)));
            assert!(!gather_after(&key(code, RI_KEY_BREAK)));
        }
        assert!(gather_after(&key(VK_A, 0)));
        assert!(!gather_after(&key(VK_A, RI_KEY_BREAK)));
    }

    #[test]
    fn languages_have_their_usual_names() {
        assert_eq!(name_of(0x0412), "ko-KR");
        assert_eq!(name_of(0x0409), "en-US");
    }
}
