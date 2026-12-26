//! Programs that animate their icon send it dozens of times a second. Only the last picture
//! counts, so both our bar and Explorer hear of it a few times a second.

use super::super::wire::{Address, Update};
use super::{ICON_TIMEOUT, Relay};
use crate::Picture;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Owned;

const ROUND: u32 = 250;
/// Nobody sees the icons behind the arrow, so they may wait longer.
pub(super) const ROUNDS_BEHIND_ARROW: u32 = 4;
/// Where the message has the handle of its icon.
const ICON: std::ops::Range<usize> = 28..32;

#[derive(Default)]
pub(super) struct Lates {
    list: RefCell<Vec<Late>>,
    /// How often the timer went off, None while it is not needed.
    round: Cell<Option<u32>>,
}

struct Late {
    sender: WPARAM,
    address: Address,
    flags: NOTIFY_ICON_DATA_FLAGS,
    bytes: Vec<u8>,
    /// The program may destroy its own one as soon as it has an answer.
    icon: Owned<HICON>,
}

impl Relay {
    /// Keeps a change for the next round. Everything else that is said about the same icon stays in order.
    pub(super) fn put_off(&self, sender: WPARAM, change: &Update, bytes: &[u8]) -> bool {
        let before = {
            let mut list = self.late.list.borrow_mut();
            let index = list
                .iter()
                .position(|late| late.address.same(&change.address));
            index.map(|index| list.swap_remove(index))
        };
        if let Some(before) = before {
            let replaced = match change.message {
                NIM_ADD | NIM_DELETE => true,
                NIM_MODIFY => change.flags.contains(before.flags),
                _ => false,
            };
            if !replaced {
                self.deliver(before);
            }
        }
        let simple = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID | NIF_SHOWTIP;
        if self.late.round.get().is_none()
            || change.message != NIM_MODIFY
            || !simple.contains(change.flags)
            || bytes.len() < ICON.end
            || !self.link.knows(&change.address)
        {
            return false;
        }
        let Some(Ok(icon)) = change.picture.map(|icon| unsafe { CopyIcon(icon) }) else {
            return false;
        };
        self.late.list.borrow_mut().push(Late {
            sender,
            address: change.address,
            flags: change.flags,
            bytes: bytes.to_vec(),
            icon: unsafe { Owned::new(icon) },
        });
        true
    }

    /// After a picture the next ones wait for a round.
    pub(super) fn begin_round(&self, window: HWND) {
        if self.late.round.get().is_none() && unsafe { SetTimer(Some(window), 1, ROUND, None) } != 0
        {
            self.late.round.set(Some(0));
        }
    }

    pub(super) fn next_round(&self, window: HWND) {
        let round = self.late.round.get().unwrap_or_default().wrapping_add(1);
        let all = round.is_multiple_of(ROUNDS_BEHIND_ARROW);
        let due: Vec<_> = {
            let mut list = self.late.list.borrow_mut();
            if list.is_empty() {
                let _ = unsafe { KillTimer(Some(window), 1) };
                self.late.round.set(None);
                return;
            }
            let due = |late: &mut Late| all || self.link.shows(&late.address);
            list.extract_if(.., due).collect()
        };
        self.late.round.set(Some(round));
        due.into_iter().for_each(|late| self.deliver(late));
    }

    /// Explorer has to know the last pictures when it shows its own taskbar again.
    pub(super) fn deliver_all(&self) {
        let all = self.late.list.take();
        all.into_iter().for_each(|late| self.deliver(late));
    }

    fn deliver(&self, mut late: Late) {
        // Icons belong to the session, so Explorer can copy this one as well.
        late.bytes[ICON].copy_from_slice(&(late.icon.0 as usize as u32).to_le_bytes());
        let data = COPYDATASTRUCT {
            dwData: 1,
            cbData: late.bytes.len() as u32,
            lpData: late.bytes.as_mut_ptr().cast(),
        };
        if !super::is_local(&late.address) {
            self.send(
                late.sender,
                LPARAM((&raw const data) as isize),
                ICON_TIMEOUT,
            );
        }
        if let Some(change) = Update::read(&late.bytes) {
            let picture = Picture::from_icon(*late.icon).ok();
            self.link.update(change, picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::wire::MAGIC;
    use super::*;
    use crate::pump::Apartment;
    use windows::core::{PCWSTR, w};

    /// Only the fields up to the first letter of the description.
    fn message(
        window: HWND,
        kind: NOTIFY_ICON_MESSAGE,
        icon: Option<PCWSTR>,
        tip: char,
    ) -> Vec<u8> {
        let icon = icon.map(|name| unsafe { LoadIconW(None, name) }.unwrap());
        let flags = NIF_MESSAGE
            | if icon.is_some() {
                NIF_ICON
            } else {
                Default::default()
            }
            | if tip == ' ' {
                Default::default()
            } else {
                NIF_TIP
            };
        let handle = |handle: *mut std::ffi::c_void| handle as usize as u32;
        let icon = icon.map_or(0, |icon| handle(icon.0));
        let fields = [
            MAGIC,
            kind.0,
            152,
            handle(window.0),
            7,
            flags.0,
            WM_APP + 9,
            icon,
            tip as u32,
        ];
        let mut bytes: Vec<u8> = fields.into_iter().flat_map(u32::to_le_bytes).collect();
        bytes.resize(160, 0);
        bytes
    }

    #[test]
    fn a_burst_of_pictures_arrives_as_its_last_one_without_losing_a_word() {
        let _apartment = Apartment::single();
        let window = unsafe {
            let (style, class) = (WS_EX_TOOLWINDOW, w!("STATIC"));
            CreateWindowExW(
                style,
                class,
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
        let relay = Relay::default();
        let tell = |kind, icon, tip| {
            let mut bytes = message(window, kind, icon, tip);
            let data = COPYDATASTRUCT {
                dwData: 1,
                cbData: bytes.len() as u32,
                lpData: bytes.as_mut_ptr().cast(),
            };
            unsafe { relay.receive(window, WPARAM(0), LPARAM((&raw const data) as isize)) }
        };
        let shown = || {
            let mut icons = Vec::new();
            relay.link.merge(&mut icons);
            icons.pop().map(|icon| (icon.name, icon.picture.unwrap()))
        };
        let waiting = || relay.late.list.borrow().len();
        assert_eq!(tell(NIM_ADD, Some(IDI_INFORMATION), 'A').0, 1);
        let first = shown().unwrap();
        assert_eq!(first.0, "A");
        for icon in [IDI_WARNING, IDI_ERROR, IDI_WARNING] {
            assert_eq!(tell(NIM_MODIFY, Some(icon), 'B').0, 1);
        }
        assert_eq!((shown().unwrap(), waiting()), (first.clone(), 1));
        // A picture without words must not swallow the words that came before it.
        tell(NIM_MODIFY, Some(IDI_ERROR), ' ');
        let second = shown().unwrap();
        assert_eq!((second.0.as_str(), waiting()), ("B", 1));
        assert_ne!(second.1, first.1);
        (0..ROUNDS_BEHIND_ARROW).for_each(|_| relay.next_round(window));
        let third = shown().unwrap();
        assert!(waiting() == 0 && third.0 == "B" && third.1 != second.1);
        // One quiet round, and the next picture is shown at once again.
        relay.next_round(window);
        tell(NIM_MODIFY, Some(IDI_INFORMATION), 'C');
        assert_eq!(shown().unwrap(), ("C".to_owned(), first.1));
        tell(NIM_MODIFY, Some(IDI_ERROR), 'D');
        assert_eq!(tell(NIM_DELETE, None, ' ').0, 1);
        assert_eq!((shown(), waiting()), (None, 0));
        let _ = unsafe { DestroyWindow(window) };
    }
}
