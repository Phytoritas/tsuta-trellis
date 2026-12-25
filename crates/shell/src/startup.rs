//! Whether Windows starts a program together with the desktop, and where Windows finds it by its name. Only for
//! the user, so nobody has to be an administrator.

use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, Result};

const USUAL: &str = r"Software\Microsoft\Windows\CurrentVersion";
const RUN: &str = "Run";
/// Where the task manager notes what it switched off.
const APPROVED: &str = r"Explorer\StartupApproved\Run";

pub struct Startup {
    /// Below the part of the registry that belongs to the user.
    key: String,
    /// The name in the list of the task manager.
    name: HSTRING,
    program: PathBuf,
}

impl Startup {
    /// For the program that runs now.
    pub fn of_this(name: &str) -> Option<Startup> {
        let program = std::env::current_exe().ok()?;
        Some(Startup {
            key: USUAL.to_owned(),
            name: name.into(),
            program,
        })
    }

    pub fn is_on(&self) -> bool {
        let mut note = [0u8; 12];
        let mut size = note.len() as u32;
        let place = Some(note.as_mut_ptr().cast::<c_void>());
        let key = self.at(APPROVED);
        let known = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &key,
                &self.name,
                RRF_RT_REG_BINARY,
                None,
                place,
                Some(&mut size),
            )
        };
        let switched_off = known.is_ok() && note[0] & 1 == 1;
        read(&self.at(RUN), &self.name).is_some() && !switched_off
    }

    pub fn set(&self, on: bool) -> Result<()> {
        remove(&self.at(APPROVED), &self.name)?;
        if on {
            write(&self.at(RUN), &self.name, &self.line())
        } else {
            remove(&self.at(RUN), &self.name)
        }
    }

    /// Tells Windows where the program is now, also when it was moved.
    pub fn make_known(&self) {
        let Some(program) = self.program.to_str() else {
            return;
        };
        let paths = self.paths();
        if read(&paths, &HSTRING::new()).as_deref() != Some(program) {
            let _ = write(&paths, &HSTRING::new(), program);
        }
        if read(&self.at(RUN), &self.name).is_some_and(|known| known != self.line()) {
            let _ = write(&self.at(RUN), &self.name, &self.line());
        }
    }

    /// Takes everything away again that points to this program.
    pub fn forget(&self) -> Result<()> {
        if read(&self.at(RUN), &self.name).is_some_and(|known| known == self.line()) {
            self.set(false)?;
        }
        if read(&self.paths(), &HSTRING::new()).as_deref() == self.program.to_str() {
            let gone = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &self.paths()) };
            return missing_is_fine(gone);
        }
        Ok(())
    }

    fn line(&self) -> String {
        format!("\"{}\"", self.program.display())
    }

    fn at(&self, part: &str) -> HSTRING {
        format!(r"{}\{part}", self.key).into()
    }

    fn paths(&self) -> HSTRING {
        let file = self
            .program
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        self.at(&format!(r"App Paths\{file}"))
    }
}

fn read(key: &HSTRING, name: &HSTRING) -> Option<String> {
    let mut letters = vec![0u16; 1_024];
    let mut size = letters.len() as u32 * 2;
    let place = Some(letters.as_mut_ptr().cast::<c_void>());
    let known = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            place,
            Some(&mut size),
        )
    };
    known
        .is_ok()
        .then(|| String::from_utf16_lossy(&letters[..(size as usize / 2).saturating_sub(1)]))
}

fn write(key: &HSTRING, name: &HSTRING, text: &str) -> Result<()> {
    let letters: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let (data, size) = (
        Some(letters.as_ptr().cast::<c_void>()),
        letters.len() as u32 * 2,
    );
    let name = PCWSTR(name.as_ptr());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, data, size) }.ok()
}

fn remove(key: &HSTRING, name: &HSTRING) -> Result<()> {
    missing_is_fine(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) })
}

fn missing_is_fine(result: WIN32_ERROR) -> Result<()> {
    if result == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        result.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part of the registry nobody else looks at.
    struct Private(String);

    impl Private {
        fn new(name: &str) -> Private {
            Private(format!(
                r"Software\Tsuta Win test {} {name}",
                std::process::id()
            ))
        }
        fn startup(&self, program: &str) -> Startup {
            Startup {
                key: self.0.clone(),
                name: "Tsuta Win".into(),
                program: program.into(),
            }
        }
    }

    impl Drop for Private {
        fn drop(&mut self) {
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
        }
    }

    #[test]
    fn windows_starts_the_program_until_it_is_switched_off() {
        let private = Private::new("switch");
        let startup = private.startup(r"C:\한 곳\tsuta-win.exe");
        assert!(!startup.is_on());
        startup.set(false).unwrap();
        startup.set(true).unwrap();
        assert!(startup.is_on());
        // The task manager notes an odd number for what the user switched off there.
        let note = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let (key, data) = (startup.at(APPROVED), Some(note.as_ptr().cast::<c_void>()));
        let name = PCWSTR(startup.name.as_ptr());
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, name, REG_BINARY.0, data, 12) }
            .ok()
            .unwrap();
        assert!(!startup.is_on());
        startup.set(true).unwrap();
        assert!(startup.is_on());
        startup.set(false).unwrap();
        assert!(!startup.is_on());
    }

    #[test]
    fn a_moved_program_is_found_and_only_its_own_traces_go() {
        let private = Private::new("move");
        let old = private.startup(r"C:\one\tsuta-win.exe");
        old.make_known();
        assert!(!old.is_on());
        old.set(true).unwrap();
        let new = private.startup(r"D:\two\tsuta-win.exe");
        new.make_known();
        assert_eq!(
            read(&new.at(RUN), &new.name).unwrap(),
            r#""D:\two\tsuta-win.exe""#
        );
        old.forget().unwrap();
        assert!(new.is_on());
        assert_eq!(
            read(&new.paths(), &HSTRING::new()).unwrap(),
            r"D:\two\tsuta-win.exe"
        );
        new.forget().unwrap();
        new.forget().unwrap();
        assert!(!new.is_on() && read(&new.paths(), &HSTRING::new()).is_none());
    }
}
