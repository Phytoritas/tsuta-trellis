//! Changes the sampling rate of a stereo stream.

use crate::compact::Frame;

/// Positions between two samples for which the filter is worked out. Those in between are interpolated.
const PHASES: usize = 512;
const PHASE_BITS: u32 = PHASES.trailing_zeros();

/// A windowed sinc filter for any pair of rates. It allocates when it is made and never again.
pub struct Resampler {
    table: Vec<f32>,
    taps: usize,
    /// Input frames per output frame, in 32.32 fixed point.
    step: u64,
    /// Where the next output frame begins in the line, in the same format.
    at: u64,
    line: Vec<Frame>,
}

impl Resampler {
    /// Frames that may be pushed at once.
    pub const MOST: usize = 256;

    pub fn new(from: u32, to: u32) -> Resampler {
        let ratio = to as f64 / from as f64;
        let taps = 32 * (1.0 / ratio).ceil().max(1.0) as usize;
        let cut = 0.47 * ratio.min(1.0);
        let half = taps as f64 / 2.0;
        let mut table = Vec::with_capacity((PHASES + 1) * taps);
        for phase in 0..=PHASES {
            let first = table.len();
            for tap in 0..taps {
                let t = tap as f64 - (half - 1.0) - phase as f64 / PHASES as f64;
                let x = std::f64::consts::TAU * cut * t;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
                let window = bessel(7.0 * (1.0 - (t / half).powi(2)).max(0.0).sqrt());
                table.push((sinc * window) as f32);
            }
            let sum: f32 = table[first..].iter().sum();
            table[first..].iter_mut().for_each(|weight| *weight /= sum);
        }
        let mut line = Vec::with_capacity(taps * 2 + Self::MOST);
        line.resize(taps / 2 - 1, [0.0; 2]);
        Resampler {
            table,
            taps,
            step: ((from as u64) << 32) / to as u64,
            at: 0,
            line,
        }
    }

    /// Frames of silence that bring out the last sound.
    pub fn tail(&self) -> usize {
        self.taps / 2
    }

    /// Takes new input, at most MOST frames, after pull has returned less than it was asked for.
    pub fn push(&mut self, frames: &[Frame]) {
        let past = ((self.at >> 32) as usize).min(self.line.len());
        self.line.drain(..past);
        self.at -= (past as u64) << 32;
        self.line.extend_from_slice(frames);
    }

    /// Writes as many frames as the input allows and returns how many.
    pub fn pull(&mut self, out: &mut [Frame]) -> usize {
        for (done, frame) in out.iter_mut().enumerate() {
            let first = (self.at >> 32) as usize;
            let Some(line) = self.line.get(first..first + self.taps) else {
                return done;
            };
            let part = self.at as u32;
            let phase = (part >> (32 - PHASE_BITS)) as usize * self.taps;
            let between = (part << PHASE_BITS) as f32 / 4294967296.0;
            let near = &self.table[phase..phase + self.taps];
            let far = &self.table[phase + self.taps..phase + 2 * self.taps];
            *frame = weigh(line, near, far, between);
            self.at += self.step;
        }
        out.len()
    }
}

/// Sums in eight lanes, which the compiler turns into vector instructions.
fn weigh(line: &[Frame], near: &[f32], far: &[f32], between: f32) -> Frame {
    let mut sums = [[0.0f32; 4]; 2];
    let weights = near.as_chunks::<4>().0.iter().zip(far.as_chunks::<4>().0);
    for (frames, (near, far)) in line.as_chunks::<4>().0.iter().zip(weights) {
        for lane in 0..4 {
            let weight = near[lane] + (far[lane] - near[lane]) * between;
            sums[0][lane] += frames[lane][0] * weight;
            sums[1][lane] += frames[lane][1] * weight;
        }
    }
    sums.map(|lanes| lanes.iter().sum())
}

/// The modified Bessel function of order zero, for the Kaiser window.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..24 {
        term *= (x / (2 * k) as f64).powi(2);
        sum += term;
    }
    sum
}
