//! What Windows knows about Trellis, and what programs that are opened from here inherit.

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE, WIN32_ERROR};
use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{PCSTR, PCWSTR, Result, w};

/// Programs and the Run dialog of Windows find Trellis here by its name.
const PATHS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\tsuta-trellis.exe");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where the task manager notes what it switched off.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Tsuta Trellis");

/// Tells Windows where this program is now.
pub fn make_known() {
    let Some(program) = program() else { return };
    if read(PATHS, PCWSTR::null()).as_ref() != Some(&program) {
        let _ = write(PATHS, PCWSTR::null(), &program);
    }
    let start = start_line(&program);
    if read(RUN, NAME).is_some_and(|known| known != start) {
        let _ = write(RUN, NAME, &start);
    }
}

pub fn starts_with_windows() -> bool {
    let mut note = [0u8; 12];
    let mut size = note.len() as u32;
    let place = Some(note.as_mut_ptr().cast::<c_void>());
    let known = unsafe { RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, place, Some(&mut size)) };
    let switched_off = known.is_ok() && note[0] & 1 == 1;
    read(RUN, NAME).is_some() && !switched_off
}

pub fn start_with_windows(on: bool) -> Result<()> {
    let remove = |key: PCWSTR| match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => result.ok(),
    };
    remove(APPROVED)?;
    match program().filter(|_| on) {
        Some(program) => write(RUN, NAME, &start_line(&program)),
        None => remove(RUN),
    }
}

fn program() -> Option<String> {
    std::env::current_exe().ok()?.into_os_string().into_string().ok()
}

fn start_line(program: &str) -> String {
    format!("\"{program}\" --tray")
}

fn read(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut letters = vec![0u16; 1_024];
    let mut size = letters.len() as u32 * 2;
    let place = Some(letters.as_mut_ptr().cast::<c_void>());
    let known = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, place, Some(&mut size)) };
    known.is_ok().then(|| String::from_utf16_lossy(&letters[..(size as usize / 2).saturating_sub(1)]))
}

fn write(key: PCWSTR, name: PCWSTR, text: &str) -> Result<()> {
    let letters: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let (data, size) = (Some(letters.as_ptr().cast::<c_void>()), letters.len() as u32 * 2);
    let written: WIN32_ERROR = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, data, size) };
    written.ok()
}

/// Whoever started Trellis may have handed over an environment of its own, and a window that lives for days
/// misses what was installed meanwhile. Programs opened from here get what Windows itself would give them.
pub fn renew_environment() {
    let Some(fresh) = environment() else { return };
    let is_known = |name: &OsString| fresh.iter().any(|(known, _)| known.eq_ignore_ascii_case(name));
    let own = |name: &OsString| name.to_string_lossy().starts_with("TRELLIS_");
    let stale = std::env::vars_os().map(|(name, _)| name);
    let stale: Vec<_> = stale.filter(|name| !name.to_string_lossy().contains('=') && !is_known(name) && !own(name)).collect();
    // Windows guards the environment itself, so other threads may read it meanwhile.
    unsafe {
        stale.iter().for_each(|name| std::env::remove_var(name));
        fresh.iter().for_each(|(name, value)| std::env::set_var(name, value));
    }
}

/// The variables of the system and of the user, as they are now.
fn environment() -> Option<Vec<(OsString, OsString)>> {
    let mut found = Vec::new();
    unsafe {
        let (mut token, mut block) = (HANDLE::default(), std::ptr::null_mut());
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut token).ok()?;
        let made = CreateEnvironmentBlock(&mut block, Some(token), false);
        let _ = CloseHandle(token);
        made.ok()?;
        let mut line = block.cast::<u16>().cast_const();
        while *line != 0 {
            let length = (0..).take_while(|index| *line.add(*index) != 0).count();
            let letters = std::slice::from_raw_parts(line, length);
            // A name may begin with the sign that ends it.
            if let Some(end) = letters.iter().skip(1).position(|letter| *letter == u16::from(b'=')).filter(|_| letters[0] != 61) {
                found.push((OsString::from_wide(&letters[..=end]), OsString::from_wide(&letters[end + 2..])));
            }
            line = line.add(length + 1);
        }
        let _ = DestroyEnvironmentBlock(block);
    }
    (!found.is_empty()).then_some(found)
}

/// Menus that Windows draws follow the look of the window. Windows has no public name for this, so nothing
/// happens when it is missing.
pub fn darken_menus(dark: bool) {
    const SET_MODE: usize = 135;
    const FLUSH: usize = 136;
    let mode = if dark { 2 } else { 3 };
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return;
        };
        let find = |number: usize| GetProcAddress(library, PCSTR(std::ptr::without_provenance(number)));
        if let (Some(set_mode), Some(flush)) = (find(SET_MODE), find(FLUSH)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set_mode(mode);
            flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_tells_the_usual_variables() {
        let fresh = environment().unwrap();
        let value = |name: &str| fresh.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value);
        assert_eq!(value("SystemRoot"), std::env::var_os("SystemRoot").as_ref());
        assert!(value("Path").is_some_and(|path| path.to_string_lossy().contains(';')));
        assert!(value("USERPROFILE").is_some());
    }
}
