//! Background sounds of Tsuta Win.
//!
//! A [Player] plays several quiet loops at once, each with a volume of its own. Its methods return at
//! once and may be called from the window thread. Files are read by one thread and the sound is mixed by
//! another. While nothing can be heard, the device is closed, the loops are freed and both threads sleep.

mod compact;
mod desk;
mod loader;
mod mixer;
mod reader;
mod render;
mod resample;
mod stream;
#[cfg(test)]
mod tests;
mod wasapi;

// windows::implement looks up generated bindings by this absolute name.
extern crate self as windows_core;
#[allow(unused_imports)]
use windows::core::*;

use compact::BLOCK;
use desk::{Clock, Desk, Spot, key};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Everything inside runs at this rate. A device with another one gets the finished mix converted.
const RATE: u32 = 48_000;

/// Something that can be heard in the scenery.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Rain,
    Leaves,
    Waves,
    Birds,
    City,
    Glass,
    Tram,
    /// A file of the user, in Ogg Vorbis, Ogg Opus, WAV, MP3 or FLAC.
    File(PathBuf),
}

impl Sound {
    /// The sounds that come with the program.
    pub const BUILT_IN: [Sound; 7] = [
        Sound::Rain,
        Sound::Leaves,
        Sound::Waves,
        Sound::Birds,
        Sound::City,
        Sound::Glass,
        Sound::Tram,
    ];

    /// The name for the settings file. Files of the user have none.
    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            Sound::Rain => "rain",
            Sound::Leaves => "leaves",
            Sound::Waves => "waves",
            Sound::Birds => "birds",
            Sound::City => "city",
            Sound::Glass => "glass",
            Sound::Tram => "tram",
            Sound::File(_) => return None,
        })
    }

    pub fn from_name(name: &str) -> Option<Sound> {
        Sound::BUILT_IN
            .into_iter()
            .find(|sound| sound.name() == Some(name))
    }

    fn file(&self) -> Option<&Path> {
        match self {
            Sound::File(path) => Some(path),
            _ => None,
        }
    }

    fn bytes(&self) -> &'static [u8] {
        match self {
            Sound::Rain => include_bytes!("../assets/rain.ogg"),
            Sound::Leaves => include_bytes!("../assets/leaves.ogg"),
            Sound::Waves => include_bytes!("../assets/waves.ogg"),
            Sound::Birds => include_bytes!("../assets/birds.ogg"),
            Sound::City => include_bytes!("../assets/city.ogg"),
            Sound::Glass => include_bytes!("../assets/glass.ogg"),
            Sound::Tram => include_bytes!("../assets/tram.ogg"),
            Sound::File(_) => &[],
        }
    }
}

/// News from the player. They arrive on a thread of the player, which must not be kept waiting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The sleep timer has run out. The player is paused now.
    Slept,
    /// A sound could not be read. It stays silent until it is set anew or the scene is started again.
    Failed { sound: Sound, why: String },
    /// No sound device can be used, or one can be used again. The scene then goes on by itself.
    Device(bool),
}

/// Plays the scenery. Threads and device are released when it is dropped.
pub struct Player {
    desk: Arc<Desk>,
    threads: Vec<JoinHandle<()>>,
}

impl Player {
    /// Starts paused and without any sound, at a master volume of 0.7 and with ducking switched on.
    pub fn new(notify: impl Fn(Event) + Send + Sync + 'static) -> std::io::Result<Player> {
        let desk = Desk::new(Clock::Real(Instant::now()), Box::new(notify))?;
        let mut player = Player::with(desk)?;
        let desk = player.desk.clone();
        player.spawn("tsuta-sound", move || {
            if let Ok(device) = wasapi::Device::new(desk.clone()) {
                render::run(desk, device);
            }
        })?;
        Ok(player)
    }

    /// A player without a device. Its sound is rendered by the tape, as fast as the tape is asked for it.
    pub fn offline(
        rate: u32,
        notify: impl Fn(Event) + Send + Sync + 'static,
    ) -> std::io::Result<(Player, Tape)> {
        let desk = Desk::new(Clock::Tape(AtomicU64::new(0)), Box::new(notify))?;
        let player = Player::with(desk)?;
        let tape = Tape::new(player.desk.clone(), rate);
        Ok((player, tape))
    }

    fn with(desk: Desk) -> std::io::Result<Player> {
        let mut player = Player {
            desk: Arc::new(desk),
            threads: Vec::new(),
        };
        let desk = player.desk.clone();
        let loader = player.spawn("tsuta-sound-files", move || loader::run(&desk))?;
        let _ = player.desk.loader.set(loader);
        Ok(player)
    }

    fn spawn(
        &mut self,
        name: &str,
        run: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<std::thread::Thread> {
        let handle = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(run)?;
        let thread = handle.thread().clone();
        self.threads.push(handle);
        Ok(thread)
    }

    /// Replaces the whole scene. Sounds in both scenes go on, the others fade.
    pub fn set_scene(&self, sounds: &[(Sound, f32)]) {
        self.desk.change(|plan| {
            plan.spots.clear();
            for (sound, volume) in sounds {
                put(plan, sound, *volume);
            }
        });
    }

    /// Adds a sound to the scene or changes its volume, from 0 to 1. The gain is the square of it.
    pub fn set_sound(&self, sound: &Sound, volume: f32) {
        self.desk.change(|plan| put(plan, sound, volume));
    }

    /// Fades a sound out and takes it from the scene.
    pub fn remove_sound(&self, sound: &Sound) {
        self.desk
            .change(|plan| plan.spots.retain(|spot| spot.sound != *sound));
    }

    /// Starts or pauses the scene. A start also starts the sleep timer anew and tries broken files again.
    pub fn set_playing(&self, playing: bool) {
        self.desk.change(|plan| {
            plan.playing = playing;
            self.desk.nap(plan.nap.filter(|_| playing));
            if playing {
                plan.spots.iter_mut().for_each(|spot| spot.broken = false);
            }
        });
    }

    pub fn playing(&self) -> bool {
        self.desk.plan().playing
    }

    /// The master volume, from 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        self.desk.change(|plan| plan.volume = within(volume));
    }

    pub fn set_muted(&self, muted: bool) {
        self.desk.change(|plan| plan.muted = muted);
    }

    /// Whether the scene becomes quieter while music plays.
    pub fn set_ducking(&self, ducking: bool) {
        self.desk.change(|plan| plan.ducking = ducking);
    }

    /// Whether music of another program plays now.
    pub fn set_music(&self, music: bool) {
        self.desk.change(|plan| plan.music = music);
    }

    /// Pauses the scene after this time. The last twelfth of it, at most five minutes, fades out. The time
    /// runs from now, and from each later start of the scene.
    pub fn set_sleep(&self, time: Option<Duration>) {
        self.desk.change(|plan| {
            plan.nap = time;
            self.desk.nap(time.filter(|_| plan.playing));
        });
    }

    /// The time until the sleep timer pauses the scene, while it runs.
    pub fn sleep_left(&self) -> Option<Duration> {
        self.desk.nap_left()
    }

    /// How loud a sound is at this moment, before any volume. It is the root of the mean square over about
    /// 20 ms, near 0.04 for the sounds of the program. Costs a few nanoseconds and never waits.
    pub fn level(&self, sound: &Sound) -> f32 {
        let who = key(sound);
        let mut slots = self.desk.slots.iter();
        slots
            .find(|slot| slot.who.load(Ordering::Acquire) == who)
            .map_or(0.0, |slot| slot.level.get())
    }
}

fn within(volume: f32) -> f32 {
    if volume.is_nan() {
        0.0
    } else {
        volume.clamp(0.0, 1.0)
    }
}

fn put(plan: &mut desk::Plan, sound: &Sound, volume: f32) {
    let volume = within(volume);
    match plan.spots.iter_mut().find(|spot| spot.sound == *sound) {
        Some(spot) => spot.volume = volume,
        None => plan.spots.push(Spot {
            sound: sound.clone(),
            volume,
            broken: false,
        }),
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.desk.quit.store(true, Ordering::Release);
        // The render thread goes first, so that it can still fade out.
        while let Some(thread) = self.threads.pop() {
            self.desk.wake.signal();
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

/// Renders the sound of a player into memory, for tests and measurements.
pub struct Tape {
    desk: Arc<Desk>,
    mixer: mixer::Mixer,
    rate: u32,
    frames: u64,
}

impl Tape {
    fn new(desk: Arc<Desk>, rate: u32) -> Tape {
        let mut mixer = mixer::Mixer::new(desk.clone());
        mixer.start(rate);
        Tape {
            desk,
            mixer,
            rate,
            frames: 0,
        }
    }

    /// Waits until the loader has nothing left to read or to free. Call it after a change.
    pub fn settle(&mut self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            self.mixer.active();
            if self.settled() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn settled(&self) -> bool {
        let plan = self.desk.plan();
        let ready = |at: usize| !self.desk.slots[at].fresh.is_empty() || self.mixer.holds(at);
        let wanted = |spot: &Spot| !self.desk.silent() && plan.volume_of(&spot.sound) > 0.0;
        let at = |sound: &Sound| {
            let mut places = plan.places.iter();
            places.position(|place| place.as_ref() == Some(sound))
        };
        (0..desk::SLOTS).all(|at| plan.places[at].is_none() || ready(at))
            && plan
                .spots
                .iter()
                .all(|spot| !wanted(spot) || at(&spot.sound).is_some())
    }

    /// Fills a stereo buffer with what comes next.
    pub fn render(&mut self, out: &mut [f32]) {
        for piece in out.chunks_mut(2 * BLOCK) {
            // A device is slower than the disk. The tape is not, so it has to wait.
            while !self.mixer.flows() {
                std::thread::yield_now();
            }
            let now = self.frames * 1_000_000 / self.rate as u64;
            if let Clock::Tape(clock) = &self.desk.clock {
                clock.store(now, Ordering::Release);
            }
            self.mixer.render(piece, 2, now);
            self.frames += piece.len() as u64 / 2;
        }
        // What the render thread of a real device does between two buffers.
        let over = self.desk.nap_left() == Some(Duration::ZERO);
        if over && !self.mixer.active() {
            self.desk.slept.store(true, Ordering::Release);
            self.desk.call_loader();
        }
    }
}
