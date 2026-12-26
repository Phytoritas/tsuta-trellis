//! Only instantiate the system Shell Link class. Reading a menu must never
//! resolve a missing target, display a dialog, or run a link.

use super::{Action, Group, Jump, Program, Start, Target};
use crate::text::{taken, until_end};
use std::path::PathBuf;
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_IsDestListSeparator, PKEY_Title};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantToBooleanWithDefault, PropVariantToStringAlloc,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistStream};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, SHCreateMemStream, ShellLink};
use windows::core::Interface;

pub(super) fn load(bytes: &[u8], program: &Program, group: Group) -> Option<Jump> {
    let link: IShellLinkW = unsafe {
        let stream = SHCreateMemStream(Some(bytes))?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistStream>().ok()?.Load(&stream).ok()?;
        link
    };
    let mut buffer = vec![0u16; 32768];
    let (path, arguments, title) = unsafe {
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
        let path = PathBuf::from(until_end(&buffer));
        if !path.is_absolute() {
            return None;
        }
        let store = link.cast::<IPropertyStore>().ok()?;
        if let Ok(value) = store.GetValue(&PKEY_AppUserModel_IsDestListSeparator)
            && PropVariantToBooleanWithDefault(&value, false).as_bool()
        {
            return None;
        }
        let title = store
            .GetValue(&PKEY_Title)
            .ok()
            .and_then(|value| PropVariantToStringAlloc(&value).ok())
            .and_then(taken)
            .filter(|text| !text.trim().is_empty())
            .or_else(|| {
                link.GetDescription(&mut buffer).ok()?;
                Some(until_end(&buffer)).filter(|text| !text.trim().is_empty())
            });
        link.GetArguments(&mut buffer).ok()?;
        (path, until_end(&buffer), title)
    };

    // A saved task may pass arguments to its own program. A document always
    // goes through the selected program, even if its default handler changed.
    let same = program
        .path
        .as_ref()
        .is_some_and(|exe| exe.as_os_str().eq_ignore_ascii_case(path.as_os_str()));
    let (action, name) = if same {
        let folder = unsafe { link.GetWorkingDirectory(&mut buffer) }
            .ok()
            .map(|()| PathBuf::from(until_end(&buffer)))
            .filter(|path| path.is_absolute());
        (
            Action::Task(Start {
                target: Target::File(path),
                arguments,
                folder,
            }),
            title?,
        )
    } else {
        if group == Group::Tasks || !arguments.is_empty() {
            return None;
        }
        let name = title.or_else(|| Some(path.file_name()?.to_string_lossy().into_owned()))?;
        (Action::File(path), name)
    };
    if name.len() > 2048 || name.trim().is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    Some(Jump {
        group,
        name,
        action,
    })
}
