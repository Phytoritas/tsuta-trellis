//! Only a previously used calendar or opening the settings pane starts the worker.

use super::{Engines, News};
use crate::calendars::{Action, Delivery};
use crate::engine::Reply;
use crate::state::{Copied, State, What};
use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use tsuta_agenda::Agenda;
use tsuta_shell::{
    Event,
    system::clipboard::{self, Content},
};

/// The shell reports a copy independently of a paste. Wait until the form closes to
/// show new clips, and remember which of them were keys even if the report arrives late.
#[derive(Default)]
pub(super) struct KeyClips {
    pub(super) taking: bool,
    pub(super) waiting: Option<Arc<[clipboard::Clip]>>,
    hasher: RandomState,
    hidden: HashSet<u64>,
    longest: usize,
}

impl KeyClips {
    fn hide(&mut self, text: &str, state: &mut State, reply: &mut Reply) {
        let key = text.trim();
        if key.is_empty() {
            return;
        }
        self.longest = self.longest.max(text.len());
        self.hidden.insert(self.hasher.hash_one(key));
        // This copy might predate the form.
        let count = state.clips.len();
        state.clips.retain(|clip| match clip.kind {
            Copied::Text | Copied::Link => clip.words.trim() != key,
            Copied::Colour(_) => clip.title.trim() != key,
            _ => true,
        });
        if state.clips.len() != count {
            reply.change(What::Clips);
        }
    }

    pub(super) fn shows(&self, content: &Content) -> bool {
        let text = match content {
            Content::Text(text) | Content::Link { address: text, .. } | Content::Colour { text, .. } => text,
            _ => return true,
        };
        if self.hidden.is_empty() {
            return true;
        }
        let key = text.trim();
        key.len() > self.longest || !self.hidden.contains(&self.hasher.hash_one(key))
    }
}

impl Engines {
    pub(super) fn start_agenda(&mut self) {
        self.agenda.get_or_insert_with(|| {
            let post = self.post.clone();
            Agenda::start(self.home.clone(), Arc::new(move |news| post.put(News::Calendar(news))))
        });
    }

    pub(super) fn calendar_action(&mut self, action: Action, state: &mut State, reply: &mut Reply) {
        let Some(agenda) = &self.agenda else { return };
        match action {
            Action::TakingKeys(taking) => {
                self.key_clips.taking = taking;
                if !taking && let Some(clips) = self.key_clips.waiting.take() {
                    self.shell_news(state, Event::Clipboard(clips), reply);
                }
            }
            Action::KeyPasted(key) => self.key_clips.hide(&key.0, state, reply),
            Action::Register(s, keys) => {
                self.key_clips.hide(&keys.0.id, state, reply);
                self.key_clips.hide(&keys.0.secret, state, reply);
                agenda.set_keys(s, Some(keys.0));
            }
            Action::Forget(s) => agenda.set_keys(s, None),
            Action::Connect(s) => agenda.connect(s),
            Action::Cancel(s) => agenda.cancel(s),
            Action::Disconnect(s) => agenda.disconnect(s),
            Action::Refresh => agenda.refresh(),
            Action::Show(s, id, shown) => agenda.show_calendar(s, id, shown),
            Action::Month(day) => agenda.show_month(day.first_of_month()),
        }
    }

    pub(super) fn deliver(&self, delivery: Delivery) {
        let Some(agenda) = &self.agenda else { return };
        match delivery {
            Delivery::Add(number, target, draft) => {
                let (service, calendar) = target.parts();
                agenda.add(number, service, calendar.to_owned(), draft);
            }
            Delivery::Change(key, draft) => agenda.change(key, draft),
            Delivery::Remove(key) => agenda.remove(key),
            Delivery::Handled => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, words};
    use trellis_words::Language;

    #[test]
    fn a_key_copied_before_or_after_the_paste_stays_out_of_the_clip_list() {
        let _turn = words::speak(Language::Korean);
        let mut state = demo::state(false);
        let mut keys = KeyClips::default();
        let mut reply = Reply::default();
        let original = state.clips.len();
        state.clips[0].kind = Copied::Text;
        state.clips[0].words = Arc::from("example-secret");
        keys.hide("example-secret", &mut state, &mut reply);
        assert_eq!(state.clips.len(), original - 1);
        assert_eq!(reply.changed, [What::Clips]);
        assert!(!keys.shows(&Content::Text(Arc::from("example-secret"))));
        assert!(keys.shows(&Content::Text(Arc::from("unrelated"))));
        let mut reply = Reply::default();
        keys.hide("", &mut state, &mut reply);
        assert!(reply.changed.is_empty());
    }
}
