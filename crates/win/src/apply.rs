//! What a command changes in the state at once. The engines carry the command out as well, and the example pictures
//! need nothing more than this.

use crate::settings::ThemeChoice;
use crate::state::{Command, State, What};

impl State {
    /// Returns what changed. None when only an engine can tell.
    pub fn apply(&mut self, command: &Command) -> Option<What> {
        let notes = self.notes.clone();
        match command {
            Command::Menu(menu) => {
                self.menu = menu.clone();
                return Some(What::Screens);
            }
            Command::Say(words) => {
                self.notice = words.clone();
                return Some(What::Screens);
            }
            Command::Hint(hint) => {
                self.hint = hint.clone();
                self.hint_held = false;
                return Some(What::Screens);
            }
            Command::HoldHint => {
                self.hint_held = true;
                return None;
            }

            Command::Theme(choice) => {
                self.settings.theme = *choice;
                match choice {
                    ThemeChoice::Light => self.dark = false,
                    ThemeChoice::Dark => self.dark = true,
                    ThemeChoice::Follow => {}
                }
                return Some(What::Settings);
            }
            Command::Gauges(on) => {
                self.settings.gauges = *on;
                return Some(What::Settings);
            }
            Command::City(city) => {
                self.settings.city = city.clone();
                self.weather = None;
                return Some(What::Weather);
            }

            Command::AddTodo(text) => {
                self.notes.add_todo(text);
            }
            Command::ChangeTodo(id, text) => {
                if let Some(todo) = self.notes.todo(*id).filter(|_| !text.trim().is_empty()) {
                    todo.text = text.trim().to_owned();
                }
            }
            Command::TickTodo(id, done) => {
                if let Some(todo) = self.notes.todo(*id) {
                    todo.done = *done;
                }
            }
            Command::RemoveTodo(id) => self.notes.remove_todo(*id),
            Command::AddPlan { date, begin, length, title } => {
                self.notes.add_plan(*date, *begin, *length, title);
            }
            Command::RemovePlan(id) => self.notes.remove_plan(*id),

            Command::Volume(volume) => {
                self.sounds.volume = volume.clamp(0.0, 1.0);
                return Some(What::Sounds);
            }
            Command::VolumeBy(step) => {
                // Whole percent stay whole percent.
                self.sounds.volume = ((self.sounds.volume + step) * 100.0).round().clamp(0.0, 100.0) / 100.0;
                self.sounds.muted &= *step <= 0.0;
                return Some(What::Sounds);
            }
            Command::Mute(muted) => {
                self.sounds.muted = *muted;
                return Some(What::Sounds);
            }
            Command::VoiceVolume { id, volume } => {
                let voice = self.sounds.voices.iter_mut().find(|voice| voice.id == *id)?;
                voice.volume = volume.clamp(0.0, 1.0);
                return Some(What::Sounds);
            }
            Command::VoiceMute { id, muted } => {
                self.sounds.voices.iter_mut().find(|voice| voice.id == *id)?.muted = *muted;
                return Some(What::Sounds);
            }

            Command::PlayScenery(_)
            | Command::Scene(_)
            | Command::SceneryVolume(_)
            | Command::SpotVolume(..)
            | Command::SpotOn(..)
            | Command::Sleep(_)
            | Command::Duck(_) => {
                self.apply_scenery(command);
                return Some(What::Scenery);
            }

            Command::PinClip(id, pinned) => {
                self.clips.iter_mut().find(|clip| clip.id == *id)?.pinned = *pinned;
                self.clips.sort_by_key(|clip| !clip.pinned);
                return Some(What::Clips);
            }
            Command::RemoveClip(id) => {
                self.clips.retain(|clip| clip.id != *id);
                return Some(What::Clips);
            }
            Command::ClearClips => {
                self.clips.retain(|clip| clip.pinned);
                return Some(What::Clips);
            }

            Command::Share(on) => {
                self.tidying.sharing = *on;
                return Some(What::Tidying);
            }
            Command::MainRight(right) => {
                self.tidying.main_right = *right;
                return Some(What::Tidying);
            }
            Command::MainShare(share) => {
                self.tidying.main_share = *share;
                return Some(What::Tidying);
            }
            Command::Arrange(layout) => {
                self.tidying.layout = Some(*layout);
                return Some(What::Tidying);
            }
            Command::Record(on) => {
                (self.settings.record_day, self.day.recording) = (*on, *on);
                return Some(What::Day);
            }
            Command::SaveDesk(desk) => {
                *self.desks.iter_mut().find(|known| known.id == desk.id)? = desk.clone();
                return Some(What::Desks);
            }
            Command::RemoveDesk(id) => {
                self.desks.retain(|desk| desk.id != *id);
                return Some(What::Desks);
            }
            Command::StopFinding => {
                self.find.answer = None;
                return Some(What::Find);
            }
            _ => return None,
        }
        (self.notes != notes).then_some(What::Notes)
    }

    fn apply_scenery(&mut self, command: &Command) {
        let now = self.now.minute;
        let scenery = &mut self.scenery;
        match command {
            Command::PlayScenery(playing) => scenery.playing = *playing,
            Command::Scene(scene) => scenery.scene = *scene,
            Command::SceneryVolume(volume) => scenery.volume = (*volume).min(100),
            Command::SpotVolume(index, volume) => {
                if let Some(spot) = scenery.spot(*index) {
                    (spot.volume, spot.on) = ((*volume).min(100), true);
                }
            }
            Command::SpotOn(index, on) => {
                if let Some(spot) = scenery.spot(*index) {
                    spot.on = *on;
                    // Something that is switched on should be heard.
                    if *on && spot.volume == 0 {
                        spot.volume = 30;
                    }
                }
            }
            Command::Sleep(on) => scenery.sleep = *on,
            Command::Duck(on) => scenery.duck = *on,
            _ => {}
        }
        if matches!(command, Command::PlayScenery(_) | Command::Sleep(_)) {
            scenery.sleeps_at = (scenery.playing && scenery.sleep).then_some((now + 60) % 1440);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::Notes;
    use crate::scenery::Scene;
    use crate::settings::Settings;
    use tsuta_index::{Date, Moment};

    fn state() -> State {
        let now = Moment { date: Date { year: 2026, month: 12, day: 24 }, minute: 1430 };
        State::new(now, Settings::default(), Notes::default())
    }

    #[test]
    fn notes_tell_whether_they_changed() {
        let mut state = state();
        assert_eq!(state.apply(&Command::AddTodo("종이 두께 묻기".into())), Some(What::Notes));
        let id = state.notes.todos[0].id;
        assert_eq!(state.apply(&Command::TickTodo(id, true)), Some(What::Notes));
        assert_eq!(state.apply(&Command::TickTodo(id, true)), None);
        assert_eq!(state.apply(&Command::AddTodo(" ".into())), None);
    }

    #[test]
    fn scenery_sleeps_an_hour_after_it_began() {
        let mut state = state();
        state.apply(&Command::PlayScenery(true));
        assert_eq!(state.scenery.sleeps_at, Some(50));
        state.apply(&Command::Sleep(false));
        assert_eq!(state.scenery.sleeps_at, None);
        state.apply(&Command::Scene(Scene::Greenhouse));
        state.apply(&Command::SpotVolume(2, 0));
        state.apply(&Command::SpotOn(2, false));
        state.apply(&Command::SpotOn(2, true));
        assert_eq!((state.scenery.spots()[2].volume, state.scenery.spots()[2].on), (30, true));
    }

    #[test]
    fn the_wheel_moves_the_volume_by_whole_percent() {
        let mut state = state();
        state.sounds.volume = 0.31;
        for _ in 0..3 {
            state.apply(&Command::VolumeBy(0.02));
        }
        assert_eq!(state.sounds.volume, 0.37);
        state.sounds.muted = true;
        state.apply(&Command::VolumeBy(-0.02));
        assert!(state.sounds.muted);
        state.apply(&Command::VolumeBy(2.0));
        assert_eq!((state.sounds.volume, state.sounds.muted), (1.0, false));
    }
}
