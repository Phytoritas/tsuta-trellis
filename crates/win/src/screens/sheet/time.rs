//! What happens with time. Lists and the outline glide, the song goes on and short signs go away again.

use super::layout::*;
use super::places::{Section, Zone};
use super::{Sheet, sky};
use crate::panel::Cx;
use crate::state::Command;
use std::time::Duration;

/// One picture of a movement.
const FRAME: Duration = Duration::from_millis(8);
/// How long a copied piece shows its tick, and how long the weather may take.
pub(super) const COPIED: Duration = Duration::from_millis(1_800);
const WEATHER: Duration = Duration::from_secs(9);
/// A player needs a moment until it says where it plays now.
pub(super) const SOUGHT: Duration = Duration::from_millis(900);

impl Sheet {
    /// Does what the time has come for, and says when the next thing is due.
    pub(super) fn keep_time(&mut self, cx: &mut Cx) {
        self.glide(cx);
        let now = cx.view.now;
        match self.copied {
            Some((_, until)) if until <= now => {
                self.copied = None;
                let zones = if self.section == Section::Glance { [Zone::Clips; 2] } else { [Zone::List, Zone::Details] };
                self.renew(&zones, cx);
            }
            Some((_, until)) => cx.orders.wake_at(until),
            None => {}
        }
        match self.weather_until {
            Some(until) if until <= now => {
                self.weather_until = None;
                self.renew(&[Zone::Rail], cx);
                if self.section == Section::Sky {
                    self.repaint_columns(cx);
                }
            }
            Some(until) => cx.orders.wake_at(until),
            None => {}
        }
        match self.seeking {
            Some((_, Some(until))) if until <= now => self.seeking = None,
            Some((_, Some(until))) => cx.orders.wake_at(until),
            _ => {}
        }
        match self.city_at {
            Some(at) if at <= now => {
                self.city_at = None;
                if let Some(city) = sky::city_at(cx.view.state, self.branch[Section::Sky.index()]) {
                    cx.send(Command::City(Some(city)));
                }
            }
            Some(at) => cx.orders.wake_at(at),
            None => {}
        }
        self.follow_song(cx);
    }

    /// Moves everything that is on its way.
    fn glide(&mut self, cx: &mut Cx) {
        let now = cx.view.now;
        let since = self.glided.map_or(FRAME, |before| now.saturating_duration_since(before)).as_secs_f32().min(0.05);
        let lists = [&mut self.voices, &mut self.branch_scroll, &mut self.list];
        let moved = lists.map(|list| {
            let moves = list.is_moving();
            if moves {
                list.step(since);
            }
            moves
        });
        if moved.contains(&true) {
            self.lay(cx.canvas, &cx.view);
            let rooms =
                [(self.voices.room, Section::Glance), (self.branch_scroll.room, self.section), (self.list.room, self.section)];
            for ((room, section), moved) in rooms.into_iter().zip(moved) {
                if moved && section == self.section {
                    cx.orders.repaint_area(room.inset(-2.0, -2.0));
                }
            }
            self.show_touch();
        }
        let joined = self.vine.is_moving();
        if joined {
            self.vine.step(since);
        }
        if joined || moved[1] || moved[2] {
            self.follow(cx);
        }
        let lists = [self.voices, self.branch_scroll, self.list];
        let moves = self.vine.is_moving() || lists.iter().any(|list| list.is_moving());
        self.glided = moves.then_some(now);
        if moves {
            cx.wake_in(FRAME);
        }
    }

    /// Paints the place of the song when its second changed.
    fn follow_song(&mut self, cx: &mut Cx) {
        if self.find.showing {
            return;
        }
        let Some(song) = &cx.view.state.song else { return };
        let now = cx.view.now;
        let place = self.song_place(song, now);
        if place.as_secs() != self.second {
            self.second = place.as_secs();
            cx.orders.repaint_area(self.seek_strip());
        }
        let ends = !song.length.is_zero() && place >= song.length;
        if song.playing && !ends && self.seeking.is_none() {
            let part = Duration::from_nanos(u64::from(1_000_000_000 - place.subsec_nanos()));
            cx.wake_in(part + Duration::from_millis(4));
        }
    }

    /// The strip that changes with every second.
    fn seek_strip(&self) -> tsuta_ui::geometry::Rect {
        let line = self.seek_line();
        line.inset(-ROOM_OF_KNOB, 0.0)
    }

    /// Gives the weather some time to arrive before it counts as missing.
    pub(super) fn wait_for_weather(&mut self, cx: &mut Cx) {
        let waits = cx.view.state.settings.city.is_some() && cx.view.state.weather.is_none();
        self.weather_until = waits.then(|| cx.view.now + WEATHER);
        if let Some(until) = self.weather_until {
            cx.orders.wake_at(until);
        }
    }
}
