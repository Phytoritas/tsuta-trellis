//! The clipboard while it is open. Nobody else can use it meanwhile.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::core::{PCWSTR, Result, w};

const CF_UNICODETEXT: u32 = 13;

/// Formats with a name. Windows gives them a number at every start.
pub(super) struct Formats {
    pub png: u32,
    pub page: u32,
    pub effect: u32,
    pub(super) history: u32,
    private: [u32; 3],
}

impl Formats {
    pub fn new() -> Formats {
        let number = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        Formats {
            png: number(w!("PNG")),
            page: number(w!("HTML Format")),
            effect: number(w!("Preferred DropEffect")),
            history: number(w!("CanIncludeInClipboardHistory")),
            private: [
                number(w!("ExcludeClipboardContentFromMonitorProcessing")),
                number(w!("Clipboard Viewer Ignore")),
                number(w!("Concealed Clipboard Content")),
            ],
        }
    }

    /// Can be asked without opening the clipboard.
    pub fn is_marked_private(&self) -> bool {
        self.private
            .iter()
            .any(|format| unsafe { IsClipboardFormatAvailable(*format) }.is_ok())
    }
}

pub(super) struct Opened(());

impl Opened {
    pub fn new(window: HWND) -> Option<Opened> {
        unsafe { OpenClipboard(Some(window)) }.ok().map(Opened)
    }

    /// The program asked Windows to keep this out of any history.
    pub fn wants_no_history(&self, formats: &Formats) -> bool {
        self.bytes(formats.history, 16)
            .is_some_and(|bytes| bytes.first() == Some(&0))
    }

    /// None when the format is missing or larger than allowed.
    pub fn bytes(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        unsafe {
            IsClipboardFormatAvailable(format).ok()?;
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(memory);
            if size == 0 || size > most {
                return None;
            }
            let place = GlobalLock(memory);
            if place.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(place.cast::<u8>(), size).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    pub fn text(&self, most: usize) -> Option<String> {
        let bytes = self.bytes(CF_UNICODETEXT, most)?;
        let letters: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| u16::from_le_bytes([two[0], two[1]]))
            .collect();
        Some(crate::text::until_end(&letters))
    }

    pub fn empty(&self) -> Result<()> {
        unsafe { EmptyClipboard() }
    }

    pub fn put_text(&self, text: &str) -> Result<()> {
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.put(CF_UNICODETEXT, &bytes)
    }

    pub fn put(&self, format: u32, bytes: &[u8]) -> Result<()> {
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let place = GlobalLock(memory).cast::<u8>();
            if place.is_null() {
                let _ = GlobalFree(Some(memory));
                return Err(windows::core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), place, bytes.len());
            let _ = GlobalUnlock(memory);
            // The memory belongs to Windows once this worked.
            match SetClipboardData(format, Some(HANDLE(memory.0))) {
                Ok(_) => Ok(()),
                Err(error) => {
                    let _ = GlobalFree(Some(memory));
                    Err(error)
                }
            }
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}
