//! Small helpers for the letters of Windows.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::PWSTR;

/// Reads letters up to the end mark.
pub(crate) fn until_end(letters: &[u16]) -> String {
    let end = letters
        .iter()
        .position(|letter| *letter == 0)
        .unwrap_or(letters.len());
    String::from_utf16_lossy(&letters[..end])
}

/// Letters with an end mark, for functions of Windows.
pub(crate) fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Reads letters that Windows allocated and gives them back.
pub(crate) fn taken(letters: PWSTR) -> Option<String> {
    if letters.is_null() {
        return None;
    }
    unsafe {
        let text = letters.to_string().ok();
        CoTaskMemFree(Some(letters.0.cast()));
        text
    }
}

/// The same for the older functions that allocate in another way.
pub(crate) fn taken_local(letters: PWSTR) -> Option<String> {
    if letters.is_null() {
        return None;
    }
    unsafe {
        let text = letters.to_string().ok();
        LocalFree(Some(HLOCAL(letters.0.cast())));
        text
    }
}
