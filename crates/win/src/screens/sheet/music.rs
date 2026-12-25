//! 지금 재생. What plays, and how loud everything is.

use super::Sheet;
use super::layout::*;
use super::places::{Section, Spot};
use crate::menu::{Item, Menu};
use crate::panel::View;
use crate::parts;
use crate::state::{Command, Look, Song, State};
use crate::words::{self, either};
use std::time::Duration;
use tsuta_ui::canvas::{Align, Canvas, Shade};
use tsuta_ui::geometry::{Color, Rect};
use tsuta_ui::icons::Icon;

/// Where the names begin, right of the signs.
const VOICE_NAME: f32 = VOICE_SIGN + 12.0;

pub(super) fn outputs_menu(state: &State) -> Menu {
    let sounds = &state.sounds;
    let item = |output: &tsuta_shell::system::sound::Output| {
        let ticked = sounds.output.as_ref() == Some(&output.id);
        Item::new(&*output.name, Some(Icon::Speaker), Command::Output(output.id.clone())).ticked(ticked)
    };
    let mut items: Vec<Item> = sounds.outputs.iter().map(item).collect();
    if items.is_empty() {
        items.push(Item::note(no_output()));
    }
    let settings = either("소리 설정 열기", "Open the sound settings");
    items.push(Item::new(settings, Some(Icon::Gear), Command::SoundSettings).apart());
    Menu { items }
}

fn no_output() -> &'static str {
    either("소리를 낼 장치가 없어요", "There is no sound device")
}

/// 1:42, or 1:02:42.
fn length(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{rest:02}") } else { format!("{minutes}:{rest:02}") }
}

/// The parts of a row with a volume.
struct Row {
    /// Switches the sound off and on.
    name: Rect,
    track: Rect,
    number: Rect,
}

fn row(column: Rect, y: f32, height: f32, name: f32) -> Row {
    let line = Rect::new(column.x, y, column.w, height);
    let left = VOICE_NAME + name + 11.0;
    Row {
        name: Rect::new(line.x, line.y, VOICE_NAME + name, line.h),
        track: Rect::new(line.x + left, line.y, line.w - left - 33.0, line.h),
        number: Rect::new(line.right() - 30.0, line.y, 30.0, line.h),
    }
}

impl Sheet {
    pub(super) fn lay_music(&mut self, canvas: &mut Canvas, view: &View, column: Rect) {
        let sounds = &view.state.sounds;
        if let Some(song) = &view.state.song {
            let (left, middle) = (column.x + COVER + SONG_LEFT, column.y + BODY + BUTTONS);
            let round =
                |place: f32, size: f32| Rect::new(left + 10.0 + BUTTON_STEP * place, middle, 0.0, 0.0).centered(size, size);
            for (can, spot, area) in [
                (song.can.previous, Spot::Previous, round(0.0, SIDE)),
                (song.can.play_pause, Spot::Play, round(1.0, PLAY)),
                (song.can.next, Spot::Next, round(2.0, SIDE)),
            ] {
                if can {
                    self.put(spot, area);
                }
            }
            if song.can.seek && !song.length.is_zero() {
                let track = self.seek_track(canvas, song, column);
                self.put(Spot::Seek, track);
            }
        }
        if let Some(name) = output_name(view.state) {
            let width = (canvas.width(name, WORDS) + 32.0).min(column.w - 96.0);
            self.put(Spot::Outputs, Rect::new(column.right() - width + 6.0, column.y + 2.0, width, HEAD - 3.0));
            let whole = row(column, column.y + VOLUME, HEAD, 44.0);
            self.put(Spot::Mute, whole.name);
            self.put(Spot::Volume, whole.track);
        }
        // Longer names take a little from the sliders.
        let names = sounds.voices.iter().map(|voice| canvas.width(&voice.name, WORDS) + 1.0);
        self.voice_name = names.fold(44.0, f32::max).min(column.w * 0.32).max(44.0).round();
        let top = column.y + VOICES;
        let room = Rect::new(column.x - 8.0, top, column.w + 16.0, (column.bottom() - top).max(VOICE_ROW));
        // A row that is cut in the middle looks like a mistake, unless there is more below.
        self.voices.fit(room, sounds.voices.len() as f32 * VOICE_ROW);
        for (index, voice) in sounds.voices.iter().enumerate() {
            let y = top + index as f32 * VOICE_ROW - self.voices.at;
            let row = row(column, y, VOICE_ROW, self.voice_name);
            self.put_in(Spot::VoiceMute(voice.id.clone()), row.name, room);
            self.put_in(Spot::Voice(voice.id.clone()), row.track, room);
        }
    }

    fn seek_track(&self, canvas: &mut Canvas, song: &Song, column: Rect) -> Rect {
        let whole = canvas.width(&length(song.length), SMALL);
        let gone = canvas.width(&length(self.song_place(song, tsuta_ui::layers::now())), SMALL).max(24.0);
        Rect::new(column.x + gone + 12.0, column.y + SEEK, column.w - gone - whole - 24.0, HEAD)
    }

    /// The strip that changes with every second.
    pub(super) fn seek_strip(&self, column: Rect) -> Rect {
        Rect::new(column.x - 8.0, column.y + SEEK, column.w + 16.0, HEAD)
    }

    /// Where the song is, or where the user holds it.
    pub(super) fn song_place(&self, song: &Song, now: std::time::Instant) -> Duration {
        self.seeking.map_or_else(|| song.position(now), |(part, _)| song.length.mul_f32(part.clamp(0.0, 1.0)))
    }

    pub(super) fn paint_music(&mut self, canvas: &mut Canvas, view: &View, column: Rect, area: Rect) {
        self.paint_heading(canvas, view, column, Section::Music, words::music());
        let desk = view.desk;
        let sounds = &view.state.sounds;
        let hot = self.is_hot(Section::Music);
        if hot
            && let Some(name) = output_name(view.state)
            && let Some(place) = self.place_of(&Spot::Outputs)
        {
            let hovered = self.is_hovered(&Spot::Outputs);
            self.paint_quiet(canvas, view, place.area, &Spot::Outputs, name, Some(Icon::Down), hovered);
        }
        if !cover_of(column).inset(-30.0, -30.0).overlap(area).is_empty() {
            self.paint_song(canvas, view, column);
        }
        if let Some(song) = &view.state.song {
            self.paint_seek(canvas, view, song, column);
        }
        let label = Rect::new(column.x, column.y + VOLUME, column.w, HEAD);
        if output_name(view.state).is_none() {
            canvas.text(no_output(), label, LABEL, desk.ink_soft);
        } else if hot || sounds.muted || sounds.voices.is_empty() {
            let row = row(column, label.y, label.h, 44.0);
            let icon = if sounds.muted { Icon::SpeakerOff } else { Icon::Speaker };
            self.paint_mute(canvas, view, &Spot::Mute, row.name);
            parts::sign(
                canvas,
                icon,
                Rect::new(row.name.x, row.name.center().y - VOICE_SIGN / 2.0, VOICE_SIGN, VOICE_SIGN),
                desk.ink,
            );
            let name = Rect::new(row.name.x + VOICE_NAME, row.name.y, 44.0, row.name.h);
            canvas.text(either("전체", "All"), name, LABEL, desk.ink);
            self.paint_volume(canvas, view, &row, sounds.volume, sounds.muted);
        } else {
            canvas.text(either("앱별 음량", "Volume by app"), label.moved(0.0, 0.5), LABEL, desk.ink_soft);
        }
        let list = self.voices;
        if sounds.voices.is_empty() && output_name(view.state).is_some() {
            let none = either("소리 내는 앱이 없어요", "No app makes a sound");
            canvas.text(none, Rect::new(column.x, column.y + VOICES, column.w, VOICE_ROW), WORDS, desk.ink_faint);
        }
        if list.room.overlap(area).is_empty() {
            return;
        }
        canvas.soft_ends(list.room, list.at, list.most - list.at, |canvas| {
            for (index, voice) in sounds.voices.iter().enumerate() {
                let row = row(column, list.room.y + index as f32 * VOICE_ROW - list.at, VOICE_ROW, self.voice_name);
                if row.name.overlap(list.room).is_empty() || row.name.y >= area.bottom() || row.name.bottom() <= area.y {
                    continue;
                }
                self.paint_mute(canvas, view, &Spot::VoiceMute(voice.id.clone()), row.name);
                let sign = Rect::new(row.name.x + 0.5, row.name.center().y + 0.5 - VOICE_SIGN / 2.0, VOICE_SIGN, VOICE_SIGN);
                match &voice.look {
                    _ if voice.muted => parts::sign(canvas, Icon::SpeakerOff, sign, desk.ink_faint),
                    Look::Icon(icon) => parts::sign(canvas, *icon, sign.moved(-0.5, -0.5), desk.ink),
                    Look::Picture(picture) => canvas.picture(picture, sign.inset(-0.5, -0.5), 0.0, 1.0),
                }
                let name = Rect::new(row.name.x + VOICE_NAME, row.name.y, self.voice_name + 2.0, row.name.h);
                canvas.text(&voice.name, name, WORDS, if voice.muted { desk.ink_faint } else { desk.ink });
                self.paint_volume(canvas, view, &row, voice.volume, voice.muted);
            }
        });
    }

    fn paint_mute(&self, canvas: &mut Canvas, view: &View, spot: &Spot, area: Rect) {
        let area = Rect::new(area.x - 6.0, area.center().y - HEAD / 2.0, area.w + 8.0, HEAD);
        parts::touch(canvas, area, RADIUS, self.is_hovered(spot), self.is_held(spot), view);
    }

    fn paint_volume(&self, canvas: &mut Canvas, view: &View, row: &Row, volume: f32, muted: bool) {
        let track = Rect::new(row.track.x, row.track.center().y - 9.5, row.track.w, 20.0);
        if muted {
            canvas.faded(row.track.inset(-10.0, 0.0), 0.45, |canvas| canvas.slider(track, volume, view.desk));
        } else {
            canvas.slider(track, volume, view.desk);
        }
        let style = SMALL.aligned(Align::Right);
        canvas.text(&words::percent(volume).to_string(), row.number.moved(0.0, -1.0), style, view.desk.ink_soft);
    }

    fn paint_song(&self, canvas: &mut Canvas, view: &View, column: Rect) {
        let desk = view.desk;
        let cover = cover_of(column);
        let left = cover.right() + SONG_LEFT;
        let line = |y: f32, h: f32| Rect::new(left, cover.y + y, column.right() - left, h);
        let Some(song) = &view.state.song else {
            canvas.round(cover, COVER_RADIUS, desk.fill);
            parts::sign(canvas, Icon::Note, cover.centered(COVER * 0.3, COVER * 0.3), desk.ink_faint);
            let none = either("지금은 조용해요", "It is quiet now");
            canvas.text(none, line(COVER * 0.5 - 24.0, 24.0), STRONG, desk.ink);
            let hint = either("음악을 틀면 여기에 보여요", "Music you play appears here");
            canvas.paragraph(hint, line(COVER * 0.5 + 2.0, 44.0), SMALL, desk.ink_soft);
            return;
        };
        let shade = Shade { down: 10.0, blur: 24.0, grow: -8.0, color: Color::rgb(0).alpha(0.6) };
        canvas.shade(cover, COVER_RADIUS, shade);
        match &song.cover {
            Some(picture) => canvas.picture(picture, cover, COVER_RADIUS, 1.0),
            None => {
                canvas.round(cover, COVER_RADIUS, desk.band);
                parts::sign(canvas, Icon::Note, cover.centered(COVER * 0.34, COVER * 0.34), desk.ink);
            }
        }
        let title = if song.title.is_empty() { &song.app } else { &song.title };
        canvas.text(title, line(SONG_LINES.0, 26.0), SONG, desk.ink);
        canvas.text(&song.artist, line(SONG_LINES.1, 20.0), WORDS, desk.ink_soft);
        let icons = [
            (Spot::Previous, Icon::Previous, 0.0, SIDE * 0.59),
            (Spot::Play, if song.playing { Icon::Pause } else { Icon::Play }, 1.0, PLAY * 0.5),
            (Spot::Next, Icon::Next, 2.0, SIDE * 0.59),
        ];
        for (spot, icon, place, size) in icons {
            let can = self.place_of(&spot).is_some();
            let area = Rect::new(left + 10.0 + BUTTON_STEP * place, cover.y + BUTTONS, 0.0, 0.0).centered(PLAY, PLAY);
            let (hovered, held) = (self.is_hovered(&spot), self.is_held(&spot));
            let ink = if spot == Spot::Play {
                let ground = if hovered { desk.chosen.mix(desk.accent, 0.35) } else { desk.chosen };
                canvas.circle(
                    area.center(),
                    PLAY / 2.0 - if held { 1.0 } else { 0.0 },
                    if can { ground } else { desk.fill_strong },
                );
                if can { desk.chosen_ink } else { desk.ink_faint }
            } else {
                parts::touch(canvas, area.centered(SIDE, SIDE), SIDE / 2.0, hovered, held, view);
                if can { desk.ink } else { desk.ink_faint.fade(0.55) }
            };
            parts::sign(canvas, icon, area.centered(size, size), ink);
        }
    }

    fn paint_seek(&self, canvas: &mut Canvas, view: &View, song: &Song, column: Rect) {
        let place = self.song_place(song, view.now);
        let line = Rect::new(column.x, column.y + SEEK, column.w, HEAD);
        let times = line.moved(0.0, -0.5);
        canvas.text(&length(place), times, SMALL, view.desk.ink_soft);
        if song.length.is_zero() {
            return;
        }
        canvas.text(&length(song.length), times, SMALL.aligned(Align::Right), view.desk.ink_soft);
        let track = self.seek_track(canvas, song, column);
        let track = Rect::new(track.x, track.center().y - 10.0, track.w, 20.0);
        canvas.slider(track, place.as_secs_f32() / song.length.as_secs_f32(), view.desk);
    }
}

fn cover_of(column: Rect) -> Rect {
    Rect::new(column.x, column.y + BODY, COVER, COVER)
}

fn output_name(state: &State) -> Option<&str> {
    let output = state.sounds.output.as_ref()?;
    let known = state.sounds.outputs.iter().find(|known| known.id == *output);
    Some(known.map_or(either("출력 장치", "Output"), |known| &known.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_songs_show_their_hours() {
        assert_eq!(length(Duration::from_secs(102)), "1:42");
        assert_eq!(length(Duration::from_secs(3762)), "1:02:42");
    }
}
