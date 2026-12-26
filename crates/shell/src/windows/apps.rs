//! Actions for a specific program on the bar. Never fall back to a different
//! program when the selected one cannot take a drop.

use super::program::wide_path;
use super::{Process, Program, Start, Target, Windows, process_of, start};
use crate::WindowId;
use crate::text::{taken, wide};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::System::Launcher;
use windows::Win32::Foundation::{E_FAIL, S_OK};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree, IDataObject,
};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, Result, w};

impl Windows {
    pub fn as_administrator(&self, start: Start, failed: impl FnOnce() + Send + 'static) {
        self.files.run(move || {
            if start::elevated(&start).is_err() {
                failed();
            }
        });
    }

    /// A Jump List document comes from the program. A drop must first be
    /// accepted by its registered file handler for the entire selection.
    pub fn open_with(
        &self,
        start: Start,
        paths: Arc<[PathBuf]>,
        dropped: bool,
        failed: impl FnOnce() + Send + 'static,
    ) {
        self.files.run(move || {
            if open(&start, &paths, dropped).is_err() {
                failed();
            }
        });
    }

    /// Only after confirmation. Recheck the window owners before opening handles.
    pub fn end_program(
        &self,
        program: Arc<Program>,
        owners: Vec<(WindowId, u32)>,
        failed: impl FnOnce() + Send + 'static,
    ) {
        self.acts.run(move || {
            if end(&program, &owners).is_err() {
                failed();
            }
        });
    }
}

fn end(program: &Program, owners: &[(WindowId, u32)]) -> Result<()> {
    let shell = process_of(unsafe { GetShellWindow() });
    let mut seen = HashSet::new();
    let mut processes = Vec::new();
    for &(window, pid) in owners {
        if !seen.insert(pid) {
            continue;
        }
        if pid == 0
            || pid == shell
            || pid == std::process::id()
            || process_of(window.handle()) != pid
        {
            return Err(E_FAIL.into());
        }
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
        let process = Process(unsafe { OpenProcess(access, false, pid)? });
        let mut critical = BOOL::default();
        unsafe { IsProcessCritical(process.0, &mut critical)? };
        if critical.as_bool()
            || process_of(window.handle()) != pid
            || Program::of(window.handle()) != *program
            || program.path.is_none()
            || process.path() != program.path
        {
            return Err(E_FAIL.into());
        }
        processes.push(process);
    }
    if processes.is_empty() {
        return Err(E_FAIL.into());
    }
    for process in processes {
        unsafe { TerminateProcess(process.0, 1)? };
    }
    Ok(())
}

fn open(start: &Start, paths: &[PathBuf], dropped: bool) -> Result<()> {
    if paths.is_empty() || paths.len() > 256 || paths.iter().any(|path| !path.is_absolute()) {
        return Err(E_FAIL.into());
    }
    if !dropped && let (Target::File(exe), [file]) = (&start.target, paths) {
        // A program may keep its own files, such as projects, without
        // registering an Open With handler for their extension.
        let mut request = start.clone();
        if !exe.is_absolute()
            || !exe
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            || !file.exists()
            || file.to_string_lossy().contains(['"', '\0'])
        {
            return Err(E_FAIL.into());
        }
        if !request.arguments.is_empty() {
            request.arguments.push(' ');
        }
        request
            .arguments
            .push_str(&format!("\"{}\"", file.display()));
        return start::start_now(&request);
    }

    let types = file_types(paths, Path::is_file).ok_or(E_FAIL)?;
    match &start.target {
        Target::App(id) if id.contains('!') => {
            for extension in types {
                let handlers =
                    Launcher::FindFileHandlersAsync(&HSTRING::from(extension))?.join()?;
                let accepted = handlers.into_iter().any(|app| {
                    app.AppUserModelId()
                        .is_ok_and(|known| known.to_string_lossy().eq_ignore_ascii_case(id))
                });
                if !accepted {
                    return Err(E_FAIL.into());
                }
            }
            let items = selection(paths)?;
            unsafe {
                let manager: IApplicationActivationManager =
                    CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
                manager.ActivateForFile(PCWSTR(wide(id).as_ptr()), &items, w!("open"))?;
            }
            Ok(())
        }
        Target::File(exe) => {
            let mut selected = None;
            for extension in types {
                selected = Some(handler(&extension, exe).ok_or(E_FAIL)?);
            }
            let handler = selected.ok_or(E_FAIL)?;
            let items = selection(paths)?;
            unsafe {
                let data: IDataObject = items.BindToHandler(None, &BHID_DataObject)?;
                if paths.len() == 1 {
                    return handler.Invoke(&data);
                }
                let invoke = handler.CreateInvoker(&data)?;
                // The generated Result<()> maps both S_FALSE and S_OK to success.
                if (invoke.vtable().SupportsSelection)(invoke.as_raw()) != S_OK {
                    return Err(E_FAIL.into());
                }
                invoke.Invoke()
            }
        }
        _ => Err(E_FAIL.into()),
    }
}

fn file_types(paths: &[PathBuf], exists: impl Fn(&Path) -> bool) -> Option<Vec<String>> {
    let mut types = Vec::new();
    for path in paths {
        if !path.is_absolute() || !exists(path) {
            return None;
        }
        let extension = path.extension()?.to_str()?;
        if extension.is_empty() {
            return None;
        }
        let extension = format!(".{}", extension.to_lowercase());
        if !types.contains(&extension) {
            types.push(extension);
        }
    }
    (!types.is_empty()).then_some(types)
}

fn handler(extension: &str, exe: &Path) -> Option<IAssocHandler> {
    unsafe {
        let handlers =
            SHAssocEnumHandlers(PCWSTR(wide(extension).as_ptr()), ASSOC_FILTER_RECOMMENDED).ok()?;
        for _ in 0..256 {
            let mut item = [None];
            let mut count = 0;
            handlers.Next(&mut item, Some(&mut count)).ok()?;
            if count != 1 {
                return None;
            }
            let handler = item[0].take()?;
            if let Some(name) = handler.GetName().ok().and_then(taken)
                && exe
                    .as_os_str()
                    .eq_ignore_ascii_case(std::ffi::OsStr::new(&name))
            {
                return Some(handler);
            }
        }
    }
    None
}

fn selection(paths: &[PathBuf]) -> Result<IShellItemArray> {
    struct Id(*mut Common::ITEMIDLIST);
    impl Drop for Id {
        fn drop(&mut self) {
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
    let mut ids = Vec::new();
    for path in paths {
        let mut id = std::ptr::null_mut();
        unsafe { SHParseDisplayName(PCWSTR(wide_path(path).as_ptr()), None, &mut id, 0, None)? };
        ids.push(Id(id));
    }
    let pointers: Vec<_> = ids.iter().map(|id| id.0.cast_const()).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&pointers) }
}

#[test]
fn all_files_of_a_drop_are_checked_before_any_invocation() {
    let paths = [
        PathBuf::from(r"C:\a.txt"),
        PathBuf::from(r"C:\b.TXT"),
        PathBuf::from(r"C:\a.pdf"),
    ];
    assert_eq!(file_types(&paths, |_| true).unwrap(), [".txt", ".pdf"]);
    assert_eq!(file_types(&paths, |path| path != paths[2]), None);
    assert_eq!(file_types(&[], |_| true), None);
    assert_eq!(file_types(&["relative.txt".into()], |_| true), None);
    assert_eq!(file_types(&[r"C:\missing".into()], |_| true), None);
}
