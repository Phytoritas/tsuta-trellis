//! The loader reads files, frees memory and tells the program what happened. It sleeps when there is
//! nothing to do.

use crate::{
    Event, RATE, Sound,
    compact::{BLOCK, Cursor, Frame, Writer, from_frames},
    desk::{Clock, Desk, SLOTS, Source, key},
    reader::Reader,
    stream::{Feeder, blend},
};
use std::{
    collections::HashMap,
    hash::{BuildHasher, Hasher, RandomState},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::atomic::Ordering,
    time::Duration,
};

/// Files up to this many frames are kept in memory. Twenty seconds take a megabyte.
const SHORT: usize = 20 * RATE as usize;
/// Anything shorter is no background sound.
const LEAST: usize = RATE as usize / 10;

struct Loader<'a> {
    desk: &'a Desk,
    feeders: [Option<Feeder>; SLOTS],
    /// Where each sound was when it stopped, so that it goes on from there.
    left_at: HashMap<u64, u64>,
}

pub fn run(desk: &Desk) {
    let mut loader = Loader {
        desk,
        feeders: Default::default(),
        left_at: HashMap::new(),
    };
    while !desk.quit.load(Ordering::Acquire) {
        loader.collect();
        if desk.slept.swap(false, Ordering::AcqRel) {
            loader.fall_asleep();
        }
        if desk.device_news.swap(false, Ordering::AcqRel) {
            desk.tell(Event::Device(!desk.absent.load(Ordering::Acquire)));
        }
        loader.feed();
        if !loader.load_next() {
            std::thread::park();
        }
    }
}

/// A damaged file may trip a decoder. That must not take the other sounds with it.
fn guard<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("the file could not be decoded".to_owned()))
}

impl Loader<'_> {
    /// Frees what the render thread has given back.
    fn collect(&mut self) {
        for (at, slot) in self.desk.slots.iter().enumerate() {
            let Some(source) = slot.spent.take() else {
                continue;
            };
            let feeder = self.feeders[at].take();
            let place = match (*source, feeder) {
                (Source::Clip(cursor), _) => cursor.at() as u64,
                (Source::Stream(_), Some(feeder)) => feeder.place(),
                (Source::Stream(_), None) => 0,
            };
            let sound = self.desk.change(|plan| plan.places[at].take());
            if let Some(sound) = sound {
                self.left_at.insert(key(&sound), place);
            }
        }
    }

    fn fall_asleep(&self) {
        let over = self.desk.change(|plan| {
            // The timer may have been set anew in the meantime.
            let over = plan.playing && self.desk.nap_left() == Some(Duration::ZERO);
            if over {
                plan.playing = false;
                self.desk.nap(None);
            }
            over
        });
        if over {
            self.desk.tell(Event::Slept);
        }
    }

    fn feed(&mut self) {
        for at in 0..SLOTS {
            if let Some(feeder) = &mut self.feeders[at]
                && let Err(why) = guard(|| feeder.fill())
            {
                let sound = self.desk.plan().places[at].clone();
                self.feeders[at] = None;
                self.fail(sound, why);
            }
        }
    }

    fn fail(&self, sound: Option<Sound>, why: String) {
        let Some(sound) = sound else { return };
        let news = self.desk.change(|plan| {
            let spot = plan.spots.iter_mut().find(|spot| spot.sound == sound);
            spot.is_some_and(|spot| !std::mem::replace(&mut spot.broken, true))
        });
        if news {
            self.desk.tell(Event::Failed { sound, why });
        }
    }

    /// Loads one sound that is wanted and has no place yet. Returns false when there is none.
    fn load_next(&mut self) -> bool {
        if self.desk.absent.load(Ordering::Acquire)
            || !self.desk.sounding.load(Ordering::Acquire)
            || self.desk.silent()
        {
            return false;
        }
        let next = {
            let mut plan = self.desk.plan();
            let sound = plan.spots.iter().find(|spot| {
                plan.volume_of(&spot.sound) > 0.0
                    && !plan
                        .places
                        .iter()
                        .flatten()
                        .any(|sound| *sound == spot.sound)
            });
            let next = sound.map(|spot| spot.sound.clone()).zip(plan.free_place());
            if let Some((sound, at)) = &next {
                plan.places[*at] = Some(sound.clone());
            }
            next
        };
        let Some((sound, at)) = next else {
            return false;
        };
        let from = self.left_at.get(&key(&sound)).copied();
        let from = from.unwrap_or_else(|| match (&self.desk.clock, sound.file()) {
            (Clock::Real(_), None) => RandomState::new().build_hasher().finish(),
            _ => 0,
        });
        match guard(|| open(&sound, from)) {
            Ok((source, feeder)) => {
                // The gain has to be there before the sound is, or the sound would be sent back.
                self.desk.change(|_| ());
                let source = match (source, &feeder) {
                    (Some(cursor), _) => Source::Clip(cursor),
                    (None, Some(feeder)) => Source::Stream(feeder.tap(std::thread::current())),
                    (None, None) => return true,
                };
                self.feeders[at] = feeder;
                self.desk.slots[at].fresh.put(Box::new(source));
                self.desk.wake.signal();
            }
            Err(why) => {
                self.desk.change(|plan| plan.places[at] = None);
                self.fail(Some(sound), why);
            }
        }
        true
    }
}

type Opened = (Option<Cursor>, Option<Feeder>);

fn open(sound: &Sound, from: u64) -> Result<Opened, String> {
    let Some(path) = sound.file() else {
        let bytes = sound.bytes();
        return Ok((Some(built_in(bytes, from)?), None));
    };
    match length(path)? {
        Some(frames) if frames < LEAST => Err("the file is too short".to_owned()),
        Some(frames) => Ok((Some(short(path, frames, from)?), None)),
        None => Ok((None, Some(Feeder::open(path, from)?))),
    }
}

/// Collects frames into blocks and notes how a reader can begin in the middle.
struct Packer {
    writer: Writer,
    waiting: Vec<Frame>,
    from: u32,
    past: crate::compact::Past,
}

impl Packer {
    fn new(blocks: usize, from: u64) -> Result<Packer, String> {
        Ok(Packer {
            writer: Writer::new(blocks).ok_or("there is no memory left")?,
            waiting: Vec::with_capacity(BLOCK),
            from: (from % blocks.max(1) as u64) as u32,
            past: Default::default(),
        })
    }

    fn push(&mut self, frame: Frame) {
        self.waiting.push(frame);
        if let Some(frames) = self.waiting.first_chunk() {
            if self.writer.len() == self.from {
                self.past = self.writer.past();
            }
            self.writer.push(&from_frames(frames));
            self.waiting.clear();
        }
    }

    fn finish(self) -> Result<Cursor, String> {
        let clip = self.writer.finish();
        if clip.len() == 0 {
            return Err("no sound in this file".to_owned());
        }
        Ok(Cursor::new(clip, self.from, self.past))
    }
}

/// The loops of the program end where they begin, so they only have to be packed.
pub(crate) fn built_in(bytes: &'static [u8], from: u64) -> Result<Cursor, String> {
    let mut reader = Reader::built_in(bytes)?;
    let mut packer = Packer::new(frames_of(bytes) / BLOCK, from)?;
    let mut raw = Vec::new();
    while reader.read(&mut raw)? {
        raw.drain(..).for_each(|frame| packer.push(frame));
    }
    packer.finish()
}

/// The length of an Opus file, which its last page tells.
fn frames_of(bytes: &[u8]) -> usize {
    // The first page has 28 bytes before the header, and the delay stands ten bytes into that.
    let delay = bytes
        .get(38..40)
        .map_or(0, |at| u16::from_le_bytes([at[0], at[1]]));
    let last = bytes.windows(4).rposition(|at| at == b"OggS").unwrap_or(0);
    let end = bytes[last..].get(6..).and_then(|at| at.first_chunk());
    end.map_or(0, |end| {
        u64::from_le_bytes(*end).saturating_sub(delay as u64) as usize
    })
}

/// The number of frames, or nothing when the file is too long to keep.
fn length(path: &Path) -> Result<Option<usize>, String> {
    let mut reader = Reader::open(path)?;
    let (mut raw, mut frames) = (Vec::new(), 0);
    while reader.read(&mut raw)? {
        frames += raw.len();
        raw.clear();
        if frames > SHORT {
            return Ok(None);
        }
    }
    Ok(Some(frames))
}

/// Makes a loop from a short file. Its end is blended with its beginning, which is then left out.
fn short(path: &Path, frames: usize, from: u64) -> Result<Cursor, String> {
    let seam = (frames / 4).min(RATE as usize);
    let body = (frames - seam) / BLOCK * BLOCK;
    let seam = frames - body;
    let mut head = Vec::with_capacity(seam);
    let mut packer = Packer::new(body / BLOCK, from)?;
    let mut reader = Reader::open(path)?;
    let (mut raw, mut at) = (Vec::new(), 0);
    while reader.read(&mut raw)? {
        for frame in raw.drain(..) {
            if at < seam {
                head.push(frame);
            } else if at < body {
                packer.push(frame);
            } else if let Some(&first) = head.get(at - body) {
                let way = (at - body) as f32 / seam as f32;
                packer.push(blend(frame, first, way));
            }
            at += 1;
        }
    }
    packer.finish()
}
