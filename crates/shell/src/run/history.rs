//! Windows seeds the list once. Removing even the last command must leave a saved, empty list.
use crate::{keys, pump::lock, store};
use std::io;
use std::path::Path;
use std::sync::Mutex;

const LIMIT: usize = 26;
const RUN_MRU: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU";

pub enum Change<'a> {
    Read,
    Ran(&'a str),
    Remove(&'a str),
}

#[derive(Debug, Default)]
pub struct History {
    pub commands: Vec<String>,
    /// Two background operations can arrive at the pane in reverse order.
    pub revision: u64,
}

fn imported(read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let letters = read("MRUList").unwrap_or_default();
    let mut entries = Vec::new();
    for letter in letters.chars().filter(char::is_ascii_lowercase).take(LIMIT) {
        if let Some(line) = read(&letter.to_string()) {
            let text = line.strip_suffix(r"\1").unwrap_or(&line).trim();
            if !text.is_empty()
                && !text.chars().any(char::is_control)
                && !entries.iter().any(|s| s == text)
            {
                entries.push(text.to_owned());
            }
        }
    }
    entries
}

fn update(commands: &mut Vec<String>, change: Change) {
    match change {
        Change::Read => {}
        Change::Ran(text) => {
            commands.retain(|s| s != text);
            commands.insert(0, text.to_owned());
        }
        Change::Remove(text) => commands.retain(|s| s != text),
    }
    commands.truncate(LIMIT);
}

pub fn history(home: &Path, change: Change) -> io::Result<History> {
    at(&home.join("run.json"), change, || {
        imported(|name| keys::value(RUN_MRU, name))
    })
}

fn at(file: &Path, change: Change, initial: impl FnOnce() -> Vec<String>) -> io::Result<History> {
    static REVISION: Mutex<u64> = Mutex::new(0);
    let mut revision = lock(&REVISION);
    let (mut commands, new) = match std::fs::read(file) {
        Ok(bytes) => (serde_json::from_slice::<Vec<String>>(&bytes)?, false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (initial(), true),
        Err(error) => return Err(error),
    };
    let write = new || !matches!(change, Change::Read) || commands.len() > LIMIT;
    update(&mut commands, change);
    if write {
        store::save(file, &commands)?;
    }
    *revision += 1;
    Ok(History {
        commands,
        revision: *revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_seed_follows_the_letter_order_and_is_never_reimported() {
        let folder = store::TestFolder::new("run-history");
        let file = folder.0.join("run.json");
        let seed = || {
            imported(|key| {
                Some(
                    match key {
                        "MRUList" => "c!bac",
                        "a" => r"editor\1",
                        "c" => r"D:\사진\1\1",
                        _ => return None,
                    }
                    .to_owned(),
                )
            })
        };
        let first = at(&file, Change::Read, seed).unwrap();
        assert_eq!(first.commands, [r"D:\사진\1", "editor"]);
        let next = |change| at(&file, change, || panic!("already seeded")).unwrap();
        for command in &first.commands {
            assert!(next(Change::Remove(command)).revision > first.revision);
        }
        assert!(next(Change::Read).commands.is_empty());
        let mut many: Vec<_> = (0..30).map(|i| format!("file {i}")).collect();
        update(&mut many, Change::Ran("file 4"));
        assert_eq!(many.len(), LIMIT);
        assert_eq!(&many[..3], ["file 4", "file 0", "file 1"]);
        assert_eq!(many.last().unwrap(), "file 25");
        std::fs::write(&file, b"broken").unwrap();
        assert!(at(&file, Change::Read, seed).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"broken");
    }
}
