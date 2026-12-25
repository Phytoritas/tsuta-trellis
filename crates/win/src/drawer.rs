//! The drawer refers to originals. Only things without a file get a private copy.
use crate::{state::Command, words};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use trellis_files::api::Picture;
use tsuta_shell::system::clipboard::Content;
use windows::{Win32::Storage::FileSystem::*, core::HSTRING};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    File,
    Folder,
    Text,
    Link,
    Picture,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Thing {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub source: String,
    /// Seconds since 1970.
    pub when: u64,
    pub paths: Vec<PathBuf>,
    /// The first line in the list is shortened. The file holds the whole text.
    #[serde(default)]
    pub words: String,
    #[serde(skip)]
    pub pictures: Vec<Arc<Picture>>,
    #[serde(skip)]
    pub missing: bool,
    /// Only set on private copies. Used to avoid removing a copy someone edited.
    pub(crate) stamp: Option<u64>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct Drawer {
    next: u64,
    pub things: Vec<Thing>,
}

/// Count saved entries without loading the originals or their previews.
pub(crate) fn saved_count(home: &Path) -> usize {
    #[derive(Deserialize)]
    struct List {
        things: Vec<serde::de::IgnoredAny>,
    }
    fs::read(home.join("drawer.json"))
        .ok()
        .and_then(|data| serde_json::from_slice::<List>(&data).ok())
        .map_or(0, |list| list.things.len())
}

fn stamp(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14695981039346656037, |h, b| (h ^ u64::from(*b)).wrapping_mul(1099511628211))
}

fn photo(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["png", "jpg", "jpeg", "webp", "heic", "bmp", "tiff", "gif"].iter().any(|known| ext.eq_ignore_ascii_case(known))
    })
}

fn same(a: &Path, b: &Path) -> bool {
    a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// RECALL_ON_OPEN may be visible only in a directory listing. Even opening the
/// file for metadata first can recall it. See trellis_files::scan::named.
fn record(path: &Path) -> Option<WIN32_FIND_DATAW> {
    if !path.is_absolute() || path.file_name()?.to_string_lossy().contains(['*', '?', '\0']) {
        return None;
    }
    let mut data = WIN32_FIND_DATAW::default();
    unsafe {
        let handle = FindFirstFileExW(
            &HSTRING::from(path.as_os_str()),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_FLAGS(0),
        )
        .ok()?;
        let _ = FindClose(handle);
    }
    Some(data)
}

fn local(data: &WIN32_FIND_DATAW) -> bool {
    let flags = data.dwFileAttributes;
    let link = flags & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && data.dwReserved0 & 0x2000_0000 != 0;
    !link
        && flags
            & (FILE_ATTRIBUTE_DIRECTORY.0
                | FILE_ATTRIBUTE_OFFLINE.0
                | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0)
            == 0
}

fn thumbnail(path: &Path, data: &WIN32_FIND_DATAW) -> Option<Arc<Picture>> {
    if !local(data) || data.nFileSizeHigh != 0 || data.nFileSizeLow > 32 << 20 {
        return None;
    }
    let file = fs::File::options().read(true).custom_flags(FILE_FLAG_OPEN_NO_RECALL.0).open(path).ok()?;
    let mut bytes = Vec::with_capacity(data.nFileSizeLow as usize);
    file.take(u64::from(data.nFileSizeLow)).read_to_end(&mut bytes).ok()?;
    let p = tsuta_shell::Picture::decode(&bytes, 112).ok()?;
    Some(Arc::new(Picture { width: p.width, height: p.height, pixels: p.pixels.to_vec() }))
}

impl Thing {
    pub(crate) fn refresh(&mut self) {
        // Drops used to record whichever app had focus at mouse-up. Repair
        // those captions on reload, too. Private copies belong to their app.
        if self.stamp.is_none()
            && let Some(folder) = self.paths.first().and_then(|p| p.parent())
        {
            self.source = folder.to_string_lossy().into_owned();
        } else if ["tsuta-win", "tsuta-win.exe", "Tsuta Win"].iter().any(|name| self.source.eq_ignore_ascii_case(name)) {
            self.source.clear();
        }
        self.missing = false;
        self.pictures.clear();
        for (i, path) in self.paths.iter().enumerate() {
            let Some(data) = record(path) else {
                self.missing = true;
                continue;
            };
            if i < 3
                && self.kind == Kind::Picture
                && photo(path)
                && let Some(picture) = thumbnail(path, &data)
            {
                self.pictures.push(picture);
            }
        }
    }

    fn private_path(&self, home: &Path) -> Option<PathBuf> {
        let ext = match self.kind {
            Kind::Text => "txt",
            Kind::Link => "url",
            Kind::Picture => "png",
            _ => return None,
        };
        Some(home.join("drawer").join(format!("{}.{}", self.id, ext)))
    }

    pub(crate) fn discard(&self, home: &Path) {
        let (Some(expected), Some(path)) = (self.stamp, self.private_path(home)) else { return };
        if self.paths.as_slice() == std::slice::from_ref(&path)
            && record(&path).as_ref().is_some_and(local)
            && fs::read(&path).is_ok_and(|bytes| stamp(&bytes) == expected)
        {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) fn reorder(things: &mut Vec<Thing>, id: u64, index: usize) {
    if let Some(at) = things.iter().position(|t| t.id == id) {
        let thing = things.remove(at);
        things.insert(index.min(things.len()), thing);
    }
}

impl Drawer {
    pub fn change(&mut self, home: &Path, command: Command) -> io::Result<Vec<Thing>> {
        let mut removed = Vec::new();
        match command {
            Command::AddToDrawer(paths) => self.add_files(paths)?,
            Command::AddContent(Content::Files(paths), _) => self.add_files(paths.to_vec())?,
            Command::AddContent(content, source) => self.add_copy(home, content, source)?,
            Command::RemoveThing(id) => {
                if let Some(at) = self.things.iter().position(|t| t.id == id) {
                    removed.push(self.things.remove(at));
                }
            }
            Command::OrderThing(id, at) => reorder(&mut self.things, id, at),
            Command::ClearDrawer => removed = std::mem::take(&mut self.things),
            Command::RefreshDrawer => self.things.iter_mut().for_each(Thing::refresh),
            _ => {}
        }
        Ok(removed)
    }

    fn make(&mut self, kind: Kind, title: String, source: String) -> Thing {
        self.next += 1;
        Thing {
            id: self.next,
            kind,
            title,
            source,
            when: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
            paths: Vec::new(),
            words: String::new(),
            pictures: Vec::new(),
            missing: false,
            stamp: None,
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) -> io::Result<()> {
        let mut fresh = Vec::new();
        for path in paths {
            if !path.is_absolute() || path.file_name().is_none() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if !self.things.iter().flat_map(|t| &t.paths).chain(&fresh).any(|p| same(p, &path)) {
                fresh.push(path);
            }
        }
        let folder = |p: &Path| record(p).is_some_and(|d| d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0);
        let grouped = fresh.len() > 1 && fresh.iter().all(|p| photo(p) && p.parent() == fresh[0].parent() && !folder(p));
        let mut paths = fresh.into_iter();
        while let Some(path) = paths.next() {
            let kind = if folder(&path) {
                Kind::Folder
            } else if photo(&path) {
                Kind::Picture
            } else {
                Kind::File
            };
            let title = if grouped {
                format!("{} {}", words::drawer_picture(), paths.len() + 1)
            } else {
                path.file_name().unwrap_or_default().to_string_lossy().into_owned()
            };
            let mut item = self.make(kind, title, String::new());
            item.paths.push(path);
            if grouped {
                item.paths.extend(paths.by_ref());
            }
            item.refresh();
            self.things.push(item);
        }
        Ok(())
    }

    fn add_copy(&mut self, home: &Path, content: Content, source: String) -> io::Result<()> {
        let (kind, title, words, bytes): (Kind, _, _, Arc<[u8]>) = match content {
            Content::Text(text) | Content::Colour { text, .. } => {
                let title = text.trim().lines().next().unwrap_or_default().chars().take(140).collect();
                (Kind::Text, title, text.chars().take(4000).collect(), text.as_bytes().into())
            }
            Content::Link { address, title } => {
                if address.contains(['\n', '\r', '\0']) || !matches!(Content::of_text(&address, None), Content::Link { .. }) {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                let body = format!("[InternetShortcut]\r\nURL={address}\r\n");
                (Kind::Link, title.as_ref().unwrap_or(&address).to_string(), address.to_string(), body.into_bytes().into())
            }
            Content::Picture(p) => (Kind::Picture, format!("{} × {}", p.width, p.height), String::new(), p.file),
            Content::Files(_) => return Err(io::ErrorKind::InvalidInput.into()),
        };
        let fingerprint = stamp(&bytes);
        if self.things.iter().filter(|t| t.stamp == Some(fingerprint)).any(|t| {
            t.paths
                .first()
                .filter(|p| record(p).as_ref().is_some_and(local))
                .and_then(|p| fs::read(p).ok())
                .is_some_and(|b| b == *bytes)
        }) {
            return Ok(());
        }
        fs::create_dir_all(home.join("drawer"))?;
        let mut item = self.make(kind, title, source);
        let (path, mut file) = loop {
            let path = item.private_path(home).ok_or(io::ErrorKind::InvalidData)?;
            match fs::File::create_new(&path) {
                Ok(file) => break (path, file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.next += 1;
                    item.id = self.next
                }
                Err(e) => return Err(e),
            }
        };
        if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error);
        }
        item.paths.push(path);
        item.words = words;
        item.stamp = Some(fingerprint);
        item.refresh();
        self.things.push(item);
        Ok(())
    }
}

pub(crate) fn sources(things: &[Thing]) -> io::Result<Vec<PathBuf>> {
    let (paths, skipped) = available(things)?;
    if skipped {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(paths)
}

/// A collection can still include the remaining pictures from a group.
/// The caller tells the user when the selection changed.
pub(crate) fn available(things: &[Thing]) -> io::Result<(Vec<PathBuf>, bool)> {
    let mut paths = Vec::new();
    let mut skipped = false;
    for path in things.iter().flat_map(|item| &item.paths) {
        if record(path).is_some() {
            paths.push(path.clone());
        } else {
            skipped = true;
        }
    }
    if paths.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok((paths, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_name_their_folders_and_only_private_copies_name_an_app() {
        let home = std::env::temp_dir().join(format!("tsuta-drawer-origin-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let paths = vec![home.join("one").join("leaf.txt"), home.join("two").join("leaf.png")];
        let mut drawer = Drawer::default();
        drawer.change(&home, Command::AddContent(Content::Files(paths.clone().into()), "tsuta-win".into())).unwrap();
        for (item, path) in drawer.things.iter().zip(&paths) {
            assert_eq!(item.source, path.parent().unwrap().to_string_lossy());
        }
        drawer.things[0].source = "tsuta-win".into();
        for (text, app) in [("a", "Editor"), ("b", "Tsuta Win")] {
            drawer.change(&home, Command::AddContent(Content::Text(text.into()), app.into())).unwrap();
        }
        drawer.change(&home, Command::RefreshDrawer).unwrap();
        assert_eq!(drawer.things[0].source, home.join("one").to_string_lossy());
        assert_eq!(drawer.things[2].source, "Editor");
        assert!(drawer.things[3].source.is_empty());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_group_can_be_collected_without_a_vanished_photo() {
        let home = std::env::temp_dir().join(format!("tsuta-drawer-group-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let red = home.join("red.jpg");
        let green = home.join("green.jpg");
        fs::write(&red, include_bytes!("../assets/hill-small.jpg")).unwrap();
        fs::write(&green, include_bytes!("../assets/greenhouse-small.jpg")).unwrap();
        let mut drawer = Drawer::default();
        drawer.change(&home, Command::AddToDrawer(vec![red.clone(), green.clone()])).unwrap();
        assert_eq!(drawer.things.len(), 1);
        fs::write(home.join("drawer.json"), serde_json::to_vec(&drawer).unwrap()).unwrap();
        assert_eq!(saved_count(&home), 1);
        fs::remove_file(&red).unwrap();
        drawer.change(&home, Command::RefreshDrawer).unwrap();
        assert!(drawer.things[0].missing);
        assert_eq!(available(&drawer.things).unwrap(), (vec![green.clone()], true));
        assert_eq!(sources(&drawer.things).unwrap_err().kind(), io::ErrorKind::NotFound);
        for item in drawer.change(&home, Command::RemoveThing(1)).unwrap() {
            item.discard(&home);
        }
        assert!(green.is_file());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_picture_gets_its_thumbnail_only_once_on_disk() {
        // Windows reads pictures only for a thread that has entered an apartment, as the workers have.
        let _apartment = tsuta_shell::system::clipboard::drag::Apartment::enter().unwrap();
        for attr in [FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS] {
            assert!(!local(&WIN32_FIND_DATAW {
                dwFileAttributes: attr.0 | FILE_ATTRIBUTE_REPARSE_POINT.0,
                ..Default::default()
            }));
        }
        let home = std::env::temp_dir().join(format!("tsuta-drawer-offline-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let photo = home.join("hill.jpg");
        fs::write(&photo, include_bytes!("../assets/hill-small.jpg")).unwrap();
        let name = HSTRING::from(photo.as_os_str());
        unsafe {
            SetFileAttributesW(&name, FILE_ATTRIBUTE_OFFLINE).unwrap();
        }
        let mut drawer = Drawer::default();
        drawer.change(&home, Command::AddToDrawer(vec![photo])).unwrap();
        assert!(!drawer.things[0].missing);
        assert!(drawer.things[0].pictures.is_empty());
        unsafe {
            SetFileAttributesW(&name, FILE_ATTRIBUTE_NORMAL).unwrap();
        }
        drawer.change(&home, Command::RefreshDrawer).unwrap();
        assert_eq!(drawer.things[0].pictures.len(), 1);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_drop_twice_a_vanished_original_and_an_edited_copy() {
        let home = std::env::temp_dir().join(format!("tsuta-drawer-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        let source = home.join("original");
        fs::write(&source, "kept").unwrap();
        let mut drawer = Drawer::default();
        for _ in 0..2 {
            drawer.change(&home, Command::AddToDrawer(vec![source.clone(), source.clone()])).unwrap();
        }
        assert_eq!(drawer.things.len(), 1);
        let other = home.join("moved");
        fs::rename(&source, &other).unwrap();
        assert_eq!(sources(&drawer.things).unwrap_err().kind(), io::ErrorKind::NotFound);
        drawer.change(&home, Command::RefreshDrawer).unwrap();
        assert!(drawer.things[0].missing);
        fs::rename(&other, &source).unwrap();
        for _ in 0..2 {
            drawer.change(&home, Command::AddContent(Content::Text("hello".into()), "test".into())).unwrap();
        }
        assert_eq!(drawer.things.len(), 2);
        drawer.change(&home, Command::OrderThing(2, 0)).unwrap();
        let mut drawer: Drawer = serde_json::from_slice(&serde_json::to_vec(&drawer).unwrap()).unwrap();
        let copy = drawer.things[0].paths[0].clone();
        fs::write(&copy, "edited").unwrap();
        for item in drawer.change(&home, Command::ClearDrawer).unwrap() {
            item.discard(&home)
        }
        assert_eq!(fs::read(&source).unwrap(), b"kept");
        assert_eq!(fs::read(&copy).unwrap(), b"edited");
        fs::remove_dir_all(home).unwrap();
    }
}
