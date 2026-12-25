//! A single pattern for the selection. Only the checked preview can be sent to the write engine.
use crate::app::{App, Asked, Chosen, Mods, Purpose};
use crate::engine::Event;
use crate::text_field::TextField;
use std::sync::Arc;
use trellis_actions::naming::{self, Pattern, Planned, Subject};
use trellis_words::words;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Number,
    Replace,
    Keep,
    Other,
    Apply,
    Cancel,
}

pub struct Names {
    subjects: Arc<[Subject]>,
    pub replace: bool,
    pub keep: bool,
    pub second: bool,
    pub other: TextField,
    pub first: usize,
    pub rows: usize,
    pub plan: Vec<Planned>,
    pub changed: usize,
    pub problem: Option<usize>,
    pub checking: bool,
    pub unavailable: bool,
    pattern: Option<Pattern>,
}

impl Names {
    fn new(items: Vec<Chosen>) -> Names {
        let subjects = items
            .into_iter()
            .map(|item| Subject { path: item.path, folder: item.folder, time: item.created.map_or(0, |time| time.0) })
            .collect();
        Names {
            subjects,
            replace: false,
            keep: true,
            second: false,
            other: TextField::new(""),
            first: 0,
            rows: 1,
            plan: Vec::new(),
            changed: 0,
            problem: None,
            checking: false,
            unavailable: false,
            pattern: None,
        }
    }

    fn pattern(&self, text: &str) -> Pattern {
        let mut pattern = if self.replace {
            let other = self.other.text();
            let (find, put) = if self.second { (other, text) } else { (text, other) };
            Pattern::replace(find, put, false)
        } else {
            Pattern::typed(text, self.subjects.len())
        };
        pattern.keep_extension = self.keep;
        pattern
    }

    pub fn len(&self) -> usize {
        self.subjects.len()
    }
    pub fn is_empty(&self) -> bool {
        self.subjects.is_empty()
    }
    pub fn valid(&self) -> bool {
        !self.checking && !self.unavailable && self.problem.is_none() && self.changed > 0
    }

    pub fn scroll(&mut self, rows: isize) {
        self.first = self.first.saturating_add_signed(rows).min(self.plan.len().saturating_sub(self.rows));
    }

    pub fn message(&self) -> String {
        if self.unavailable {
            return words().check_failed.into();
        }
        if self.checking {
            return words().preparing.into();
        }
        if let Some(index) = self.problem {
            let item = &self.plan[index];
            let why = if item.problem == Some(naming::Problem::Invalid) { words().invalid_name } else { words().name_taken };
            return format!("{}  ·  {why}", item.name.to_string_lossy());
        }
        if self.replace { words().replace_hint } else { words().number_hint }.into()
    }
}

impl App {
    pub(crate) fn begin_names(&mut self, items: Vec<Chosen>) {
        self.edit(Purpose::Names, TextField::new(""));
        self.batch = Some(Box::new(Names::new(items)));
        self.check_names();
    }

    /// One check at a time even on a slow share. Superseded checks never enable Apply.
    pub(crate) fn check_names(&mut self) {
        let (Some(names), Some(edit)) = (&mut self.batch, &self.editing) else { return };
        let pattern = names.pattern(edit.field.text());
        if names.checking {
            return;
        }
        if names.pattern.as_ref() == Some(&pattern) {
            names.unavailable = false;
            return;
        }
        let subjects = names.subjects.clone();
        let field = edit.id;
        names.checking = self.engine.ask(move |results| {
            let plan = naming::plan(&subjects, &pattern, |path| {
                !std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            });
            results.push(Event::Names { field, pattern, plan });
        });
        names.unavailable = !names.checking;
    }

    pub(crate) fn names_checked(&mut self, field: u64, pattern: Pattern, plan: Vec<Planned>) {
        let (Some(names), Some(edit)) = (&mut self.batch, &self.editing) else { return };
        if field != edit.id {
            return;
        }
        names.checking = false;
        if names.pattern(edit.field.text()) != pattern {
            self.check_names();
            return;
        }
        names.problem = plan.iter().position(|item| item.problem.is_some());
        names.changed = plan.iter().filter(|item| item.changed()).count();
        names.pattern = Some(pattern);
        names.plan = plan;
    }

    pub(crate) fn names_button(&mut self, button: Button) {
        let (Some(names), Some(edit)) = (&mut self.batch, &mut self.editing) else { return };
        self.dirty = true;
        match button {
            Button::Apply => {
                if names.unavailable {
                    self.check_names();
                    return;
                }
                if !names.valid() || Some(&names.pattern(edit.field.text())) != names.pattern.as_ref() {
                    return;
                }
                let count = names.changed;
                if let Some(request) = naming::request(&names.plan) {
                    self.cancel_editing();
                    self.ask(request, Asked { count, ..Asked::default() });
                }
                return;
            }
            Button::Cancel => {
                self.cancel_editing();
                return;
            }
            Button::Keep => names.keep = !names.keep,
            Button::Other if names.replace => {
                edit.field.settle();
                std::mem::swap(&mut edit.field, &mut names.other);
                names.second = !names.second;
            }
            Button::Replace | Button::Number => {
                let replace = button == Button::Replace;
                if names.replace == replace {
                    return;
                }
                names.replace = replace;
                names.second = false;
                names.other = TextField::new("");
                edit.field = TextField::new("");
            }
            _ => return,
        }
        if button != Button::Keep {
            self.fields += 1;
            edit.id = self.fields;
            edit.since = self.now;
            names.checking = false;
            self.requests.push(crate::app::Request::EndComposition);
        }
        self.check_names();
    }

    pub(crate) fn names_key(&mut self, key: VIRTUAL_KEY, mods: Mods, repeat: bool) -> bool {
        let Some(names) = self.batch.as_mut() else { return false };
        let button = match key {
            VK_ESCAPE => Button::Cancel,
            VK_RETURN if repeat || self.editing.as_ref().is_some_and(|edit| edit.field.composing().is_some()) => return true,
            VK_RETURN => Button::Apply,
            VK_R if mods.ctrl => {
                if names.replace {
                    Button::Number
                } else {
                    Button::Replace
                }
            }
            VK_E if mods.ctrl => Button::Keep,
            VK_TAB if names.replace => Button::Other,
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                let step = if matches!(key, VK_PRIOR | VK_NEXT) { names.rows as isize } else { 1 };
                names.scroll(if matches!(key, VK_UP | VK_PRIOR) { -step } else { step });
                return true;
            }
            _ => return self.field_key(key, mods),
        };
        if !repeat {
            self.names_button(button);
        }
        true
    }
}
