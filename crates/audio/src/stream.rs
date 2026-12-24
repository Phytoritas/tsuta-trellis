//! Long files are read piece by piece into a ring while they play.

use crate::{
    RATE,
    compact::{BLOCK, Block, Frame, SILENCE},
    reader::Reader,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    thread::Thread,
};

/// Frames in the ring, 2.7 seconds in half a megabyte.
const ROOM: u64 = 1 << 17;
/// The newest second stays back, because the beginning is blended into it when the file ends there.
const SEAM: u64 = RATE as u64;
/// Below this the loader is called.
const LOW: u64 = (ROOM - SEAM) / 2;

/// Sound on its way from the loader to the render thread, sixteen bits per ear.
pub struct Ring {
    cells: Box<[AtomicU32]>,
    /// Frames that may be read, counted from the beginning.
    ready: AtomicU64,
    read: AtomicU64,
}

impl Ring {
    fn cell(&self, at: u64) -> &AtomicU32 {
        &self.cells[(at % ROOM) as usize]
    }

    fn get(&self, at: u64) -> Frame {
        let both = self.cell(at).load(Ordering::Relaxed);
        [both as i16, (both >> 16) as i16].map(|x| x as f32 / 32768.0)
    }

    fn set(&self, at: u64, frame: Frame) {
        let [left, right] = frame.map(|x| (x * 32768.0) as i16 as u16 as u32);
        self.cell(at).store(left | right << 16, Ordering::Relaxed);
    }

    fn waiting(&self) -> u64 {
        self.ready.load(Ordering::Acquire) - self.read.load(Ordering::Acquire)
    }
}

/// The end of the ring that the render thread holds.
pub struct Tap {
    ring: Arc<Ring>,
    loader: Thread,
    dry: bool,
}

impl Tap {
    /// Whether there is enough for the next blocks.
    pub fn flows(&self) -> bool {
        self.ring.waiting() >= if self.dry { LOW } else { 16 * BLOCK as u64 }
    }

    /// Writes the next block and returns whether sound begins anew after a gap.
    pub fn next(&mut self, out: &mut Block) -> bool {
        let waiting = self.ring.waiting();
        // After a gap the ring first fills up again.
        let anew = self.dry && waiting >= LOW;
        if self.dry && !anew || waiting < BLOCK as u64 {
            *out = SILENCE;
            return false;
        }
        let from = self.ring.read.load(Ordering::Relaxed);
        let [left, right] = &mut *out;
        for (at, (left, right)) in left.iter_mut().zip(right).enumerate() {
            [*left, *right] = self.ring.get(from + at as u64);
        }
        self.ring.read.store(from + BLOCK as u64, Ordering::Release);
        self.dry = waiting < 2 * BLOCK as u64;
        if self.dry {
            // The disk was too slow. The last block fades out, so that the gap does not click.
            for ear in out {
                for (at, x) in ear.iter_mut().enumerate() {
                    *x *= 1.0 - (at + 1) as f32 / BLOCK as f32;
                }
            }
        }
        if (LOW..LOW + BLOCK as u64).contains(&waiting) {
            self.loader.unpark();
        }
        anew
    }
}

/// The end of the ring that the loader fills.
pub struct Feeder {
    ring: Arc<Ring>,
    path: PathBuf,
    reader: Reader,
    raw: Vec<Frame>,
    used: usize,
    written: u64,
    /// Frames that still have to be blended with the beginning.
    blending: u64,
    /// Frames of the file so far.
    pass: u64,
}

impl Feeder {
    /// Opens a file at about the given frame and fills the ring.
    pub fn open(path: &Path, from: u64) -> Result<Feeder, String> {
        let mut reader = Reader::open(path)?;
        let mut pass = from;
        if from > 0 && reader.skip(from).is_err() {
            reader = Reader::open(path)?;
            pass = 0;
        }
        let ring = Ring {
            cells: (0..ROOM).map(|_| AtomicU32::new(0)).collect(),
            ready: AtomicU64::new(0),
            read: AtomicU64::new(0),
        };
        let mut feeder = Feeder {
            ring: Arc::new(ring),
            path: path.to_owned(),
            reader,
            raw: Vec::new(),
            used: 0,
            written: 0,
            blending: 0,
            pass,
        };
        feeder.fill()?;
        Ok(feeder)
    }

    pub fn tap(&self, loader: Thread) -> Tap {
        Tap {
            ring: self.ring.clone(),
            loader,
            dry: false,
        }
    }

    /// The frame of the file that is heard now.
    pub fn place(&self) -> u64 {
        let ahead = self.written - self.ring.read.load(Ordering::Acquire);
        self.pass.saturating_sub(ahead)
    }

    /// Reads until the ring is full.
    pub fn fill(&mut self) -> Result<(), String> {
        loop {
            while let Some(&frame) = self.raw.get(self.used) {
                if self.blending > 0 {
                    let at = self.written - self.blending;
                    let way = 1.0 - self.blending as f32 / SEAM as f32;
                    self.ring.set(at, blend(self.ring.get(at), frame, way));
                    self.ring.ready.store(at + 1, Ordering::Release);
                    self.blending -= 1;
                } else {
                    if self.written - self.ring.read.load(Ordering::Acquire) >= ROOM {
                        return Ok(());
                    }
                    self.ring.set(self.written, frame);
                    self.written += 1;
                    let ready = self.written.saturating_sub(SEAM);
                    if ready > self.ring.ready.load(Ordering::Relaxed) {
                        self.ring.ready.store(ready, Ordering::Release);
                    }
                }
                self.used += 1;
                self.pass += 1;
            }
            self.raw.clear();
            self.used = 0;
            if !self.reader.read(&mut self.raw)? {
                if self.pass < 2 * SEAM {
                    return Err("the file became shorter".to_owned());
                }
                self.reader = Reader::open(&self.path)?;
                self.blending = self.written - self.ring.ready.load(Ordering::Relaxed);
                self.pass = 0;
            }
        }
    }
}

/// Goes over from one sound to another at even loudness. The way runs from 0 to 1.
pub fn blend(from: Frame, to: Frame, way: f32) -> Frame {
    let (rise, fall) = (way * std::f32::consts::FRAC_PI_2).sin_cos();
    [from[0] * fall + to[0] * rise, from[1] * fall + to[1] * rise]
}
