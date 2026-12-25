//! The music or film that plays now, in whatever program, and its buttons.

use crate::counts::Woke;
use crate::courier::{Courier, Reader, Teller};
use crate::picture::bytes_of;
use crate::{Event, Picture, Sink, Trouble};
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::core::Result;

/// Large enough for the cover of the unfolded sheet on a dense screen.
const COVER: u32 = 384;
/// A player says every few seconds where it is. That is no news as long as it matches the clock.
const DRIFT: Duration = Duration::from_millis(1_200);

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// The name Windows has for the program that plays.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<Picture>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons {
    pub play_pause: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub playing: bool,
    pub length: Duration,
    pub buttons: Buttons,
    position: Duration,
    measured: Instant,
    rate: f64,
}

impl Progress {
    /// Where the track is at this moment. It goes on by the clock, so nobody has to ask the player.
    pub fn position(&self, now: Instant) -> Duration {
        let since = now.saturating_duration_since(self.measured).as_secs_f64();
        let moved = if self.playing {
            since * self.rate.max(0.0)
        } else {
            0.0
        };
        let position = self.position + Duration::try_from_secs_f64(moved).unwrap_or_default();
        if self.length.is_zero() {
            position
        } else {
            position.min(self.length)
        }
    }

    fn is_news_after(&self, known: &Progress) -> bool {
        let same = (self.playing, self.length, self.buttons)
            == (known.playing, known.length, known.buttons);
        let (here, there) = (self.position(self.measured), known.position(self.measured));
        !same || (self.rate - known.rate).abs() > 0.01 || here.abs_diff(there) > DRIFT
    }
}

#[derive(Clone, Debug)]
pub enum MediaChange {
    /// None when nothing plays any more.
    Track(Option<Track>),
    Progress(Progress),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaWish {
    PlayPause,
    Next,
    Previous,
    Seek(Duration),
}

pub(crate) enum News {
    Session,
    Track,
    Progress,
    Wish(MediaWish),
}

pub struct Media(Courier<News>);

impl Media {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<Media> {
        Courier::start("media", |teller| Player::new(sink, teller), trouble).map(Media)
    }

    pub fn wish(&self, wish: MediaWish) {
        self.0.tell(News::Wish(wish));
    }
}

struct Player {
    sink: Sink,
    teller: Teller<News>,
    manager: GlobalSystemMediaTransportControlsSessionManager,
    manager_token: i64,
    session: Option<Session>,
    track: Option<Track>,
    progress: Option<Progress>,
}

impl Player {
    fn new(sink: Sink, teller: Teller<News>) -> Result<Player> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.join()?;
        let own = teller.clone();
        let changed = TypedEventHandler::new(move |_, _| {
            own.tell(News::Session);
            Ok(())
        });
        let manager_token = manager.CurrentSessionChanged(&changed)?;
        teller.tell(News::Session);
        Ok(Player {
            sink,
            teller,
            manager,
            manager_token,
            session: None,
            track: None,
            progress: None,
        })
    }

    fn tell(&self, change: MediaChange) {
        (self.sink)(Event::Media(change));
    }

    fn follow_track(&mut self) {
        let track = self
            .session
            .as_ref()
            .and_then(|session| session.track().ok());
        let track = track.filter(|track| !(track.title.is_empty() && track.artist.is_empty()));
        if track != self.track {
            self.track = track.clone();
            self.tell(MediaChange::Track(track));
        }
    }

    fn follow_progress(&mut self) {
        let Some(progress) = self
            .session
            .as_ref()
            .and_then(|session| session.progress().ok())
        else {
            return;
        };
        if self
            .progress
            .as_ref()
            .is_none_or(|known| progress.is_news_after(known))
        {
            self.progress = Some(progress);
            self.tell(MediaChange::Progress(progress));
        }
    }

    fn follow_session(&mut self) {
        let now = self.manager.GetCurrentSession().ok();
        if now.as_ref() != self.session.as_ref().map(|session| &session.control) {
            self.session = now.and_then(|control| Session::new(control, &self.teller).ok());
            self.progress = None;
        }
    }
}

impl Reader for Player {
    type News = News;
    const KIND: Woke = Woke::Media;

    /// A new track announces its title, its cover and its length one after the other.
    fn pause(first: &News) -> Duration {
        match first {
            News::Wish(_) => Duration::ZERO,
            _ => Duration::from_millis(80),
        }
    }

    fn read(&mut self, news: Vec<News>) {
        let session = news.iter().any(|news| matches!(news, News::Session));
        if session {
            self.follow_session();
        }
        if session || news.iter().any(|news| matches!(news, News::Track)) {
            self.follow_track();
        }
        if session || news.iter().any(|news| matches!(news, News::Progress)) {
            self.follow_progress();
        }
        for news in news {
            if let (News::Wish(wish), Some(session)) = (news, &self.session) {
                let _ = session.wish(wish);
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.manager.RemoveCurrentSessionChanged(self.manager_token);
    }
}

struct Session {
    control: GlobalSystemMediaTransportControlsSession,
    tokens: [i64; 3],
}

impl Session {
    fn new(
        control: GlobalSystemMediaTransportControlsSession,
        teller: &Teller<News>,
    ) -> Result<Session> {
        let own = teller.clone();
        let track = control.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            own.tell(News::Track);
            Ok(())
        }))?;
        let own = teller.clone();
        let playback = control.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            own.tell(News::Progress);
            Ok(())
        }))?;
        let own = teller.clone();
        let timeline =
            control.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                own.tell(News::Progress);
                Ok(())
            }))?;
        Ok(Session {
            control,
            tokens: [track, playback, timeline],
        })
    }

    fn track(&self) -> Result<Track> {
        let about = self.control.TryGetMediaPropertiesAsync()?.join()?;
        let text = |text: Result<windows::core::HSTRING>| {
            text.map(|text| text.to_string_lossy()).unwrap_or_default()
        };
        Ok(Track {
            app: text(self.control.SourceAppUserModelId()),
            title: text(about.Title()),
            artist: text(about.Artist()),
            album: text(about.AlbumTitle()),
            cover: cover(&about).ok(),
        })
    }

    fn progress(&self) -> Result<Progress> {
        let playback = self.control.GetPlaybackInfo()?;
        let controls = playback.Controls()?;
        let timeline = self.control.GetTimelineProperties()?;
        let length = |span: i64| Duration::from_nanos(span.max(0) as u64 * 100);
        let position = length(timeline.Position()?.duration - timeline.StartTime()?.duration);
        let age = age_of(timeline.LastUpdatedTime()?.universal_time);
        Ok(Progress {
            playing: playback.PlaybackStatus()?
                == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing,
            length: length(timeline.EndTime()?.duration - timeline.StartTime()?.duration),
            buttons: Buttons {
                play_pause: controls.IsPlayPauseToggleEnabled()?
                    || controls.IsPauseEnabled()?
                    || controls.IsPlayEnabled()?,
                next: controls.IsNextEnabled()?,
                previous: controls.IsPreviousEnabled()?,
                seek: controls.IsPlaybackPositionEnabled()?,
            },
            position,
            measured: Instant::now().checked_sub(age).unwrap_or_else(Instant::now),
            rate: playback
                .PlaybackRate()
                .and_then(|rate| rate.Value())
                .unwrap_or(1.0),
        })
    }

    fn wish(&self, wish: MediaWish) -> Result<()> {
        // The player shows by its next news whether it did it.
        match wish {
            MediaWish::PlayPause => self.control.TryTogglePlayPauseAsync(),
            MediaWish::Next => self.control.TrySkipNextAsync(),
            MediaWish::Previous => self.control.TrySkipPreviousAsync(),
            MediaWish::Seek(to) => {
                let start = self.control.GetTimelineProperties()?.StartTime()?.duration;
                self.control
                    .TryChangePlaybackPositionAsync(start + (to.as_nanos() / 100) as i64)
            }
        }
        .map(|_| ())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let [track, playback, timeline] = self.tokens;
        let _ = self.control.RemoveMediaPropertiesChanged(track);
        let _ = self.control.RemovePlaybackInfoChanged(playback);
        let _ = self.control.RemoveTimelinePropertiesChanged(timeline);
    }
}

fn cover(about: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Result<Picture> {
    let source = about.Thumbnail()?.OpenReadAsync()?.join()?;
    let stream: IStream = unsafe { CreateStreamOverRandomAccessStream(&source) }?;
    Picture::decode(&bytes_of(&stream)?, COVER)
}

/// Time since this moment. Some players name no moment at all, which counts as now.
fn age_of(moment: i64) -> Duration {
    let now = unsafe { GetSystemTimePreciseAsFileTime() };
    let now = (i64::from(now.dwHighDateTime) << 32) | i64::from(now.dwLowDateTime);
    let age = Duration::from_nanos((now - moment).max(0) as u64 * 100);
    if age > Duration::from_secs(24 * 3600) {
        Duration::ZERO
    } else {
        age
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(position: u64, playing: bool) -> Progress {
        Progress {
            playing,
            length: Duration::from_secs(200),
            buttons: Buttons::default(),
            position: Duration::from_secs(position),
            measured: Instant::now(),
            rate: 1.0,
        }
    }

    #[test]
    fn the_position_goes_on_by_the_clock() {
        let known = progress(100, true);
        let later = known.measured + Duration::from_secs(10);
        assert_eq!(known.position(later), Duration::from_secs(110));
        assert_eq!(
            known.position(later + Duration::from_secs(500)),
            known.length
        );
        let paused = progress(100, false);
        assert_eq!(
            paused.position(paused.measured + Duration::from_secs(9)),
            Duration::from_secs(100)
        );
    }

    #[test]
    fn only_a_jump_is_news() {
        let known = progress(100, true);
        let next = |position| Progress {
            position: Duration::from_secs(position),
            measured: known.measured + Duration::from_secs(5),
            ..known
        };
        assert!(!next(105).is_news_after(&known));
        assert!(!next(106).is_news_after(&known));
        assert!(next(150).is_news_after(&known));
        assert!(
            Progress {
                playing: false,
                ..next(105)
            }
            .is_news_after(&known)
        );
    }
}
