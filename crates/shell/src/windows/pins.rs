//! Programs that keep their place in the bar while they are closed.

use super::{Program, Start, Target};
use crate::store;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub name: String,
    pub target: Target,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub arguments: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
}

impl Pin {
    pub fn of(program: &Program, name: String) -> Option<Pin> {
        Some(Pin {
            name,
            target: Target::of(program)?,
            arguments: String::new(),
            folder: None,
        })
    }

    pub fn start(&self) -> Start {
        Start {
            target: self.target.clone(),
            arguments: self.arguments.clone(),
            folder: self.folder.clone(),
        }
    }

    /// Whether windows of this program belong to the pin.
    pub fn covers(&self, program: &Program) -> bool {
        let key = self.target.key();
        let path = program
            .path
            .as_ref()
            .map(|path| path.to_string_lossy().to_lowercase());
        key == program.key || path == Some(key)
    }
}

/// The list in its file. Every change is written at once.
#[derive(Debug)]
pub struct Pins {
    file: PathBuf,
    list: Vec<Pin>,
}

impl Pins {
    pub fn open(home: &Path) -> Pins {
        let file = home.join("pins.json");
        Pins {
            list: store::load(&file).unwrap_or_default(),
            file,
        }
    }

    /// Whether the user never had any pins here. An empty list on the disk is a choice.
    pub fn is_new(&self) -> bool {
        !self.file.exists()
    }

    /// Begins with these.
    pub fn begin_with(&mut self, pins: Vec<Pin>) -> io::Result<()> {
        self.list = pins;
        self.save()
    }

    pub fn list(&self) -> &[Pin] {
        &self.list
    }

    /// Adds the pin at the end. A program can be pinned once.
    pub fn add(&mut self, pin: Pin) -> io::Result<()> {
        if self
            .list
            .iter()
            .any(|known| known.target == pin.target && known.arguments == pin.arguments)
        {
            return Ok(());
        }
        self.list.push(pin);
        self.save()
    }

    pub fn remove(&mut self, place: usize) -> io::Result<()> {
        if place < self.list.len() {
            self.list.remove(place);
            self.save()?;
        }
        Ok(())
    }

    /// Moves a pin to another place, the others close up.
    pub fn move_to(&mut self, from: usize, to: usize) -> io::Result<()> {
        if from >= self.list.len() || from == to {
            return Ok(());
        }
        let pin = self.list.remove(from);
        self.list.insert(to.min(self.list.len()), pin);
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        store::save(&self.file, &self.list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestFolder;

    fn pin(name: &str) -> Pin {
        let program = Program::new(Some(format!(r"C:\Tools\{name}.exe").into()), None);
        Pin::of(&program, name.into()).unwrap()
    }

    #[test]
    fn pins_keep_their_order_on_the_disk() {
        let folder = TestFolder::new("pins");
        let mut pins = Pins::open(&folder.0);
        assert!(pins.is_new());
        pins.begin_with(Vec::new()).unwrap();
        assert!(!Pins::open(&folder.0).is_new());
        for name in ["a", "b", "c", "a"] {
            pins.add(pin(name)).unwrap();
        }
        pins.move_to(2, 0).unwrap();
        pins.remove(2).unwrap();
        pins.remove(9).unwrap();
        let names: Vec<_> = Pins::open(&folder.0)
            .list()
            .iter()
            .map(|pin| pin.name.clone())
            .collect();
        assert_eq!(names, ["c", "a"]);
    }

    #[test]
    fn a_pin_finds_the_windows_of_its_program() {
        let named = Program::new(Some(r"c:\tools\A.EXE".into()), Some("Tools.A".into()));
        assert!(pin("a").covers(&named));
        assert!(!pin("b").covers(&named));
    }
}
