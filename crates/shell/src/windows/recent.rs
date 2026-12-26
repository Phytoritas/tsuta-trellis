//! Files that were used with a program lately. Windows keeps this list for the menus of its taskbar.

use super::Program;
use super::program::implicit_app_id;
use crate::text::{taken, wide};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::*;
use windows::core::{PCWSTR, Result};

const MOST: u32 = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub name: String,
    pub path: PathBuf,
}

pub(crate) fn recent_of(program: &Program) -> Vec<Recent> {
    list_id(program)
        .and_then(|id| read(&id).ok())
        .unwrap_or_default()
}

pub(super) fn list_id(program: &Program) -> Option<String> {
    program
        .app_id
        .clone()
        .or_else(|| program.path.as_ref().map(|path| implicit_app_id(path)))
}

pub(super) fn read(id: &str) -> Result<Vec<Recent>> {
    unsafe {
        let lists: IApplicationDocumentLists =
            CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        lists.SetAppID(PCWSTR(wide(id).as_ptr()))?;
        let list: IObjectArray = lists.GetList(ADLT_RECENT, MOST)?;
        let entry = |index| {
            let item: IShellItem = list.GetAt(index).ok()?;
            let path = taken(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?)?;
            let name = taken(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?;
            Some(Recent {
                name,
                path: path.into(),
            })
        };
        // Links to programs and tasks are in the same list and have no path of their own.
        Ok((0..list.GetCount()?.min(MOST)).filter_map(entry).collect())
    }
}
