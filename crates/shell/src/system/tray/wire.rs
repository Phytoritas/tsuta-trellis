//! Shell32 serializes the same fields for 32-bit and 64-bit senders.
//! Read only the declared fields. Clients may still use an older structure.

use crate::{Rect, WindowId};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::GUID;

const MAGIC: u32 = 0x3475_3423;

fn word(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn guid(bytes: &[u8]) -> Option<GUID> {
    let fields = bytes.get(..16)?;
    let id = GUID::from_values(
        word(fields, 0)?,
        u16::from_le_bytes(fields[4..6].try_into().ok()?),
        u16::from_le_bytes(fields[6..8].try_into().ok()?),
        fields[8..].try_into().ok()?,
    );
    (id != GUID::zeroed()).then_some(id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Address {
    pub window: WindowId,
    pub uid: u32,
    pub guid: Option<GUID>,
}

impl Address {
    pub fn same(&self, other: &Self) -> bool {
        match (self.guid, other.guid) {
            (Some(a), Some(b)) => a == b,
            _ => self.window.0 != 0 && self.window == other.window && self.uid == other.uid,
        }
    }

    /// The icon identifier can have four padding bytes before the handle.
    pub fn corner(bytes: &[u8]) -> Option<(Self, u32)> {
        if word(bytes, 0)? != MAGIC {
            return None;
        }
        let side = word(bytes, 4)?;
        let offset = match word(bytes, 8)? {
            32 => 16,
            28 => 12,
            _ => return None,
        };
        let window = WindowId(word(bytes, offset)? as i32 as isize);
        let uid = word(bytes, offset + 4)?;
        let guid = guid(bytes.get(offset + 8..offset + 24)?);
        Some((Self { window, uid, guid }, side))
    }
}

#[derive(Default)]
pub(super) struct Update {
    pub message: NOTIFY_ICON_MESSAGE,
    pub address: Address,
    pub callback: Option<u32>,
    pub picture: Option<HICON>,
    pub tip: Option<String>,
    pub hidden: Option<bool>,
    pub version: Option<u32>,
    pub modern: bool,
}

impl Update {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if word(bytes, 0)? != MAGIC {
            return None;
        }
        let message = NOTIFY_ICON_MESSAGE(word(bytes, 4)?);
        if !matches!(message, NIM_ADD | NIM_MODIFY | NIM_DELETE | NIM_SETVERSION) {
            return None;
        }
        let data = bytes.get(8..)?;
        let size = word(data, 0)? as usize;
        let data = &data[..size.min(data.len())];
        let window = WindowId(word(data, 4)? as i32 as isize);
        let uid = word(data, 8)?;
        let flags = NOTIFY_ICON_DATA_FLAGS(word(data, 12)?);
        let guid = if flags.contains(NIF_GUID) {
            guid(data.get(936..)?)
        } else {
            None
        };
        let address = Address { window, uid, guid };
        let mut change = Self {
            message,
            address,
            ..Default::default()
        };
        if message == NIM_SETVERSION {
            change.version = Some(word(data, 800)?);
        } else if message != NIM_DELETE {
            // A program may restore an existing version 4 icon with MODIFY alone.
            change.modern = flags.contains(NIF_SHOWTIP)
                || (!flags.contains(NIF_INFO) && word(data, 800) == Some(NOTIFYICON_VERSION_4));
            if flags.contains(NIF_MESSAGE) {
                change.callback = Some(word(data, 16)?);
            }
            if flags.contains(NIF_ICON) {
                change.picture = Some(HICON(word(data, 20)? as i32 as isize as *mut _));
            }
            if flags.contains(NIF_TIP) {
                let chars: Vec<_> = data
                    .get(24..data.len().min(280))?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_le_bytes)
                    .take_while(|&c| c != 0)
                    .collect();
                change.tip = Some(String::from_utf16_lossy(&chars));
            }
            if flags.contains(NIF_STATE) && word(data, 284)? & NIS_HIDDEN.0 != 0 {
                change.hidden = Some(word(data, 280)? & NIS_HIDDEN.0 != 0);
            }
        }
        Some(change)
    }
}

pub(super) fn pack(left: i32, top: i32) -> usize {
    usize::from(left as u16) | (usize::from(top as u16) << 16)
}

pub(super) fn position(area: Rect, corner: u32) -> Option<isize> {
    match corner {
        1 => Some(pack(area.left, area.top) as isize),
        // Shell32 adds these lengths to the origin returned by request 1.
        2 => Some(pack(area.width(), area.height()) as isize),
        _ => None,
    }
}

pub(super) fn callback(uid: u32, version: u32, event: u32, x: i32, y: i32) -> (usize, isize) {
    if version >= NOTIFYICON_VERSION_4 {
        (pack(x, y), pack(event as i32, uid as i32) as isize)
    } else {
        (uid as usize, event as isize)
    }
}
