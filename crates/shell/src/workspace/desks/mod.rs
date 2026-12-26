//! Desks that were put away. Trellis comes back exactly, folders of Explorer and documents of Office as far as
//! Windows tells what is open, and every other program at least starts and gets its place.

mod lay;
mod look;
mod model;
pub(crate) use look::path_of;

pub use model::{Certainty, Desk, DeskWindow, Place, Stand, What};

use crate::errands::Errands;
use crate::pump::lock;
use crate::store;
use crate::workspace::link::TrellisLink;
use crate::{Event, Sink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ANSWER: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The window is open and stands where it was.
    Placed,
    /// It is open, but Windows did not let us move it.
    Refused,
    /// It was started, but no window appeared that fits.
    NotSeen,
    /// The file is gone or the program does not start.
    Failed,
}

#[derive(Clone, Debug)]
pub enum DeskChange {
    /// A desk was put away or changed.
    Saved(Desk),
    /// It could not be written to the disk.
    NotSaved(Desk),
    /// All desks, newest first.
    All(Vec<Desk>),
    Window {
        desk: u64,
        index: usize,
        outcome: Outcome,
    },
    /// Nothing more will happen for this desk.
    LaidOut { desk: u64 },
}

pub struct Desks {
    folder: PathBuf,
    sink: Sink,
    errands: Errands,
    trellis: Arc<Mutex<Option<Arc<Mutex<TrellisLink>>>>>,
}

impl Desks {
    pub(crate) fn new(home: &Path, sink: Sink) -> Desks {
        Desks {
            folder: home.join("desks"),
            sink,
            errands: Errands::new("desks"),
            trellis: Arc::default(),
        }
    }

    pub(crate) fn use_link(&self, link: Option<Arc<Mutex<TrellisLink>>>) {
        *lock(&self.trellis) = link;
    }

    /// Remembers all windows of the current desktop. They stay open, so the program closes them itself when the
    /// user wants an empty desk.
    pub fn put_away(&self, name: String, note: String) {
        let (sink, folder, trellis) =
            (self.sink.clone(), self.folder.clone(), self.trellis.clone());
        self.errands.run(move || {
            let link = lock(&trellis).clone();
            let answer = link.map(|link| lock(&link).ask_windows());
            let windows = answer
                .and_then(|answer| answer.recv_timeout(ANSWER).ok())
                .unwrap_or_default();
            let since = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let desk = Desk {
                id: since.as_millis() as u64,
                name,
                note,
                windows: look::windows_now(&windows),
            };
            sink(Event::Desk(write(&folder, desk)));
        });
    }

    /// Writes a changed name, note or list of windows.
    pub fn save(&self, desk: Desk) {
        let (sink, folder) = (self.sink.clone(), self.folder.clone());
        self.errands
            .run(move || sink(Event::Desk(write(&folder, desk))));
    }

    pub fn load(&self) {
        let (sink, folder) = (self.sink.clone(), self.folder.clone());
        self.errands
            .run(move || sink(Event::Desk(DeskChange::All(all(&folder)))));
    }

    pub fn remove(&self, desk: u64) {
        let (sink, folder) = (self.sink.clone(), self.folder.clone());
        self.errands.run(move || {
            let _ = std::fs::remove_file(file(&folder, desk));
            sink(Event::Desk(DeskChange::All(all(&folder))));
        });
    }

    /// Opens the chosen windows and puts them where they were. The numbers count the windows of the desk.
    pub fn lay_out(&self, desk: Desk, chosen: Vec<usize>) {
        let (sink, trellis) = (self.sink.clone(), self.trellis.clone());
        self.errands.run(move || {
            let link = lock(&trellis).clone();
            lay::lay_out(&desk, &chosen, link.as_deref(), &|change| {
                sink(Event::Desk(change))
            });
        });
    }
}

fn file(folder: &Path, desk: u64) -> PathBuf {
    folder.join(format!("{desk}.json"))
}

fn write(folder: &Path, desk: Desk) -> DeskChange {
    match store::save(&file(folder, desk.id), &desk) {
        Ok(()) => DeskChange::Saved(desk),
        Err(_) => DeskChange::NotSaved(desk),
    }
}

fn all(folder: &Path) -> Vec<Desk> {
    let files = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path());
    let json = files.filter(|file| file.extension().is_some_and(|ending| ending == "json"));
    let mut desks: Vec<Desk> = json.filter_map(|file| store::load(&file)).collect();
    desks.sort_by_key(|desk| std::cmp::Reverse(desk.id));
    desks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestFolder;

    #[test]
    fn desks_come_newest_first() {
        let home = TestFolder::new("desks");
        let folder = home.0.join("desks");
        for id in [1, 3, 2] {
            let desk = Desk {
                id,
                name: id.to_string(),
                note: String::new(),
                windows: Vec::new(),
            };
            assert!(matches!(write(&folder, desk), DeskChange::Saved(_)));
        }
        std::fs::write(folder.join("broken.json"), "{").unwrap();
        assert_eq!(
            all(&folder).iter().map(|desk| desk.id).collect::<Vec<_>>(),
            [3, 2, 1]
        );
    }
}
