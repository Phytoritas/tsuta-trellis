//! The drawer refers to originals. Only things without a file get a private copy.
use crate::{state::Command, words};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use trellis_files::api::Picture;
use tsuta_shell::system::clipboard::Content;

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

impl Thing {
    pub(crate) fn refresh(&mut self) {
        self.missing = self.paths.iter().any(|path| !path.exists());
        self.pictures = self
            .paths
            .iter()
            .filter(|p| photo(p))
            .take(3)
            .filter_map(|path| {
                if fs::metadata(path).ok()?.len() > 32 << 20 {
                    return None;
                }
                let p = tsuta_shell::Picture::decode(&fs::read(path).ok()?, 112).ok()?;
                Some(Arc::new(Picture { width: p.width, height: p.height, pixels: p.pixels.to_vec() }))
            })
            .collect();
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
        if self.paths.as_slice() == std::slice::from_ref(&path) && fs::read(&path).is_ok_and(|bytes| stamp(&bytes) == expected) {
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
            Command::AddToDrawer(paths) => self.add_files(paths, String::new())?,
            Command::AddContent(Content::Files(paths), source) => self.add_files(paths.to_vec(), source)?,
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

    fn add_files(&mut self, paths: Vec<PathBuf>, source: String) -> io::Result<()> {
        let mut fresh = Vec::new();
        for path in paths {
            if !path.is_absolute() || path.file_name().is_none() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if !self.things.iter().flat_map(|t| &t.paths).chain(&fresh).any(|p| same(p, &path)) {
                fs::metadata(&path)?;
                fresh.push(path);
            }
        }
        let grouped = fresh.len() > 1 && fresh.iter().all(|p| photo(p)) && fresh.iter().all(|p| p.parent() == fresh[0].parent());
        let mut paths = fresh.into_iter();
        while let Some(path) = paths.next() {
            let kind = if path.is_dir() {
                Kind::Folder
            } else if photo(&path) {
                Kind::Picture
            } else {
                Kind::File
            };
            let from =
                if source.is_empty() { path.parent().unwrap_or(&path).to_string_lossy().into_owned() } else { source.clone() };
            let title = if grouped {
                format!("{} {}", words::drawer_picture(), paths.len() + 1)
            } else {
                path.file_name().unwrap_or_default().to_string_lossy().into_owned()
            };
            let mut item = self.make(kind, title, from);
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
        if self
            .things
            .iter()
            .filter(|t| t.stamp == Some(fingerprint))
            .any(|t| t.paths.first().and_then(|p| fs::read(p).ok()).is_some_and(|b| b == *bytes))
        {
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
    let mut paths = Vec::new();
    for path in things.iter().flat_map(|item| &item.paths) {
        fs::metadata(path)?;
        paths.push(path.clone());
    }
    if paths.is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(paths)
}

/// Everything that is still there, and whether something is gone.
pub(crate) fn available(things: &[Thing]) -> io::Result<(Vec<PathBuf>, bool)> {
    let all = things.iter().flat_map(|item| &item.paths);
    let (paths, gone): (Vec<_>, Vec<_>) = all.cloned().partition(|path| fs::metadata(path).is_ok());
    if paths.is_empty() { Err(io::ErrorKind::NotFound.into()) } else { Ok((paths, !gone.is_empty())) }
}

#[cfg(test)]
mod tests {
    use super::*;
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
