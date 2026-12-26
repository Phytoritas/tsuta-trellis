//! A folder carries its colour in the desktop.ini that Explorer, the desktop
//! and the file dialogs read. The first change keeps the old icon for --forget.
mod files;
mod ini;

use super::places::{self, Protected};
use crate::settings;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use tsuta_ui::emblems::{Emblem, Tone};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_DELETE_ON_CLOSE, GetDriveTypeW};
use windows::core::HSTRING;

const RECORD: &str = "folder-colours.json";
const FIXED: u32 = 3;

pub fn marked(attributes: u32) -> bool {
    attributes & (files::READ | FILE_ATTRIBUTE_SYSTEM.0) != 0
}

fn picture(home: &Path, tone: Tone) -> PathBuf {
    home.join("folder-icons").join(format!("{tone:?}.ico"))
}

fn resource(home: &Path, tone: Tone) -> String {
    format!("{},0", picture(home, tone).display())
}

/// Called for visible candidates only. A copy still names the same icon file.
pub fn read(folder: &Path) -> Option<Tone> {
    let home = settings::folder()?;
    if !places::disk(folder) || folder.parent().is_none() {
        return None;
    }
    let entry = trellis_files::named(folder)?;
    if !entry.folder || entry.link || entry.online_only || !marked(entry.attributes) {
        return None;
    }
    let text = ini::text(&files::read(&folder.join("desktop.ini")).ok()?.0?).ok()?;
    let icon = ini::icon(&text)?;
    Tone::ALL.into_iter().find(|&tone| icon == resource(home, tone))
}

#[derive(Serialize, Deserialize)]
struct Saved {
    folder: PathBuf,
    attributes: u32,
    file: u32,
    before: Option<Vec<u8>>,
    tone: Tone,
    // Both sides of a recolour must be recoverable if the process exits mid-write.
    pending: Option<Tone>,
}

impl Saved {
    fn owns(&self, home: &Path, text: &str) -> bool {
        let Some(icon) = ini::icon(text) else {
            return false;
        };
        icon == resource(home, self.tone) || self.pending.is_some_and(|t| icon == resource(home, t))
    }
}

type Originals = BTreeMap<String, Saved>;

#[derive(Default, Serialize, Deserialize)]
struct Record {
    originals: Originals,
    // Never guess the original icon of a moved or copied folder.
    copies: BTreeSet<PathBuf>,
}

fn locked(home: &Path) -> Result<fs::File> {
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(home.join("folder-colours.lock"))
}

fn load(path: &Path) -> Result<Record> {
    Ok(if path.try_exists()? { serde_json::from_slice(&fs::read(path)?)? } else { Record::default() })
}

fn save(path: &Path, record: &Record) -> Result<()> {
    if record.originals.is_empty() && record.copies.is_empty() {
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    let old = path.try_exists()?.then_some(0);
    files::save(path, &serde_json::to_vec(record)?, old, 0)
}

/// Remember only copies actually seen in Trellis. --forget can then check
/// their icons without searching volumes or following moves across drives.
pub fn remember(found: &[(PathBuf, Option<Tone>)]) -> Result<()> {
    if super::trial() || !found.iter().any(|(_, tone)| tone.is_some()) {
        return Ok(());
    }
    let home = settings::folder().ok_or(ErrorKind::NotFound)?;
    let _guard = locked(home)?;
    let path = home.join(RECORD);
    let mut record = load(&path)?;
    let old = record.copies.len();
    for (folder, tone) in found {
        if tone.is_some() && !record.originals.contains_key(&folder.to_string_lossy().to_lowercase()) {
            record.copies.insert(folder.clone());
        }
    }
    if old != record.copies.len() {
        save(&path, &record)?;
    }
    Ok(())
}

fn clean_icons(home: &Path, record: &Record) -> Result<()> {
    let mut used: Vec<_> = record.originals.values().flat_map(|s| std::iter::once(s.tone).chain(s.pending)).collect();
    for folder in &record.copies {
        if let Some(tone) = read(folder) {
            used.push(tone);
        }
    }
    for tone in Tone::ALL {
        let file = picture(home, tone);
        if !used.contains(&tone) && file.try_exists()? {
            fs::remove_file(file)?;
        }
    }
    let _ = fs::remove_dir(home.join("folder-icons"));
    Ok(())
}

fn eligible(folder: &Path, protected: &Protected, clouds: &[PathBuf]) -> bool {
    if !protected.allows(folder, clouds) {
        return false;
    }
    let Some(root) = folder.ancestors().last() else {
        return false;
    };
    if unsafe { GetDriveTypeW(&HSTRING::from(root)) } != FIXED {
        return false;
    }
    // A junction can lead to a network share or a protected folder, even on C:.
    let chain: Vec<_> = folder.ancestors().filter(|p| p.parent().is_some()).collect();
    let mut long = root.to_owned();
    for path in chain.into_iter().rev() {
        let Some(entry) = trellis_files::named(path).filter(|e| e.folder && !e.link && !e.online_only) else {
            return false;
        };
        // FindFirstFile gives the long name even for an 8.3 alias.
        long.push(entry.name);
    }
    protected.allows(&long, clouds)
}

struct Change {
    key: String,
    current: (Option<Vec<u8>>, u32),
    next: Option<Vec<u8>>,
    flags: u32,
    attributes: u32,
    target: u32,
}

fn prepare(home: &Path, record: &mut Originals, folder: &Path, tone: Option<Tone>) -> Result<Option<Change>> {
    let entry = trellis_files::named(folder).ok_or(ErrorKind::NotFound)?;
    let current = files::read(&folder.join("desktop.ini"))?;
    plan(home, record, folder, tone, entry.attributes, current)
}

fn plan(
    home: &Path,
    record: &mut Originals,
    folder: &Path,
    tone: Option<Tone>,
    attributes: u32,
    current: (Option<Vec<u8>>, u32),
) -> Result<Option<Change>> {
    let key = folder.to_str().ok_or(ErrorKind::InvalidInput)?.to_lowercase();
    let text = ini::text(current.0.as_deref().unwrap_or_default())?;
    let saved = record.get(&key);
    if saved.is_some_and(|saved| !saved.owns(home, &text)) {
        // Someone else chose an icon. Their choice has the last word.
        record.remove(&key);
        return if tone.is_some() { Err(ErrorKind::AlreadyExists.into()) } else { Ok(None) };
    }
    let (next, flags, target) = if let Some(tone) = tone {
        let next = ini::paint(&text, &resource(home, tone))?;
        record
            .entry(key.clone())
            .or_insert_with(|| Saved {
                folder: folder.to_owned(),
                attributes,
                file: current.1,
                before: current.0.clone(),
                tone,
                pending: None,
            })
            .pending = Some(tone);
        (Some(next), current.1 | files::HIDDEN, attributes | files::READ)
    } else if let Some(saved) = saved {
        let icon = ini::icon(&text).ok_or(ErrorKind::InvalidData)?;
        let next = ini::restore(&text, icon, saved.before.as_deref())?;
        let flags = if saved.before.is_some() { saved.file } else { current.1 };
        (next, flags, saved.attributes)
    } else {
        return Ok(None);
    };
    Ok(Some(Change { key, current, next, flags, attributes, target }))
}

fn apply(paths: Option<Vec<PathBuf>>, tone: Option<Tone>) -> Result<usize> {
    if super::trial() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let home = settings::folder().ok_or(ErrorKind::NotFound)?;
    let path = home.join(RECORD);
    let forgetting = paths.is_none();
    if tone.is_none() && !path.try_exists()? {
        return Ok(0);
    }
    fs::create_dir_all(home)?;
    // --forget can run in another process.
    let _guard = locked(home)?;
    let mut record = load(&path)?;
    if let Some(tone) = tone {
        let picture = picture(home, tone);
        if !picture.try_exists()? {
            fs::create_dir_all(home.join("folder-icons"))?;
            let bytes = tsuta_ui::ico::folder(Emblem::Folder(tone), None).map_err(Error::other)?;
            files::save(&picture, &bytes, None, 0)?;
        }
    }
    let (protected, clouds) = places::protected();
    let paths = paths.unwrap_or_else(|| record.originals.values().map(|s| s.folder.clone()).collect());
    let mut changes = Vec::new();
    let mut failed = 0;
    for folder in paths {
        let folder: PathBuf = folder.components().collect();
        if !eligible(&folder, &protected, &clouds) {
            if tone.is_none() && places::disk(&folder) && matches!(folder.try_exists(), Ok(false)) {
                record.originals.remove(&folder.to_string_lossy().to_lowercase());
            } else {
                failed += 1;
            }
            continue;
        }
        match prepare(home, &mut record.originals, &folder, tone) {
            Ok(Some(change)) => changes.push((folder, change)),
            Ok(None) => {
                if read(&folder).is_some() {
                    record.copies.insert(folder);
                }
            }
            Err(_) => failed += 1,
        }
    }
    // Save all originals before changing even one folder.
    if tone.is_some() {
        save(&path, &record)?;
    }
    for (folder, change) in changes {
        let Change { key, current, next, flags, attributes, target } = change;
        if files::update(&folder, &current, next.as_deref(), flags, attributes, target).is_err() {
            if tone.is_some()
                && files::read(&folder.join("desktop.ini")).is_ok_and(|after| after == current)
                && let Some(saved) = record.originals.get_mut(&key)
            {
                if saved.before == current.0 {
                    record.originals.remove(&key);
                } else {
                    saved.pending = None;
                }
            }
            failed += 1;
            continue;
        }
        if let Some(tone) = tone {
            if let Some(saved) = record.originals.get_mut(&key) {
                saved.tone = tone;
                saved.pending = None;
            }
        } else {
            record.originals.remove(&key);
            if read(&folder).is_some() {
                record.copies.insert(folder);
            }
        }
    }
    if forgetting || (record.originals.is_empty() && record.copies.is_empty()) {
        clean_icons(home, &record)?;
        if record.originals.is_empty() {
            record.copies.clear();
        }
    }
    save(&path, &record)?;
    Ok(failed)
}

pub fn change(paths: Vec<PathBuf>, tone: Option<Tone>) -> usize {
    let count = paths.len();
    super::apartment(|| Ok(apply(Some(paths), tone).unwrap_or(count))).unwrap_or(count)
}

pub fn forget() -> windows::core::Result<()> {
    super::apartment(|| if matches!(apply(None, None), Ok(0)) { Ok(()) } else { Err(windows::Win32::Foundation::E_FAIL.into()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_last_icon_can_be_restored() {
        let home = Path::new(r"C:\Test");
        let saved = Saved {
            folder: "D:\\Work".into(),
            attributes: 0,
            file: 0,
            before: None,
            tone: Tone::Mist,
            pending: Some(Tone::Moss),
        };
        let sample = |tone| format!("[.ShellClassInfo]\nIconResource={}", resource(home, tone));
        assert!(saved.owns(home, &sample(Tone::Mist)));
        assert!(saved.owns(home, &sample(Tone::Moss)));
        assert!(!saved.owns(home, &sample(Tone::Plum)));
        assert!(!saved.owns(home, "[.ShellClassInfo]\nIconResource=file.ico,0"));
        assert!(marked(1) && marked(4) && !marked(0x10));
    }

    #[test]
    fn recolouring_keeps_the_first_icon_and_both_sets_of_attributes() {
        let home = Path::new(r"C:\Test");
        let folder = Path::new(r"D:\Photos");
        let original = Some(b"[.ShellClassInfo]\nIconResource=old.ico,1\n; description".to_vec());
        let mut record = Originals::new();
        let first = plan(home, &mut record, folder, Some(Tone::Moss), 0x30, (original.clone(), 0x21)).unwrap().unwrap();
        assert_eq!((first.target, first.flags), (0x31, 0x27));
        let second = plan(home, &mut record, folder, Some(Tone::Plum), first.target, (first.next, first.flags)).unwrap().unwrap();
        let undo = plan(home, &mut record, folder, None, second.target, (second.next, second.flags)).unwrap().unwrap();
        assert_eq!(undo.next, original);
        assert_eq!((undo.target, undo.flags), (0x30, 0x21));
        let replacement = b"[.ShellClassInfo]\nIconResource=mine.ico,0".to_vec();
        assert!(plan(home, &mut record, folder, None, 0x31, (Some(replacement), 0x27)).unwrap().is_none());
        assert!(record.is_empty());
    }
}
