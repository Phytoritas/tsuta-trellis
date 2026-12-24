//! Starts programs and opens files.

use super::Program;
use super::program::wide_path;
use crate::text::wide;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, Result};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    /// A program by the name Windows has for it, also from the Store.
    App(String),
    /// A program, a file or a folder.
    File(PathBuf),
}

impl Target {
    /// The key of the windows this program will have.
    pub fn key(&self) -> String {
        match self {
            Target::App(id) => id.clone(),
            Target::File(path) => path.to_string_lossy().to_lowercase(),
        }
    }

    pub fn of(program: &Program) -> Option<Target> {
        // Other programs than those of the Store can only be started by their name when they are in the start
        // menu, so the file is the better choice.
        let packaged = program
            .app_id
            .as_ref()
            .filter(|id| id.contains('!'))
            .cloned()
            .map(Target::App);
        let file = program.path.clone().map(Target::File);
        packaged
            .or(file)
            .or_else(|| program.app_id.clone().map(Target::App))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub target: Target,
    pub arguments: String,
    pub folder: Option<PathBuf>,
}

impl From<Target> for Start {
    fn from(target: Target) -> Start {
        Start {
            target,
            arguments: String::new(),
            folder: None,
        }
    }
}

/// Waits until Windows has handed the start on, so it belongs on a worker.
pub(crate) fn start_now(start: &Start) -> Result<()> {
    let arguments = wide(&start.arguments);
    let file = match &start.target {
        Target::App(id) if id.contains('!') => {
            let make = &ApplicationActivationManager;
            unsafe {
                let manager: IApplicationActivationManager =
                    CoCreateInstance(make, None, CLSCTX_LOCAL_SERVER)?;
                manager.ActivateApplication(
                    PCWSTR(wide(id).as_ptr()),
                    PCWSTR(arguments.as_ptr()),
                    AO_NONE,
                )?;
            }
            return Ok(());
        }
        Target::App(id) => wide(format!("shell:AppsFolder\\{id}")),
        Target::File(path) => wide_path(path),
    };
    let folder = start.folder.as_ref().map(wide);
    let text = |letters: &Vec<u16>| PCWSTR(letters.as_ptr());
    let mut about = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: text(&file),
        lpParameters: if start.arguments.is_empty() {
            PCWSTR::null()
        } else {
            text(&arguments)
        },
        lpDirectory: folder.as_ref().map_or(PCWSTR::null(), text),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut about) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_started_the_way_they_can_be() {
        let path = PathBuf::from(r"C:\Tools\a.exe");
        let of = |id: Option<&str>, path: Option<&PathBuf>| {
            Target::of(&Program::new(path.cloned(), id.map(str::to_owned)))
        };
        assert_eq!(
            of(Some("Maker.App_1!App"), Some(&path)),
            Some(Target::App("Maker.App_1!App".into()))
        );
        assert_eq!(
            of(Some("Tools.A"), Some(&path)),
            Some(Target::File(path.clone()))
        );
        assert_eq!(
            of(Some("Tools.A"), None),
            Some(Target::App("Tools.A".into()))
        );
        assert_eq!(of(None, None), None);
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let missing = Target::File(std::env::temp_dir().join("tsuta-shell-no-such-program.exe"));
        assert!(start_now(&missing.into()).is_err());
    }
}
