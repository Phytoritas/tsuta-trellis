//! The icon cache is populated for visible rows in batches. Most folders
//! don't even have the attribute that would make Explorer read desktop.ini.
use super::Reply;
use crate::app::App;
use crate::engine::Event;
use crate::system::{self, colours};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use trellis_files::api::{DriveKind, Entry};
use trellis_words::words;
use tsuta_ui::emblems::Tone;

#[derive(Default)]
pub(super) struct Colours {
    icons: HashMap<PathBuf, (Option<Tone>, u64)>,
    wanted: HashSet<PathBuf>,
    reading: bool,
    generation: u64,
    /// The colour chosen in Tsuta Win for all folders, and when that was read.
    usual: Option<Tone>,
    settled: Option<SystemTime>,
}

impl Colours {
    pub(super) fn received(&mut self, generation: u64, items: Vec<(PathBuf, Option<Tone>)>) {
        self.reading = false;
        if generation == self.generation {
            self.icons.extend(items.into_iter().map(|(path, tone)| (path, (tone, 0))));
        }
    }
}

fn tone_in(settings: &[u8]) -> Option<Tone> {
    #[derive(serde::Deserialize)]
    struct Settings {
        folder_icons: Option<Tone>,
    }
    serde_json::from_slice::<Settings>(settings).ok()?.folder_icons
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

    /// Of a folder without a colour of its own.
    pub(crate) fn usual_tone(&self) -> Tone {
        self.integrations.colours.usual.unwrap_or(Tone::Jade)
    }

    /// Folders look here as they do in Windows. The choice may have changed while another window was in front.
    pub(crate) fn see_usual_tone(&mut self) {
        let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|_| !system::trial()) else { return };
        let file = Path::new(&local).join(r"Tsuta Win\settings.json");
        let settled = std::fs::metadata(&file).and_then(|about| about.modified()).ok();
        let colours = &mut self.integrations.colours;
        if settled == colours.settled {
            return;
        }
        colours.settled = settled;
        let chosen = std::fs::read(file).ok().and_then(|bytes| tone_in(&bytes));
        self.dirty |= chosen != colours.usual;
        colours.usual = chosen;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_read_among_other_settings() {
        assert_eq!(tone_in(br#"{"theme":"dark","folder_icons":"plum"}"#), Some(Tone::Plum));
        for other in [&br#"{"folder_icons":null}"#[..], br#"{"theme":"dark"}"#, br#"{"folder_icons":"mauve"}"#, b""] {
            assert_eq!(tone_in(other), None);
        }
    }
}
