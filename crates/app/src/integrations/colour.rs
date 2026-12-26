//! The icon cache is populated for visible rows in batches. Most folders
//! don't even have the attribute that would make Explorer read desktop.ini.
use super::Reply;
use crate::app::App;
use crate::engine::Event;
use crate::system::{self, colours};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use trellis_files::api::{DriveKind, Entry};
use trellis_words::words;
use tsuta_ui::emblems::Tone;

#[derive(Default)]
pub(super) struct Colours {
    icons: HashMap<PathBuf, (Option<Tone>, u64)>,
    wanted: HashSet<PathBuf>,
    reading: bool,
    generation: u64,
}

impl Colours {
    pub(super) fn received(&mut self, generation: u64, items: Vec<(PathBuf, Option<Tone>)>) {
        self.reading = false;
        if generation == self.generation {
            self.icons.extend(items.into_iter().map(|(path, tone)| (path, (tone, 0))));
        }
    }
}

impl App {
    pub(crate) fn folder_tone(&mut self, folder: &Path, entry: Option<&Entry>) -> Option<Tone> {
        if entry.is_some_and(|entry| !colours::marked(entry.attributes) || entry.online_only || entry.link) {
            return None;
        }
        if let Some((tone, used)) = self.integrations.colours.icons.get_mut(folder) {
            *used = self.frame;
            return *tone;
        }
        if self.drive_of(folder).is_some_and(|d| matches!(d.kind, DriveKind::System | DriveKind::Fixed)) {
            self.integrations.colours.wanted.insert(folder.to_owned());
        }
        None
    }

    pub(crate) fn ask_colours(&mut self) {
        let colours = &mut self.integrations.colours;
        let wanted = std::mem::take(&mut colours.wanted);
        if colours.reading || wanted.is_empty() {
            return;
        }
        if colours.icons.len() > 2048 {
            colours.icons.retain(|_, (_, used)| *used >= self.frame.saturating_sub(180));
        }
        let generation = colours.generation;
        colours.reading = self.engine.ask(move |results| {
            let found: Vec<_> = wanted
                .into_iter()
                .map(|path| {
                    let tone = colours::read(&path);
                    (path, tone)
                })
                .collect();
            let _ = colours::remember(&found);
            results.push(Event::Windows(Reply::Colours(generation, found)));
        });
    }

    pub(crate) fn reset_colours(&mut self) {
        self.integrations.colours.icons.clear();
        self.integrations.colours.generation += 1;
    }

    pub(crate) fn refresh_colours(&mut self, folder: &Path) {
        let colours = &mut self.integrations.colours;
        colours.icons.retain(|path, _| path != folder && path.parent() != Some(folder));
        if colours.reading {
            colours.generation += 1;
        }
    }

    pub(crate) fn change_colours(&mut self, paths: Vec<PathBuf>, tone: Option<Tone>) {
        let count = paths.len();
        if !system::trial()
            && !self.engine.ask(move |results| {
                results.push(Event::Windows(Reply::Changed(colours::change(paths, tone))));
            })
        {
            self.say((words().colour_failed)(count), None, true);
        }
    }
}
