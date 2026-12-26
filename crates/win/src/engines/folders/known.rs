//! The folders of the user, like Downloads and Pictures. Windows reads the icon of each from its desktop.ini, so every
//! one can have its own colour and sign without an administrator. An icon the user chose stays.

use super::super::personal::{Result, save};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::ico;
use tsuta_ui::icons::Icon;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, GetPrivateProfileStringW, WritePrivateProfileStringW};
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, HSTRING, PCWSTR, w};

const RECORD: &str = "folder-icons.json";
const PICTURES: &str = "icons";
const KNOWN: [(&str, GUID, Tone, Icon); 6] = [
    ("desktop", FOLDERID_Desktop, Tone::Moss, Icon::Desktop),
    ("downloads", FOLDERID_Downloads, Tone::Jade, Icon::Download),
    ("documents", FOLDERID_Documents, Tone::Mist, Icon::TextLines),
    ("pictures", FOLDERID_Pictures, Tone::Rain, Icon::Photo),
    ("music", FOLDERID_Music, Tone::Sunset, Icon::Note),
    ("videos", FOLDERID_Videos, Tone::Plum, Icon::PlayFull),
];

/// The folder and the icon it had, by the name of our picture.
type Record = BTreeMap<String, Before>;

#[derive(Serialize, Deserialize)]
struct Before {
    folder: PathBuf,
    icon: String,
}

struct Place {
    name: &'static str,
    folder: PathBuf,
    tone: Tone,
    sign: Icon,
}

fn place(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        text.ok().map(PathBuf::from)
    }
}

/// Another computer would look for the picture in vain.
fn stays_here(folder: &Path) -> bool {
    let clouds = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].into_iter().filter_map(std::env::var_os);
    let mut clouds = clouds.filter(|cloud| !cloud.is_empty());
    let Some(drive) = folder.ancestors().last() else { return false };
    !clouds.any(|cloud| folder.starts_with(cloud)) && unsafe { GetDriveTypeW(&HSTRING::from(drive)) } == DRIVE_FIXED
}

fn read(folder: &Path) -> Option<String> {
    let file = HSTRING::from(folder.join("desktop.ini").as_path());
    let mut letters = [0; 1024];
    let length = unsafe { GetPrivateProfileStringW(w!(".ShellClassInfo"), w!("IconResource"), None, Some(&mut letters), &file) };
    Some(String::from_utf16_lossy(&letters[..length as usize])).filter(|icon| !icon.is_empty())
}

fn write(folder: &Path, icon: &str) -> Result<()> {
    let file = HSTRING::from(folder.join("desktop.ini").as_path());
    unsafe {
        WritePrivateProfileStringW(w!(".ShellClassInfo"), w!("IconResource"), &HSTRING::from(icon), &file)?;
        // Windows keeps the file in memory otherwise. This call never tells of a success.
        let _ = WritePrivateProfileStringW(PCWSTR::null(), PCWSTR::null(), PCWSTR::null(), &file);
    }
    Ok(())
}

fn is_usual(icon: &str) -> bool {
    let icon = icon.to_lowercase();
    ["\\imageres.dll,", "\\shell32.dll,"].iter().any(|library| icon.contains(library))
}

fn recorded(home: &Path) -> Result<Record> {
    let file = home.join(RECORD);
    Ok(if file.try_exists()? { serde_json::from_slice(&fs::read(file)?)? } else { Record::default() })
}

fn picture(home: &Path, name: &str) -> PathBuf {
    home.join(PICTURES).join(format!("{name}.ico"))
}

/// Dresses the folders and returns those that look different now.
pub(super) fn apply(home: &Path) -> Result<Vec<PathBuf>> {
    let places = KNOWN.into_iter().filter_map(|(name, id, tone, sign)| {
        let folder = place(&id).filter(|folder| stays_here(folder))?;
        Some(Place { name, folder, tone, sign })
    });
    apply_to(home, places.collect())
}

fn apply_to(home: &Path, places: Vec<Place>) -> Result<Vec<PathBuf>> {
    let mut record = recorded(home)?;
    let mut wanted = Vec::new();
    for Place { name, folder, tone, sign } in places {
        let file = picture(home, name);
        let (Some(now), ours) = (read(&folder), format!("{},0", file.display())) else { continue };
        if now == ours || !is_usual(&now) {
            continue;
        }
        fs::create_dir_all(home.join(PICTURES))?;
        fs::write(&file, ico::folder(Emblem::Folder(tone), Some(sign))?)?;
        record.insert(name.to_owned(), Before { folder: folder.clone(), icon: now });
        wanted.push((folder, ours));
    }
    if !wanted.is_empty() {
        save(&home.join(RECORD), &record)?;
    }
    for (folder, icon) in &wanted {
        write(folder, icon)?;
    }
    Ok(wanted.into_iter().map(|(folder, _)| folder).collect())
}

/// Gives each folder its icon back, unless the user has chosen another one since then.
pub(super) fn restore(home: &Path) -> Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for (name, Before { folder, icon }) in recorded(home)? {
        let file = picture(home, &name);
        if read(&folder).is_some_and(|now| now == format!("{},0", file.display())) {
            write(&folder, &icon)?;
            changed.push(folder);
        }
        if file.try_exists()? {
            fs::remove_file(file)?;
        }
    }
    let _ = fs::remove_dir(home.join(PICTURES));
    if home.join(RECORD).try_exists()? {
        fs::remove_file(home.join(RECORD))?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_icons_of_windows_are_replaced_and_they_come_back() {
        let home = std::env::temp_dir().join(format!("tsuta-known-folders-{}", std::process::id()));
        let usual = r"%SystemRoot%\system32\imageres.dll,-184";
        let folder = |name: &str, icon: &str| {
            let folder = home.join(name);
            fs::create_dir_all(&folder).unwrap();
            let text = format!("\u{feff}\r\n[.ShellClassInfo]\r\nLocalizedResourceName=잎,-1\r\nIconResource={icon}\r\n");
            let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            fs::write(folder.join("desktop.ini"), &bytes).unwrap();
            (folder, bytes)
        };
        let (downloads, before) = folder("받은 파일", usual);
        let (documents, own) = folder("Documents", r"D:\mine.ico,0");
        let places = || {
            [("downloads", &downloads), ("documents", &documents)].map(|(name, folder)| Place {
                name,
                folder: folder.clone(),
                tone: Tone::Jade,
                sign: Icon::Download,
            })
        };
        let bytes = |folder: &Path| fs::read(folder.join("desktop.ini")).unwrap();
        let only = std::slice::from_ref(&downloads);
        assert_eq!(apply_to(&home, places().into()).unwrap(), only);
        assert_eq!(read(&downloads).unwrap(), format!("{},0", picture(&home, "downloads").display()));
        assert_eq!(bytes(&documents), own);
        assert!(apply_to(&home, places().into()).unwrap().is_empty());
        assert_eq!(restore(&home).unwrap(), only);
        assert_eq!(bytes(&downloads), before);
        assert!(!home.join(PICTURES).exists() && !home.join(RECORD).exists());
        // What the user chooses in between stays.
        apply_to(&home, places().into()).unwrap();
        write(&downloads, r"D:\other.ico,0").unwrap();
        assert!(restore(&home).unwrap().is_empty());
        assert_eq!(read(&downloads).unwrap(), r"D:\other.ico,0");
        fs::remove_dir_all(home).unwrap();
    }
}
