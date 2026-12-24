//! The list of program windows and what changes in it.

use super::Program;
use crate::WindowId;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub window: WindowId,
    pub process: u32,
    pub program: Arc<Program>,
    pub title: Arc<str>,
    pub minimized: bool,
    /// The program asks for attention.
    pub flashing: bool,
    /// Stands on the virtual desktop that is shown now.
    pub here: bool,
    /// The number of the monitor, see Monitor.
    pub monitor: isize,
}

/// An action that a program or Windows did not allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Bring,
    Minimize,
    Close,
    Start,
}

#[derive(Clone, Debug)]
pub enum WindowChange {
    Opened(Entry),
    Changed(Entry),
    Closed(WindowId),
    /// The window that takes the keyboard now, or none of the list.
    Active(Option<WindowId>),
    /// All windows that were there at the start are in the list.
    Ready,
    /// Usually because the program runs as administrator. A start has no window.
    Refused {
        window: Option<WindowId>,
        action: Action,
    },
}

/// Windows in the order in which they were opened.
#[derive(Clone, Debug, Default)]
pub struct List {
    pub entries: Vec<Entry>,
    pub active: Option<WindowId>,
}

/// The windows of one program.
#[derive(Clone, Debug)]
pub struct Group<'a> {
    pub program: Arc<Program>,
    pub windows: Vec<&'a Entry>,
}

impl List {
    pub fn get(&self, window: WindowId) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.window == window)
    }

    /// One group per program, in the order in which the programs came.
    pub fn groups(&self) -> Vec<Group<'_>> {
        let mut groups: Vec<Group> = Vec::new();
        for entry in &self.entries {
            match groups
                .iter_mut()
                .find(|group| group.program.key == entry.program.key)
            {
                Some(group) => group.windows.push(entry),
                None => groups.push(Group {
                    program: entry.program.clone(),
                    windows: vec![entry],
                }),
            }
        }
        groups
    }

    pub(super) fn put(&mut self, entry: Entry) -> Option<WindowChange> {
        let Some(known) = self
            .entries
            .iter_mut()
            .find(|known| known.window == entry.window)
        else {
            self.entries.push(entry.clone());
            return Some(WindowChange::Opened(entry));
        };
        if *known == entry {
            return None;
        }
        *known = entry.clone();
        Some(WindowChange::Changed(entry))
    }

    pub(super) fn remove(&mut self, window: WindowId) -> Option<WindowChange> {
        let place = self
            .entries
            .iter()
            .position(|entry| entry.window == window)?;
        self.entries.remove(place);
        Some(WindowChange::Closed(window))
    }

    /// Looking at a window also answers its call for attention.
    pub(super) fn activate(&mut self, window: Option<WindowId>) -> Vec<WindowChange> {
        let window = window.filter(|window| self.get(*window).is_some());
        let mut changes = Vec::new();
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| Some(entry.window) == window && entry.flashing)
        {
            entry.flashing = false;
            changes.push(WindowChange::Changed(entry.clone()));
        }
        if self.active != window {
            self.active = window;
            changes.push(WindowChange::Active(window));
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(window: isize, key: &str) -> Entry {
        Entry {
            window: WindowId(window),
            process: 1,
            program: Arc::new(Program::new(None, Some(key.into()))),
            title: "a".into(),
            minimized: false,
            flashing: false,
            here: true,
            monitor: 0,
        }
    }

    #[test]
    fn only_real_changes_are_told() {
        let mut list = List::default();
        assert!(matches!(
            list.put(entry(1, "a")),
            Some(WindowChange::Opened(_))
        ));
        assert!(list.put(entry(1, "a")).is_none());
        let changed = Entry {
            minimized: true,
            ..entry(1, "a")
        };
        assert!(matches!(list.put(changed), Some(WindowChange::Changed(_))));
        assert!(list.remove(WindowId(2)).is_none());
        assert!(matches!(
            list.remove(WindowId(1)),
            Some(WindowChange::Closed(WindowId(1)))
        ));
    }

    #[test]
    fn a_window_stops_flashing_when_it_is_used() {
        let mut list = List::default();
        list.put(Entry {
            flashing: true,
            ..entry(1, "a")
        });
        assert_eq!(list.activate(Some(WindowId(1))).len(), 2);
        assert!(!list.entries[0].flashing);
        assert!(list.activate(Some(WindowId(1))).is_empty());
        assert!(matches!(
            list.activate(Some(WindowId(9)))[..],
            [WindowChange::Active(None)]
        ));
    }

    #[test]
    fn windows_of_one_program_stand_together() {
        let mut list = List::default();
        for (window, key) in [(1, "a"), (2, "b"), (3, "a")] {
            list.put(entry(window, key));
        }
        let groups = list.groups();
        let numbers: Vec<Vec<isize>> = groups
            .iter()
            .map(|group| group.windows.iter().map(|entry| entry.window.0).collect())
            .collect();
        assert_eq!(numbers, [vec![1, 3], vec![2]]);
    }
}
