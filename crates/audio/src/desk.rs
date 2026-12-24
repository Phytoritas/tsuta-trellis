//! What the program wants to hear, and the numbers through which the threads talk.
//!
//! The program and the loader share the plan behind a lock. The render thread never takes it. It reads
//! atomic numbers and exchanges sounds with the loader through one-place mailboxes.

use crate::{Event, Sound, compact::Cursor, stream::Tap};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering},
    },
    thread::Thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HANDLE,
    System::Threading::{CreateEventW, SetEvent},
};

/// So many sounds play at once, those that fade out included. More of them wait for a free place.
pub const SLOTS: usize = 16;
/// The loops are quiet, so that single drops and calls have room. The scene as a whole is lifted by this.
const LIFT: f32 = 1.6;
/// What is left of the scene while music plays.
const DUCKED: f32 = 0.3;
/// The sleep timer fades over this part of its time, and never longer than this many milliseconds.
const NAP_PART: u64 = 12;
const NAP_MOST: u64 = 300_000;

/// A number that is written by one thread and read by another.
#[derive(Default)]
pub struct Level(AtomicU32);
impl Level {
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Acquire))
    }
    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Release);
    }
}

/// Room for one thing that changes hands without a lock.
pub struct Mail<T>(AtomicPtr<T>);
impl<T> Default for Mail<T> {
    fn default() -> Self {
        Mail(AtomicPtr::new(null_mut()))
    }
}
impl<T> Mail<T> {
    /// The place has to be empty. What lay there would be freed on this thread.
    pub fn put(&self, thing: Box<T>) {
        let before = self.0.swap(Box::into_raw(thing), Ordering::AcqRel);
        debug_assert!(before.is_null());
        drop(Self::own(before));
    }
    pub fn take(&self) -> Option<Box<T>> {
        if self.is_empty() {
            return None;
        }
        Self::own(self.0.swap(null_mut(), Ordering::AcqRel))
    }
    pub fn is_empty(&self) -> bool {
        self.0.load(Ordering::Acquire).is_null()
    }
    fn own(raw: *mut T) -> Option<Box<T>> {
        // Every pointer in here came from a box, and the swap that returned it made this the only owner.
        (!raw.is_null()).then(|| unsafe { Box::from_raw(raw) })
    }
}
impl<T> Drop for Mail<T> {
    fn drop(&mut self) {
        drop(self.take());
    }
}

/// A sound that is ready to be heard.
pub enum Source {
    Clip(Cursor),
    Stream(Tap),
}

/// One place in the mixer.
#[derive(Default)]
pub struct Slot {
    /// From the loader to the render thread.
    pub fresh: Mail<Source>,
    /// And back again, because memory is not freed on the render thread.
    pub spent: Mail<Source>,
    /// The gain this place moves to.
    pub gain: Level,
    /// How loud the sound is before any volume.
    pub level: Level,
    /// The sound in this place, or zero.
    pub who: AtomicU64,
}

pub fn key(sound: &Sound) -> u64 {
    let mut hasher = DefaultHasher::new();
    sound.hash(&mut hasher);
    hasher.finish() | 1
}

/// An event that wakes the render thread.
pub struct Wake(OwnedHandle);
impl Wake {
    fn new() -> windows::core::Result<Wake> {
        let raw = unsafe { CreateEventW(None, false, false, None) }?;
        Ok(Wake(unsafe { OwnedHandle::from_raw_handle(raw.0) }))
    }
    pub fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
    pub fn signal(&self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }
}

pub enum Clock {
    Real(Instant),
    /// For sound that is rendered into memory. Holds microseconds.
    Tape(AtomicU64),
}

pub struct Spot {
    pub sound: Sound,
    pub volume: f32,
    /// The file could not be read. It is tried again when the scene starts anew.
    pub broken: bool,
}

pub struct Plan {
    pub spots: Vec<Spot>,
    /// The sound that has each place, from the moment it is loaded until it is freed.
    pub places: [Option<Sound>; SLOTS],
    pub playing: bool,
    pub muted: bool,
    pub volume: f32,
    pub ducking: bool,
    pub music: bool,
    pub nap: Option<Duration>,
}

impl Plan {
    fn audible(&self) -> bool {
        self.playing
            && !self.muted
            && self.volume > 0.0
            && self
                .spots
                .iter()
                .any(|spot| spot.volume > 0.0 && !spot.broken)
    }

    pub fn volume_of(&self, sound: &Sound) -> f32 {
        let mut spots = self.spots.iter().filter(|spot| !spot.broken);
        let spot = spots.find(|spot| spot.sound == *sound);
        spot.map_or(0.0, |spot| spot.volume)
    }

    pub fn free_place(&self) -> Option<usize> {
        self.places.iter().position(Option::is_none)
    }
}

type Notify = Box<dyn Fn(Event) + Send + Sync>;

pub struct Desk {
    plan: Mutex<Plan>,
    pub slots: [Slot; SLOTS],
    pub master: Level,
    pub duck: Level,
    /// Whether anything should be heard at all.
    pub sounding: AtomicBool,
    /// End of the sleep timer in milliseconds, and in the lower 24 bits how long it fades. Zero is off.
    nap: AtomicU64,
    /// The sleep timer has run out and all is quiet.
    pub slept: AtomicBool,
    /// There is no device to play on.
    pub absent: AtomicBool,
    /// The loader still has to tell the program about the device.
    pub device_news: AtomicBool,
    pub quit: AtomicBool,
    pub wake: Wake,
    pub loader: OnceLock<Thread>,
    pub clock: Clock,
    notify: Notify,
}

impl Desk {
    pub fn new(clock: Clock, notify: Notify) -> windows::core::Result<Desk> {
        let duck = Level::default();
        duck.set(1.0);
        Ok(Desk {
            plan: Mutex::new(Plan {
                spots: Vec::new(),
                places: Default::default(),
                playing: false,
                muted: false,
                volume: 0.7,
                ducking: true,
                music: false,
                nap: None,
            }),
            slots: Default::default(),
            master: Level::default(),
            duck,
            sounding: AtomicBool::new(false),
            nap: AtomicU64::new(0),
            slept: AtomicBool::new(false),
            absent: AtomicBool::new(false),
            device_news: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            wake: Wake::new()?,
            loader: OnceLock::new(),
            clock,
            notify,
        })
    }

    pub fn plan(&self) -> MutexGuard<'_, Plan> {
        self.plan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Changes the plan and lets both threads know.
    pub fn change<T>(&self, change: impl FnOnce(&mut Plan) -> T) -> T {
        let mut plan = self.plan();
        let result = change(&mut plan);
        self.publish(&plan);
        drop(plan);
        self.wake.signal();
        self.call_loader();
        result
    }

    /// Turns the plan into the numbers that the render thread reads.
    fn publish(&self, plan: &Plan) {
        let on = plan.playing && !plan.muted;
        self.master.set(if on {
            plan.volume * plan.volume * LIFT
        } else {
            0.0
        });
        self.duck.set(if plan.music && plan.ducking {
            DUCKED
        } else {
            1.0
        });
        for (slot, place) in self.slots.iter().zip(&plan.places) {
            let volume = place.as_ref().map_or(0.0, |sound| plan.volume_of(sound));
            slot.gain.set(volume * volume);
            slot.who
                .store(place.as_ref().map_or(0, key), Ordering::Release);
        }
        self.sounding.store(plan.audible(), Ordering::Release);
    }

    pub fn call_loader(&self) {
        if let Some(loader) = self.loader.get() {
            loader.unpark();
        }
    }

    pub fn tell(&self, event: Event) {
        (self.notify)(event);
    }

    /// Microseconds since the engine started.
    pub fn now(&self) -> u64 {
        match &self.clock {
            Clock::Real(start) => start.elapsed().as_micros() as u64,
            Clock::Tape(at) => at.load(Ordering::Acquire),
        }
    }

    /// Starts the sleep timer from now, or stops it.
    pub fn nap(&self, time: Option<Duration>) {
        let packed = time.map_or(0, |time| {
            let time = (time.as_millis() as u64).clamp(1, 1 << 38);
            (self.now() / 1000 + time) << 24 | (time / NAP_PART).clamp(1, NAP_MOST)
        });
        self.nap.store(packed, Ordering::Release);
    }

    /// The gain that the sleep timer leaves at this moment. It reaches zero at its end.
    pub fn nap_gain(&self, now: u64) -> f32 {
        let packed = self.nap.load(Ordering::Acquire);
        if packed == 0 {
            return 1.0;
        }
        let left = ((packed >> 24) * 1000).saturating_sub(now) as f32;
        let part = (left / ((packed & 0xff_ffff) * 1000) as f32).min(1.0);
        part * part
    }

    pub fn nap_left(&self) -> Option<Duration> {
        let end = self.nap.load(Ordering::Acquire) >> 24;
        (end > 0).then(|| Duration::from_micros((end * 1000).saturating_sub(self.now())))
    }

    /// Whether nothing can be heard with the volumes as they are.
    pub fn silent(&self) -> bool {
        self.master.get() == 0.0 || self.nap_gain(self.now()) == 0.0
    }
}
