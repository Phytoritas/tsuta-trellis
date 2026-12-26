//! Read-only view of a program's Jump List. ICustomDestinationList builds lists
//! but cannot enumerate one. Never begin or commit a list for another program.

mod format;
mod link;

use super::{Program, Start, Target, recent};
use crate::pump::Apartment;
use crate::text::{taken, wide};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{FOLDERID_Recent, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::PCWSTR;

const MAX_FILE: usize = 8 * 1024 * 1024;
pub const LIMIT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Group {
    Pinned,
    Recent,
    Category(String),
    Tasks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    File(PathBuf),
    Task(Start),
}

#[derive(Debug, Clone)]
pub struct Jump {
    pub group: Group,
    pub name: String,
    pub action: Action,
}

pub fn file_icons(
    paths: impl Iterator<Item = (usize, PathBuf)>,
    side: u32,
) -> Vec<(usize, crate::Picture)> {
    let _apartment = Apartment::single();
    paths
        .take(LIMIT)
        .filter_map(|(index, path)| Some((index, super::icon_of(path, side).ok()?)))
        .collect()
}

/// For a worker. Even a file on a disconnected drive cannot hold up the menu.
pub fn list(program: &Program) -> Vec<Jump> {
    let _apartment = Apartment::single();
    let Some(id) = recent::list_id(program) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None) }
        .ok()
        .and_then(taken)
        .map(PathBuf::from);
    if let Some(folder) = folder {
        let key = format::file_id(&id);
        let file = |kind: &str| {
            let path = folder
                .join(format!("{kind}Destinations"))
                .join(format!("{key}.{kind}Destinations-ms"));
            read(&path)
        };
        if let Some(bytes) = file("Automatic") {
            rows.extend(pinned(&bytes, program).unwrap_or_default());
        }
        if let Some(bytes) = file("Custom")
            && let Some(groups) = format::custom(&bytes)
        {
            for category in groups {
                let group = category.name.map_or(Group::Tasks, Group::Category);
                rows.extend(
                    category
                        .links
                        .into_iter()
                        .filter_map(|bytes| link::load(bytes, program, group.clone()))
                        .take(LIMIT),
                );
            }
        }
    }
    rows.extend(
        recent::read(&id)
            .unwrap_or_default()
            .into_iter()
            .map(|item| Jump {
                group: Group::Recent,
                name: item.name,
                action: Action::File(item.path),
            }),
    );
    ordered(rows)
}

/// Save a little space for actions even if the program has a long history.
fn ordered(mut rows: Vec<Jump>) -> Vec<Jump> {
    rows.sort_by_key(|row| match row.group {
        Group::Pinned => 0,
        Group::Recent => 1,
        Group::Category(_) => 2,
        Group::Tasks => 3,
    });
    let mut files = std::collections::HashSet::new();
    rows.retain(|row| match &row.action {
        Action::File(path) => {
            path.is_absolute() && files.insert(path.to_string_lossy().to_lowercase())
        }
        Action::Task(_) => true,
    });
    let tasks = rows
        .iter()
        .filter(|row| row.group == Group::Tasks)
        .count()
        .min(3);
    let categories = rows
        .iter()
        .filter(|row| matches!(row.group, Group::Category(_)))
        .count()
        .min(2);
    let mut output = Vec::new();
    for row in rows {
        let spare = match row.group {
            Group::Pinned | Group::Tasks => 0,
            Group::Recent => tasks + categories,
            Group::Category(_) => tasks,
        };
        if output.len() < LIMIT - spare {
            output.push(row);
        }
    }
    output
}

fn read(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_FILE).then_some(bytes)
}

const READ: STGM = STGM(STGM_READ.0 | STGM_SHARE_EXCLUSIVE.0);

/// Open a bounded snapshot as compound storage. No lock on Explorer's copy.
fn pinned(bytes: &[u8], program: &Program) -> Option<Vec<Jump>> {
    if !bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]) {
        return None;
    }
    let storage = unsafe {
        let memory = CreateILockBytesOnHGlobal(None, true).ok()?;
        let mut written = 0;
        memory
            .WriteAt(
                0,
                bytes.as_ptr().cast(),
                bytes.len() as u32,
                Some(&mut written),
            )
            .ok()?;
        if written as usize != bytes.len() {
            return None;
        }
        StgOpenStorageOnILockBytes(&memory, None, READ, None, None).ok()?
    };
    let streams = format::pins(&stream(&storage, "DestList", MAX_FILE)?)?;
    let row = |number| {
        let bytes = stream(&storage, &format!("{number:x}"), format::MAX_LINK)?;
        link::load(format::standalone_link(&bytes)?, program, Group::Pinned)
    };
    Some(streams.into_iter().take(LIMIT).filter_map(row).collect())
}

fn stream(storage: &IStorage, name: &str, limit: usize) -> Option<Vec<u8>> {
    unsafe {
        let stream = storage
            .OpenStream(PCWSTR(wide(name).as_ptr()), None, READ, 0)
            .ok()?;
        let mut info = STATSTG::default();
        stream.Stat(&mut info, STATFLAG_NONAME).ok()?;
        if info.cbSize == 0 || info.cbSize > limit as u64 {
            return None;
        }
        let mut bytes = vec![0; info.cbSize as usize];
        let mut count = 0;
        stream
            .Read(
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
                Some(&mut count),
            )
            .ok()
            .ok()?;
        (count as usize == bytes.len()).then_some(bytes)
    }
}

#[cfg(test)]
mod tests;
