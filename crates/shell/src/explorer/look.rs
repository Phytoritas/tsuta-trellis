//! Ask the view for the location. An empty URL by itself does not mean Home.
use super::Place;
use crate::workspace::desks::path_of;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows::core::{Error, Interface, Result};

fn location(
    name: &str,
    address: &str,
    file_system: bool,
    directory: impl FnOnce(&Path) -> bool,
) -> Option<Place> {
    if !file_system {
        let home = [
            "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}",
            "::{679F85CB-0220-4080-B29B-5540CC05AAB6}",
        ];
        return home
            .iter()
            .any(|id| name.eq_ignore_ascii_case(id))
            .then_some(Place::Home);
    }
    let path = PathBuf::from(name);
    if !path.is_absolute() || !directory(&path) {
        return None;
    }
    if !address.is_empty()
        && !path_of(address)?
            .as_os_str()
            .eq_ignore_ascii_case(path.as_os_str())
    {
        return None;
    }
    Some(Place::Folder {
        path,
        selected: Vec::new(),
    })
}

/// The address can be there long before the folder view is ready.
fn same_folder(first: &mut Option<PathBuf>, path: &Path) -> bool {
    let first = first.get_or_insert_with(|| path.to_owned());
    first.as_os_str().eq_ignore_ascii_case(path.as_os_str())
}

/// Only a view that is still loading gets another chance. Once a virtual folder is known, leave
/// the window alone even if the user navigates to a disk a moment later.
pub(super) fn place(window: HWND, first: &mut Option<PathBuf>) -> Result<Option<Place>> {
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return Err(Error::empty());
        }
        let list: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let mut found = None;
        for index in 0..list.Count()? {
            // An unreadable entry might be a second tab in this window.
            let item = list.Item(&VARIANT::from(index))?;
            let Ok(browser) = item.cast::<IWebBrowser2>() else {
                continue;
            };
            if browser.HWND()?.0 != window.0 as isize {
                continue;
            }
            if found.is_some() {
                return Ok(None);
            }
            found = Some(browser);
        }
        let browser = found.ok_or_else(Error::empty)?;
        let url = String::from_utf16(&browser.LocationURL()?).map_err(|_| Error::empty())?;
        if let Some(path) = path_of(&url)
            && !same_folder(first, &path)
        {
            return Ok(None);
        }
        if browser.Busy()?.0 != 0 {
            return Err(Error::empty());
        }
        let view: IShellFolderViewDual = browser.Document()?.cast()?;
        let folder: Folder2 = view.Folder()?.cast()?;
        let item = folder.Self_()?;
        let name = String::from_utf16(&item.Path()?).map_err(|_| Error::empty())?;
        if name.is_empty() {
            return Err(Error::empty());
        }
        let Some(mut place) = location(&name, &url, item.IsFileSystem()?.0 != 0, Path::is_dir)
        else {
            return Ok(None);
        };
        if let Place::Folder { path, selected } = &mut place {
            if !same_folder(first, path) {
                return Ok(None);
            }
            let items = view.SelectedItems()?;
            for index in 0..items.Count()? {
                let child = items.Item(&VARIANT::from(index))?;
                let file =
                    PathBuf::from(String::from_utf16(&child.Path()?).map_err(|_| Error::empty())?);
                if child.IsFileSystem()?.0 == 0 || file.parent() != Some(path.as_path()) {
                    return Ok(None);
                }
                selected.push(file);
            }
        } else if first.is_some() {
            return Ok(None);
        }
        Ok(Some(place))
    }
}

#[test]
fn an_early_address_prevents_taking_a_different_folder_after_loading() {
    let mut first = None;
    assert!(same_folder(&mut first, Path::new(r"C:\Test")));
    assert!(same_folder(&mut first, Path::new(r"C:\test")));
    assert!(!same_folder(&mut first, Path::new(r"C:\Other")));
    assert_eq!(first, Some(r"C:\Test".into()));
}

#[test]
fn only_real_folders_and_home_move() {
    for name in [
        "",
        "Home",
        "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        "shell:RecycleBinFolder",
        "shell:Libraries",
        "shell:NetworkPlacesFolder",
        "shell:ControlPanelFolder",
        r"Phone\Photos",
    ] {
        assert!(location(name, "", false, |_| panic!()).is_none());
    }
    assert_eq!(
        location(
            "::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}",
            "",
            false,
            |_| panic!()
        ),
        Some(Place::Home)
    );
    assert!(location(r"C:\a.zip", "file:///C:/a.zip", true, |_| false).is_none());
    assert!(location(r"C:\a", "file:///C:/different", true, |_| true).is_none());
    for (name, url) in [
        (r"C:\사진", "file:///C:/%EC%82%AC%EC%A7%84"),
        (r"\\server\share\a", "file://server/share/a"),
        (r"D:\", "file:///D:/"),
    ] {
        assert_eq!(
            location(name, url, true, |_| true),
            Some(Place::Folder {
                path: name.into(),
                selected: vec![]
            })
        );
    }
}
