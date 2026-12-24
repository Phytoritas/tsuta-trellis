//! Mixes the places into one stream. Everything in here runs on the render thread and neither allocates
//! nor locks nor touches a file.

use crate::{
    RATE,
    compact::{BLOCK, Block, Frame, SILENCE, to_frames},
    desk::{Desk, SLOTS, Source},
    resample::Resampler,
};
use std::sync::{Arc, atomic::Ordering};

/// One block in microseconds.
const TICK: f32 = BLOCK as f32 * 1e6 / RATE as f32;
/// The part of the way that a gain moves per block, for a time constant in seconds.
const fn pace(seconds: f32) -> f32 {
    let blocks = seconds * RATE as f32 / BLOCK as f32;
    1.0 / (blocks + 0.5)
}
const SPOT: f32 = pace(0.3);
const MASTER: f32 = pace(0.22);
const DUCK: f32 = pace(0.6);
const NAP: f32 = pace(0.05);
/// For a new device and for the end of the program.
const GATE: f32 = pace(0.012);
/// The level follows the sound over about 20 ms.
const LEVEL: f32 = pace(0.02);
/// The smallest step of a gain, so that a fade ends.
const LEAST: f32 = 2e-5;
/// Above this the sum is bent instead of cut.
const KNEE: f32 = 0.8;

const RAMP: [f32; BLOCK] = {
    let mut ramp = [0.0; BLOCK];
    let mut at = 0;
    while at < BLOCK {
        ramp[at] = (at + 1) as f32 / BLOCK as f32;
        at += 1;
    }
    ramp
};

/// Moves a gain towards its target, quickly at first and gently at the end.
fn ease(gain: &mut f32, target: f32, pace: f32) -> f32 {
    let way = target - *gain;
    let step = (way * pace).abs().max(LEAST).min(way.abs());
    *gain = if way.abs() <= LEAST {
        target
    } else {
        *gain + step.copysign(way)
    };
    *gain
}

#[derive(Default)]
struct Lane {
    source: Option<Box<Source>>,
    gain: f32,
    /// The gain of all stages at the end of the last block.
    heard: f32,
    power: f32,
}

pub struct Mixer {
    desk: Arc<Desk>,
    lanes: [Lane; SLOTS],
    master: f32,
    duck: f32,
    nap: f32,
    gate: f32,
    /// Finished frames, those before the position are already played.
    ready: [Frame; BLOCK],
    at: usize,
    end: usize,
    resampler: Option<Resampler>,
}

impl Mixer {
    pub fn new(desk: Arc<Desk>) -> Mixer {
        Mixer {
            desk,
            lanes: Default::default(),
            master: 0.0,
            duck: 1.0,
            nap: 1.0,
            gate: 0.0,
            ready: [[0.0; 2]; BLOCK],
            at: 0,
            end: 0,
            resampler: None,
        }
    }

    /// Prepares for a device with this rate. This one allocates.
    pub fn start(&mut self, rate: u32) {
        self.resampler = (rate != RATE).then(|| Resampler::new(RATE, rate));
        self.gate = 0.0;
        self.at = 0;
        self.end = 0;
    }

    /// Whether a sound plays or waits to be played. What nobody can hear goes back at once.
    pub fn active(&mut self) -> bool {
        let silent = self.desk.silent();
        let mut active = false;
        for (slot, lane) in self.desk.slots.iter().zip(&self.lanes) {
            if !slot.fresh.is_empty()
                && lane.source.is_none()
                && (silent || slot.gain.get() == 0.0)
                && let Some(source) = slot.fresh.take()
            {
                slot.spent.put(source);
                self.desk.call_loader();
            }
            active |= lane.source.is_some() || !slot.fresh.is_empty();
        }
        active
    }

    /// Whether a sound plays in this place.
    pub fn holds(&self, at: usize) -> bool {
        self.lanes[at].source.is_some()
    }

    /// Whether every stream has enough for the next blocks.
    pub fn flows(&self) -> bool {
        self.lanes.iter().all(|lane| match lane.source.as_deref() {
            Some(Source::Stream(tap)) => tap.flows(),
            _ => true,
        })
    }

    /// Gives all sounds back to the loader.
    pub fn clear(&mut self) {
        for at in 0..SLOTS {
            if self.lanes[at].source.is_none() {
                self.lanes[at].source = self.desk.slots[at].fresh.take();
            }
            self.give_back(at);
        }
        self.master = 0.0;
    }

    fn give_back(&mut self, at: usize) {
        let slot = &self.desk.slots[at];
        if let Some(source) = std::mem::take(&mut self.lanes[at]).source {
            slot.level.set(0.0);
            slot.spent.put(source);
            self.desk.call_loader();
        }
    }

    /// Fills a buffer of interleaved samples. The moment is that of its first frame.
    pub fn render(&mut self, out: &mut [f32], channels: usize, mut now: u64) {
        let mut out = out.chunks_exact_mut(channels.max(1));
        while out.len() > 0 {
            if self.at == self.end {
                self.refill(&mut now);
            }
            let count = (self.end - self.at).min(out.len());
            let frames = &self.ready[self.at..self.at + count];
            for (&[left, right], place) in frames.iter().zip(out.by_ref()) {
                match place {
                    [one] => *one = (left + right) * 0.5,
                    [one, two, others @ ..] => {
                        (*one, *two) = (left, right);
                        others.fill(0.0);
                    }
                    [] => {}
                }
            }
            self.at += count;
        }
    }

    fn refill(&mut self, now: &mut u64) {
        self.at = 0;
        let Some(mut resampler) = self.resampler.take() else {
            self.ready = to_frames(&self.block(now));
            self.end = BLOCK;
            return;
        };
        loop {
            self.end = resampler.pull(&mut self.ready);
            if self.end > 0 {
                break;
            }
            resampler.push(&to_frames(&self.block(now)));
        }
        self.resampler = Some(resampler);
    }

    /// The next block at the rate of the engine.
    fn block(&mut self, now: &mut u64) -> Block {
        let nap = self.desk.nap_gain(*now);
        *now += TICK as u64;
        let master = self.desk.master.get();
        let gate = if self.desk.quit.load(Ordering::Acquire) {
            0.0
        } else {
            1.0
        };
        let whole = ease(&mut self.master, master, MASTER)
            * ease(&mut self.duck, self.desk.duck.get(), DUCK)
            * ease(&mut self.nap, nap, NAP)
            * ease(&mut self.gate, gate, GATE);
        // The gains reach zero for good only when their targets are zero as well.
        let silent = whole == 0.0 && (master == 0.0 || nap == 0.0 || gate == 0.0);

        let mut sum = SILENCE;
        for at in 0..SLOTS {
            let (slot, lane) = (&self.desk.slots[at], &mut self.lanes[at]);
            if lane.source.is_none() {
                lane.source = slot.fresh.take();
            }
            let Some(source) = lane.source.as_deref_mut() else {
                continue;
            };
            let mut sound = SILENCE;
            match source {
                Source::Clip(cursor) => cursor.next(&mut sound),
                Source::Stream(tap) => {
                    if tap.next(&mut sound) {
                        (lane.gain, lane.heard) = (0.0, 0.0);
                    }
                }
            }
            let target = slot.gain.get();
            let gain = ease(&mut lane.gain, target, SPOT) * whole;
            let power = add(&mut sum, &sound, lane.heard, gain);
            lane.heard = gain;
            lane.power += (power - lane.power) * LEVEL;
            slot.level.set(lane.power.sqrt());
            if silent || lane.gain == 0.0 && target == 0.0 {
                self.give_back(at);
            }
        }
        soften(&mut sum);
        sum
    }
}

/// Adds a sound with a gain that moves evenly through the block. Returns the mean power of the sound.
fn add(sum: &mut Block, sound: &Block, from: f32, to: f32) -> f32 {
    let way = to - from;
    let gains = RAMP.map(|part| from + way * part);
    let mut power = [0.0f32; 4];
    for (sum, sound) in sum.iter_mut().zip(sound) {
        for ((sum, x), gain) in sum.iter_mut().zip(sound).zip(&gains) {
            *sum += x * gain;
        }
        for four in sound.as_chunks::<4>().0 {
            for (power, x) in power.iter_mut().zip(four) {
                *power += x * x;
            }
        }
    }
    power.iter().sum::<f32>() / (2 * BLOCK) as f32
}

/// Bends what is louder than the knee, so that no sum leaves the range of the device.
fn soften(block: &mut Block) {
    let ears = block.as_flattened_mut();
    if !ears.iter().fold(false, |loud, x| loud | (x.abs() > KNEE)) {
        return;
    }
    for x in ears {
        let over = x.abs() - KNEE;
        if over > 0.0 {
            let room = 1.0 - KNEE;
            *x = (KNEE + room * over / (over + room)).copysign(*x);
        }
    }
}
