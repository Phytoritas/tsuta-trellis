//! Only the relay owns the taskbar window. The UIA worker takes a snapshot of
//! its clients and fills in the buttons of programs that did not register again.

use super::wire::{self, Address, Update};
use super::{TrayIcon, TrayWish, snapshots};
use crate::pump::{WM_OWN, lock};
use crate::windows::{Process, process_of};
use crate::{Picture, Rect, WindowId};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub(super) const CHANGED: u32 = WM_OWN + 3;
pub(super) const RAISE: u32 = WM_OWN + 4;

#[derive(Clone, Default)]
pub(crate) struct Link(Arc<Mutex<Book>>);

#[derive(Default)]
struct Book {
    listener: WindowId,
    host: WindowId,
    queued: bool,
    structure: bool,
    reading: bool,
    next: u64,
    clients: Vec<Client>,
    places: Vec<(String, Rect)>,
}

impl Book {
    fn changed(&mut self, structure: bool) {
        self.structure |= structure;
        if !self.queued && self.listener.0 != 0 {
            self.queued = unsafe {
                PostMessageW(Some(self.listener.handle()), CHANGED, WPARAM(0), LPARAM(0))
            }
            .is_ok();
        }
    }
}

#[derive(Clone)]
struct Client {
    id: String,
    key: Option<String>,
    recipient: Recipient,
    hidden: bool,
    tip: String,
    picture: Option<Picture>,
    plain: bool,
}

#[derive(Clone, Copy)]
struct Recipient {
    address: Address,
    process: u32,
    message: u32,
    version: u32,
}

impl Recipient {
    fn exists(self) -> bool {
        self.process != 0 && process_of(self.address.window.handle()) == self.process
    }

    fn ready(self) -> bool {
        (WM_USER..=0xffff).contains(&self.message)
    }

    fn send(self, wish: &TrayWish) -> bool {
        if !self.ready() || !self.exists() {
            return false;
        }
        let mut point = POINT::default();
        let _ = unsafe { GetCursorPos(&mut point) };
        let events = events(wish, self.version);
        if matches!(
            wish,
            TrayWish::Press(_) | TrayWish::Double(_) | TrayWish::Menu(_)
        ) {
            let _ = unsafe { AllowSetForegroundWindow(self.process) };
        }
        for &event in events {
            let (w, l) = wire::callback(self.address.uid, self.version, event, point.x, point.y);
            if unsafe {
                PostMessageW(
                    Some(self.address.window.handle()),
                    self.message,
                    WPARAM(w),
                    LPARAM(l),
                )
            }
            .is_err()
            {
                return false;
            }
        }
        true
    }
}

fn events(wish: &TrayWish, version: u32) -> &'static [u32] {
    let modern = version >= NOTIFYICON_VERSION_4;
    match wish {
        TrayWish::Press(_) if modern => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        TrayWish::Press(_) => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
        TrayWish::Double(_) => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        TrayWish::Menu(_) if modern => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        TrayWish::Menu(_) => &[WM_RBUTTONDOWN, WM_RBUTTONUP],
        TrayWish::Hover(_) if modern => &[WM_MOUSEMOVE, NIN_POPUPOPEN],
        TrayWish::Hover(_) => &[WM_MOUSEMOVE],
        TrayWish::Leave(_) if modern => &[NIN_POPUPCLOSE],
        _ => &[],
    }
}

impl Link {
    pub(super) fn listen(&self, window: HWND) {
        let mut book = lock(&self.0);
        book.listener = window.into();
        book.queued = false;
    }

    pub(super) fn host(&self, window: HWND) {
        let mut book = lock(&self.0);
        book.host = window.into();
        if window.is_invalid() {
            book.clients.clear();
            book.changed(true);
        }
    }

    pub(crate) fn check_order(&self) {
        let host = lock(&self.0).host;
        if host.0 != 0
            && unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok() != Some(host.handle())
        {
            let _ = unsafe { PostMessageW(Some(host.handle()), RAISE, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Position requests made by the UIA worker must still see Explorer's buttons.
    pub(super) fn during_read(&self, read: impl FnOnce()) {
        lock(&self.0).reading = true;
        read();
        lock(&self.0).reading = false;
    }

    pub(super) fn position(&self, bytes: &[u8]) -> Option<isize> {
        let (address, side) = Address::corner(bytes)?;
        let book = lock(&self.0);
        if book.reading {
            return None;
        }
        let client = book
            .clients
            .iter()
            .find(|c| !c.hidden && c.recipient.address.same(&address))?;
        let (_, area) = book.places.iter().find(|(id, _)| *id == client.id)?;
        wire::position(*area, side)
    }

    pub(super) fn act(&self, wish: &TrayWish) -> bool {
        let id = match wish {
            TrayWish::Press(id)
            | TrayWish::Double(id)
            | TrayWish::Menu(id)
            | TrayWish::Hover(id)
            | TrayWish::Leave(id) => id,
            TrayWish::Places(areas) => {
                lock(&self.0).places.clone_from(areas);
                return true;
            }
            _ => return false,
        };
        let recipient = lock(&self.0)
            .clients
            .iter()
            .find(|c| c.id == *id && !c.hidden)
            .map(|c| c.recipient);
        if let Some(recipient) = recipient {
            recipient.send(wish);
            return true;
        }
        matches!(wish, TrayWish::Hover(_) | TrayWish::Leave(_))
    }

    pub(super) fn update(&self, update: Update, picture: Option<Picture>) {
        let address = update.address;
        let mut book = lock(&self.0);
        let index = book
            .clients
            .iter()
            .position(|c| c.recipient.address.same(&address));
        if update.message == NIM_DELETE {
            if let Some(index) = index {
                book.clients.remove(index);
                book.changed(true);
            }
            return;
        }
        let mut structure = index.is_none();
        let client = if let Some(index) = index {
            &mut book.clients[index]
        } else {
            let process = process_of(address.window.handle());
            if process == 0 || update.message == NIM_SETVERSION {
                return;
            }
            let key = key(address, process);
            book.next += 1;
            let id = format!("live-{}", book.next);
            book.clients.push(Client {
                id,
                key,
                recipient: Recipient {
                    address,
                    process,
                    message: 0,
                    version: 0,
                },
                hidden: false,
                tip: String::new(),
                picture: None,
                plain: false,
            });
            book.clients.last_mut().unwrap()
        };
        if update.message == NIM_ADD {
            client.recipient.address = address;
            client.recipient.process = process_of(address.window.handle());
            client.recipient.version = 0;
            client.hidden = false;
            structure = true;
        }
        if let Some(version) = update.version {
            if version <= NOTIFYICON_VERSION_4 {
                client.recipient.version = version;
            }
            return;
        }
        if update.modern && structure {
            client.recipient.version = NOTIFYICON_VERSION_4;
        }
        if let Some(message) = update.callback {
            client.recipient.message = message;
        }
        if let Some(hidden) = update.hidden {
            structure |= hidden != client.hidden;
            client.hidden = hidden;
        }
        if let Some(tip) = update.tip {
            client.tip = tip;
        }
        if let Some(picture) = picture
            && let Some(plain) = snapshots::plain(&picture)
        {
            client.plain = plain;
            client.picture = Some(picture);
        }
        book.changed(structure);
    }

    pub(super) fn changed(&self) -> bool {
        let mut book = lock(&self.0);
        book.queued = false;
        std::mem::take(&mut book.structure)
    }

    pub(super) fn merge(&self, icons: &mut Vec<TrayIcon>) {
        let clients = {
            let mut book = lock(&self.0);
            book.clients.retain(|c| c.recipient.exists());
            book.clients.clone()
        };
        merge(icons, clients);
    }
}

fn key(address: Address, process: u32) -> Option<String> {
    if let Some(guid) = address.guid {
        return Some(format!("guid:{guid:?}"));
    }
    let file = Process::open(process)?.path()?;
    Some(format!("{}:{}", address.uid, file.to_str()?.to_lowercase()))
}

fn merge(icons: &mut Vec<TrayIcon>, clients: Vec<Client>) {
    let mut additional = Vec::new();
    for client in clients {
        let found = icons
            .iter()
            .position(|i| client.key.is_some() && i.key == client.key)
            .or_else(|| {
                let mut by_name = icons.iter().enumerate().filter(|(_, i)| {
                    !client.tip.is_empty()
                        && (client.key.is_none() || i.key.is_none())
                        && client.tip == i.name
                });
                let (index, _) = by_name.next()?;
                by_name.next().is_none().then_some(index)
            });
        if client.hidden {
            if let Some(index) = found {
                icons.remove(index);
            }
            continue;
        }
        let icon = if let Some(index) = found {
            &mut icons[index]
        } else {
            if !client.recipient.ready() || client.picture.is_none() && client.tip.is_empty() {
                continue;
            }
            additional.push(TrayIcon {
                id: client.id.clone(),
                key: None,
                name: String::new(),
                promoted: false,
                picture: None,
                plain: false,
            });
            additional.last_mut().unwrap()
        };
        if client.recipient.ready() {
            icon.id = client.id;
        }
        if icon.key.is_none() {
            icon.key = client.key;
        }
        if !client.tip.is_empty() {
            icon.name = client.tip;
        }
        if client.picture.is_some() {
            icon.picture = client.picture;
            icon.plain = client.plain;
        }
    }
    icons.extend(additional);
}
