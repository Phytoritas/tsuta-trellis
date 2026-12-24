//! The windows of all programs, and what can be done with them.

mod act;
mod list;
mod looks;
mod pins;
mod program;
mod recent;
mod rules;
mod start;
mod thumbnail;
mod tracker;

pub use list::{Action, Entry, Group, List, WindowChange};
pub use looks::Look;
pub use pins::{Pin, Pins};
pub use program::Program;
pub use recent::Recent;
pub use start::{Start, Target};
pub use thumbnail::Thumbnail;

pub(crate) use program::{Process, process_of};
pub(crate) use recent::recent_of;
pub(crate) use rules::{Cloak, Facts, seen_frame};
pub(crate) use start::start_now;
pub(crate) use tracker::{Tracker, title, top_windows};

use crate::errands::Errands;
use crate::pump::{Pump, lock};
use crate::{Event, Sink, Trouble, WindowId};
use std::sync::{Arc, Mutex};

pub struct Windows {
    list: Arc<Mutex<List>>,
    sink: Sink,
    acts: Errands,
    looks: Errands,
    _tracker: Pump<Tracker>,
}

impl Windows {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<Windows> {
        let list = Arc::<Mutex<List>>::default();
        let own = sink.clone();
        let tell = Box::new(move |change| own(Event::Windows(change)));
        let tracker = Tracker::start(list.clone(), tell, trouble)?;
        let (acts, looks) = (
            Errands::new("window actions"),
            Errands::new("program icons"),
        );
        Ok(Windows {
            list,
            sink,
            acts,
            looks,
            _tracker: tracker,
        })
    }

    /// The windows as they are now.
    pub fn list(&self) -> List {
        lock(&self.list).clone()
    }

    /// Brings the window to the front, also out of the taskbar.
    pub fn bring(&self, window: WindowId) {
        self.act(Action::Bring, window);
    }

    pub fn minimize(&self, window: WindowId) {
        self.act(Action::Minimize, window);
    }

    /// Asks the program to close its window. It may ask the user first.
    pub fn close(&self, window: WindowId) {
        self.act(Action::Close, window);
    }

    fn act(&self, action: Action, window: WindowId) {
        let sink = self.sink.clone();
        self.acts.run(move || {
            if act::carry_out(action, window.handle()).is_err() {
                sink(Event::Windows(WindowChange::Refused {
                    window: Some(window),
                    action,
                }));
            }
        });
    }

    /// Starts a program or opens a file or a folder with the program that belongs to it.
    pub fn start_program(&self, start: Start) {
        let sink = self.sink.clone();
        self.acts.run(move || {
            if start_now(&start).is_err() {
                sink(Event::Windows(WindowChange::Refused {
                    window: None,
                    action: Action::Start,
                }));
            }
        });
    }

    /// The name and the icon of a program, with the side of the icon in pixels. The answer comes on a worker.
    /// A window helps when the program itself has no icon.
    pub fn look(
        &self,
        program: Arc<Program>,
        window: Option<WindowId>,
        side: u32,
        answer: impl FnOnce(Look) + Send + 'static,
    ) {
        self.looks
            .run(move || answer(looks::look(&program, window.map(WindowId::handle), side)));
    }

    /// Files that were used with the program lately, newest first. The answer comes on a worker.
    pub fn recent(&self, program: Arc<Program>, answer: impl FnOnce(Vec<Recent>) + Send + 'static) {
        self.looks.run(move || answer(recent_of(&program)));
    }
}

#[cfg(test)]
pub(crate) mod tests;
