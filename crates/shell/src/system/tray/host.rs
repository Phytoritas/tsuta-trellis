//! The window shell32 looks up while our bar replaces Explorer's. It must
//! answer even while UI Automation or an appbar is waiting for Explorer.

use super::live::{Link, RAISE};
use super::trace;
use super::wire::Update;
use crate::Picture;
use crate::explorer::taskbar;
use crate::pump::{Ear, Listener, Pump};
use crate::windows::{process_of, top_windows};
use std::cell::Cell;
use std::sync::OnceLock;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ABM_GETTASKBARPOS, ABM_QUERYPOS, ABM_SETPOS, SHAllocShared, SHFreeShared, SHLockShared,
    SHUnlockShared,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Owned, PCWSTR, Result, w};

const CLASS: PCWSTR = w!("Shell_TrayWnd");

pub(crate) struct Host {
    _pump: Pump<Window>,
}

impl Host {
    pub(crate) fn start(link: Link) -> std::io::Result<Self> {
        let make = move |_| {
            let window = Window::new(link)?;
            if !cfg!(test) && std::env::var_os("TSUTA_HOME").is_none() {
                window.announce();
            }
            Ok(window)
        };
        let refused =
            |error: windows::core::Error| trace(format_args!("tray host {:?}", error.code()));
        Pump::start("tray host", Ear::Messages, make, refused).map(|pump| Self { _pump: pump })
    }
}

struct Window {
    handle: HWND,
    relay: Box<Relay>,
}

impl Window {
    fn new(link: Link) -> Result<Self> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        let instance = unsafe { GetModuleHandleW(None)? }.into();
        if !REGISTERED.get_or_init(|| {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            unsafe { RegisterClassExW(&class) != 0 }
        }) {
            return Err(windows::core::Error::from_thread());
        }
        let relay = Box::new(Relay {
            link,
            explorer: Cell::default(),
        });
        let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT;
        let handle = unsafe {
            let handle = CreateWindowExW(
                style,
                CLASS,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?;
            SetWindowLongPtrW(handle, GWLP_USERDATA, (&raw const *relay) as isize);
            let _ = ChangeWindowMessageFilterEx(handle, WM_COPYDATA, MSGFLT_ALLOW, None);
            handle
        };
        relay.link.host(handle);
        raise(handle);
        Ok(Self { handle, relay })
    }

    fn announce(&self) {
        let message = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if message == 0 || unsafe { FindWindowW(CLASS, None) }.ok() != Some(self.handle) {
            return;
        }
        // Keep the restart handlers of our strips and keyboard out of this.
        let explorer = self.relay.explorer();
        for window in top_windows() {
            if process_of(window) != std::process::id() && Some(window) != explorer {
                let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
            }
        }
    }
}

impl Listener for Window {
    fn message(&mut self, _: HWND, _: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        None
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.handle, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.handle);
        }
        self.relay.link.host(HWND::default());
    }
}

fn raise(window: HWND) {
    // Clients also use GetWindowRect on the first tray window.
    let area = taskbar()
        .and_then(|real| super::bounds(real.0 as isize))
        .unwrap_or_default();
    let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_HIDEWINDOW;
    let _ = unsafe {
        SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            area.left,
            area.top,
            area.width(),
            area.height(),
            flags,
        )
    };
}

struct Relay {
    link: Link,
    explorer: Cell<Option<(HWND, u32)>>,
}

/// Appbar requests use a 40-byte APPBARDATA on the wire. These three
/// queries return the negotiated position in a second, shared block.
#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarPacket {
    about: [u32; 10],
    request: u32,
    pad: u32,
    block: u64,
    receiver: u32,
    reserved: u32,
}

impl Relay {
    fn bar(&self, w: WPARAM, mut packet: AppBarPacket) -> Option<LRESULT> {
        if !matches!(
            packet.request,
            ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS
        ) || packet.about[0] != 40
            || packet.block == 0
            || packet.receiver != std::process::id()
        {
            return None;
        }
        let explorer = process_of(self.explorer()?);
        let source = HANDLE(packet.block as usize as *mut _);
        let receiver = packet.receiver;
        // Explorer must receive a block in its own process. Keep the caller's
        // block local and copy back only the returned edge and rectangle.
        unsafe {
            let other = SHAllocShared(Some(packet.about.as_ptr().cast()), 40, explorer);
            if other.is_invalid() {
                return None;
            }
            packet.receiver = explorer;
            packet.block = other.0 as usize as u64;
            let data = COPYDATASTRUCT {
                dwData: 0,
                cbData: size_of::<AppBarPacket>() as u32,
                lpData: (&raw mut packet).cast(),
            };
            let answer = self.forward(w, LPARAM((&raw const data) as isize));
            if answer.0 != 0 {
                let read = SHLockShared(other, explorer).cast::<u32>();
                let write = SHLockShared(source, receiver).cast::<u32>();
                if !read.is_null() && !write.is_null() && read.read() == 40 && write.read() == 40 {
                    std::ptr::copy_nonoverlapping(read.add(3), write.add(3), 5);
                }
                if !read.is_null() {
                    let _ = SHUnlockShared(read.cast());
                }
                if !write.is_null() {
                    let _ = SHUnlockShared(write.cast());
                }
            }
            let _ = SHFreeShared(other, explorer);
            Some(answer)
        }
    }

    fn explorer(&self) -> Option<HWND> {
        if let Some((window, process)) = self.explorer.get()
            && process_of(window) == process
        {
            return Some(window);
        }
        let window = taskbar()?;
        self.explorer.set(Some((window, process_of(window))));
        Some(window)
    }

    fn forward(&self, w: WPARAM, l: LPARAM) -> LRESULT {
        let Some(window) = self.explorer() else {
            return LRESULT(0);
        };
        let mut answer = 0;
        let flags = SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT | SMTO_BLOCK;
        let sent = unsafe {
            SendMessageTimeoutW(window, WM_COPYDATA, w, l, flags, 500, Some(&mut answer))
        };
        if sent.0 == 0 {
            self.explorer.set(None);
            return LRESULT(0);
        }
        LRESULT(answer as isize)
    }

    unsafe fn receive(&self, w: WPARAM, l: LPARAM) -> LRESULT {
        // The system owns these two buffers only for this synchronous call.
        let Some(copy) = (unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }) else {
            return LRESULT(0);
        };
        if copy.dwData == 0
            && copy.cbData as usize == size_of::<AppBarPacket>()
            && !copy.lpData.is_null()
        {
            let packet = unsafe { copy.lpData.cast::<AppBarPacket>().read_unaligned() };
            #[cfg(test)]
            if packet.request == ABM_GETTASKBARPOS {
                eprintln!(
                    "query for local={} large={}",
                    packet.receiver == std::process::id(),
                    packet.block >> 32 != 0
                );
            }
            if let Some(reply) = self.bar(w, packet) {
                return reply;
            }
        }
        if !matches!(copy.dwData, 1 | 3) || copy.lpData.is_null() || copy.cbData > 4096 {
            return self.forward(w, l);
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(copy.lpData.cast::<u8>(), copy.cbData as usize) };
        if copy.dwData == 3 {
            let reply = self.forward(w, l);
            return self.link.position(bytes).map(LRESULT).unwrap_or(reply);
        }
        let Some(change) = Update::read(bytes) else {
            return self.forward(w, l);
        };
        let copy = change
            .picture
            .and_then(|icon| unsafe { CopyIcon(icon).ok().map(|icon| Owned::new(icon)) });
        // A local test registration must never enter Explorer's persistent history.
        #[cfg(test)]
        let local = process_of(change.address.window.handle()) == std::process::id();
        #[cfg(not(test))]
        let local = false;
        let reply = if local {
            LRESULT(1)
        } else {
            self.forward(w, l)
        };
        // A repeated ADD can be refused by Explorer, which already knows it.
        let picture = copy.and_then(|icon| Picture::from_icon(*icon).ok());
        self.link.update(change, picture);
        reply
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_COPYDATA => {
                let relay = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Relay;
                if let Some(relay) = relay.as_ref() {
                    return relay.receive(w, l);
                }
            }
            RAISE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                raise(window);
                return LRESULT(0);
            }
            WM_CLOSE => return LRESULT(0),
            _ => {}
        }
        DefWindowProcW(window, message, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::super::TrayWish;
    use super::*;
    use crate::Rect;
    use crate::pump::Apartment;
    use windows::Win32::UI::Shell::*;

    #[test]
    #[ignore = "briefly places a second Shell_TrayWnd ahead of Explorer, without a broadcast"]
    fn local_client_sends_pictures_and_receives_its_own_callbacks() {
        let _apartment = Apartment::single();
        let _pixels = crate::monitors::TruePixels::new();
        if std::env::var_os("TSUTA_PROBE_OTHER").is_some() {
            let mut other = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                ..Default::default()
            };
            assert_ne!(unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut other) }, 0);
            assert!(!Rect::from(other.rc).is_empty());
            return;
        }
        let link = Link::default();
        let before = taskbar().unwrap();
        let client = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .unwrap();
        let callback = WM_APP + 47;
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: client,
            uID: 0x2a5c,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: callback,
            hIcon: unsafe { LoadIconW(None, IDI_INFORMATION) }.unwrap(),
            ..Default::default()
        };
        icon.szTip[..5].copy_from_slice(&[80, 114, 111, 98, 101]);
        let next = unsafe { LoadIconW(None, IDI_WARNING) }.unwrap();
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let original = unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) };
        let area_before = data.rc;
        let started = std::time::Instant::now();
        let host = Window::new(link.clone()).unwrap();
        let ours = unsafe { FindWindowW(CLASS, None) }.ok() == Some(host.handle);
        if !ours {
            drop(host);
            panic!("the temporary host did not take first place");
        }
        assert_eq!(taskbar(), Some(before));
        data.rc = RECT::default();
        let through = unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) };
        let through_area = data.rc;
        eprintln!(
            "through={through} position agrees={} host bounds agree={}",
            through_area == area_before,
            super::super::bounds(host.handle.0 as isize) == Some(area_before.into())
        );
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
        let call =
            |message, item: &NOTIFYICONDATAW| unsafe { Shell_NotifyIconW(message, item) }.as_bool();
        assert!(
            call(NIM_ADD, &icon),
            "the local registration was not received"
        );
        let mut buttons = Vec::new();
        link.merge(&mut buttons);
        let button = buttons
            .iter()
            .find(|button| button.name == "Probe")
            .unwrap();
        let id = button.id.clone();
        let first = button.picture.clone().unwrap();
        icon.uFlags = NIF_ICON;
        icon.hIcon = next;
        assert!(call(NIM_MODIFY, &icon));
        buttons.clear();
        link.merge(&mut buttons);
        let changed = buttons.iter().find(|button| button.id == id).unwrap();
        assert_ne!(&first, changed.picture.as_ref().unwrap());
        let area = Rect::new(4100, 10, 32, 32);
        link.act(&TrayWish::Places(vec![(id.clone(), area)]));
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: client,
            uID: icon.uID,
            ..Default::default()
        };
        let position = unsafe { Shell_NotifyIconGetRect(&identifier) }.map(Rect::from);
        eprintln!("position request {position:?}");
        let events = || {
            let mut messages = Vec::new();
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, Some(client), callback, callback, PM_REMOVE) }
                .as_bool()
            {
                messages.push((msg.wParam.0, msg.lParam.0 as u32));
            }
            messages
        };
        link.act(&TrayWish::Press(id.clone()));
        assert_eq!(
            events(),
            [
                (icon.uID as usize, WM_LBUTTONDOWN),
                (icon.uID as usize, WM_LBUTTONUP)
            ]
        );
        icon.uFlags = Default::default();
        icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        assert!(call(NIM_SETVERSION, &icon));
        for wish in [
            TrayWish::Hover(id.clone()),
            TrayWish::Press(id.clone()),
            TrayWish::Double(id.clone()),
            TrayWish::Menu(id.clone()),
            TrayWish::Leave(id.clone()),
        ] {
            assert!(link.act(&wish));
        }
        let got = events();
        assert!(got.iter().all(|(_, l)| l >> 16 == icon.uID));
        assert_eq!(
            got.iter().map(|(_, l)| l & 0xffff).collect::<Vec<_>>(),
            [
                WM_MOUSEMOVE,
                NIN_POPUPOPEN,
                WM_LBUTTONDOWN,
                WM_LBUTTONUP,
                NIN_SELECT,
                WM_LBUTTONDBLCLK,
                WM_LBUTTONUP,
                WM_RBUTTONDOWN,
                WM_RBUTTONUP,
                WM_CONTEXTMENU,
                NIN_POPUPCLOSE
            ]
        );
        icon.uFlags = NIF_STATE;
        icon.dwState = NIS_HIDDEN;
        icon.dwStateMask = NIS_HIDDEN;
        assert!(call(NIM_MODIFY, &icon));
        buttons.clear();
        link.merge(&mut buttons);
        assert!(buttons.iter().all(|entry| entry.id != id));
        icon.dwState = Default::default();
        assert!(call(NIM_MODIFY, &icon));
        assert!(call(NIM_DELETE, &icon));
        assert!(!link.act(&TrayWish::Press(id)));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .env("TSUTA_PROBE_OTHER","1")
            .args(["--ignored","--exact","system::tray::host::tests::local_client_sends_pictures_and_receives_its_own_callbacks"])
            .spawn().unwrap();
        let finished = loop {
            let mut msg = MSG::default();
            unsafe {
                let _ = PeekMessageW(&mut msg, Some(host.handle), 0, 0, PM_NOREMOVE);
            }
            if let Some(status) = child.try_wait().unwrap() {
                break status.success();
            }
            if started.elapsed() > std::time::Duration::from_millis(800) {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        drop(host);
        eprintln!("host lifetime {:?}", started.elapsed());
        let _ = unsafe { DestroyWindow(client) };
        assert_eq!(state, unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) });
        assert_eq!((through, through_area), (original, area_before));
        assert_eq!(position, Ok(area));
        assert!(finished);
        assert_eq!(unsafe { FindWindowW(CLASS, None) }.ok(), Some(before));
    }
}
