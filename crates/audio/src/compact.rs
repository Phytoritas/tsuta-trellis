//! Holds a loop in four bits per sample.
//!
//! Every 128 frames form a block. For each ear it has one byte that names a predictor and a step, and the
//! samples follow as the difference from the prediction in steps. This takes an eighth of the memory of
//! floating point sound and far less time to read than the file it came from.

use std::ops::Deref;
use windows::Win32::System::Memory::*;

/// Frames per block. The whole engine works in blocks of this length.
pub const BLOCK: usize = 128;
const BYTES: usize = BLOCK + 2;
type Packed = [u8; BYTES];

/// One moment of sound, left and right.
pub type Frame = [f32; 2];
/// The left ear and after it the right one.
pub type Block = [[f32; BLOCK]; 2];
pub const SILENCE: Block = [[0.0; BLOCK]; 2];

pub fn from_frames(frames: &[Frame; BLOCK]) -> Block {
    [0, 1].map(|ear| std::array::from_fn(|at| frames[at][ear]))
}

pub fn to_frames(block: &Block) -> [Frame; BLOCK] {
    std::array::from_fn(|at| [block[0][at], block[1][at]])
}

/// Each step is the one before times the square root of two.
const STEPS: [f32; 32] = {
    let mut steps = [1.0 / 131072.0; 32];
    let mut at = 1;
    while at < 32 {
        steps[at] = steps[at - 1] * std::f32::consts::SQRT_2;
        at += 1;
    }
    steps
};

/// Weights of the last sample and of the one before it. These eight predict rain, leaves, waves, birds,
/// city, glass and tram within 0.1 dB of the best choice from a grid of 700.
const PREDICTORS: [[f32; 2]; 8] = [
    [0.0, 0.0],
    [1.5, -0.6],
    [1.0, -0.1],
    [1.6, -0.8],
    [1.8, -0.9],
    [1.3, -0.5],
    [0.0, 0.9],
    [1.6, -0.9],
];

/// Follows each predictor four samples ahead, which lets a reader work on four at once. A row holds what
/// remains of one sample after 0 to 4 steps.
const AHEAD: [[f32; 5]; 8] = {
    let mut rows = [[1.0; 5]; 8];
    let mut at = 0;
    while at < 8 {
        let [a, b] = PREDICTORS[at];
        rows[at][1] = a;
        let mut step = 2;
        while step < 5 {
            rows[at][step] = a * rows[at][step - 1] + b * rows[at][step - 2];
            step += 1;
        }
        at += 1;
    }
    rows
};

/// The last two frames, from which the next one is predicted.
#[derive(Clone, Copy, Default)]
pub struct Past {
    last: Frame,
    before: Frame,
}

/// Memory straight from Windows. It goes back there at once when a loop is freed, while the heap of the
/// program would keep most of it.
struct Pages {
    start: *mut Packed,
    len: usize,
    room: usize,
}

// The memory belongs to this value alone, like that of a vector.
unsafe impl Send for Pages {}

impl Pages {
    fn new(room: usize) -> Option<Pages> {
        let size = room.max(1) * BYTES;
        let start = unsafe { VirtualAlloc(None, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        (!start.is_null()).then_some(Pages {
            start: start.cast(),
            len: 0,
            room,
        })
    }

    /// Appends a block. What goes beyond the room is left out.
    fn push(&mut self, block: Packed) {
        if self.len < self.room {
            unsafe { self.start.add(self.len).write(block) };
            self.len += 1;
        }
    }
}

impl Deref for Pages {
    type Target = [Packed];
    fn deref(&self) -> &[Packed] {
        // So many blocks have been written, and bytes need no alignment.
        unsafe { std::slice::from_raw_parts(self.start, self.len) }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        let _ = unsafe { VirtualFree(self.start.cast(), 0, MEM_RELEASE) };
    }
}

/// A loop in memory. Its last block leads into its first without a seam.
pub struct Clip {
    blocks: Pages,
    start: Past,
}

impl Clip {
    pub fn len(&self) -> u32 {
        self.blocks.len() as u32
    }
}

/// Packs blocks one after the other.
pub struct Writer {
    blocks: Pages,
    start: Past,
    past: Past,
}

impl Writer {
    /// Makes room for this many blocks. Returns nothing when there is no memory left.
    pub fn new(blocks: usize) -> Option<Writer> {
        Some(Writer {
            blocks: Pages::new(blocks)?,
            start: Past::default(),
            past: Past::default(),
        })
    }

    pub fn len(&self) -> u32 {
        self.blocks.len() as u32
    }

    /// What a reader has to know to begin at the block that comes next.
    pub fn past(&self) -> Past {
        self.past
    }

    pub fn push(&mut self, block: &Block) {
        if self.blocks.is_empty() {
            self.start = Past {
                last: [block[0][0], block[1][0]],
                before: [block[0][0], block[1][0]],
            };
            self.past = self.start;
        }
        let mut bytes = [0; BYTES];
        for ear in 0..2 {
            let (head, codes, last, before) =
                pack(&block[ear], self.past.last[ear], self.past.before[ear]);
            bytes[ear] = head;
            for (byte, code) in bytes[2..].iter_mut().zip(codes) {
                *byte |= code << (4 * ear);
            }
            self.past.last[ear] = last;
            self.past.before[ear] = before;
        }
        self.blocks.push(bytes);
    }

    pub fn finish(self) -> Clip {
        Clip {
            blocks: self.blocks,
            start: self.start,
        }
    }
}

/// Packs one ear of a block and returns the last two samples as a reader will see them.
fn pack(samples: &[f32; BLOCK], last: f32, before: f32) -> (u8, [u8; BLOCK], f32, f32) {
    // The energy left after each predictor follows from six sums.
    let (mut one, mut two) = (last, before);
    let [mut s00, mut s11, mut s22, mut s01, mut s02, mut s12] = [0.0f32; 6];
    for &x in samples {
        s00 += x * x;
        s11 += one * one;
        s22 += two * two;
        s01 += x * one;
        s02 += x * two;
        s12 += one * two;
        (one, two) = (x, one);
    }
    let left = |[a, b]: [f32; 2]| {
        s00 + a * a * s11 + b * b * s22 - 2.0 * (a * s01 + b * s02 - a * b * s12)
    };
    let mut best = (0, left(PREDICTORS[0]));
    for (at, &weights) in PREDICTORS.iter().enumerate().skip(1) {
        let energy = left(weights);
        if energy < best.1 {
            best = (at, energy);
        }
    }
    // A quarter of the usual difference is a fine step for noise. Blocks with a sudden sound need more.
    let wanted = (best.1.max(0.0) / BLOCK as f32).sqrt() * 0.23;
    let guess = STEPS.partition_point(|&step| step < wanted).min(31);
    let encode = |step| encode(samples, last, before, PREDICTORS[best.0], STEPS[step]);
    let mut choice = (guess, encode(guess));
    for step in guess + 1..32 {
        let next = encode(step);
        if next.error >= choice.1.error {
            break;
        }
        choice = (step, next);
    }
    let (step, coded) = choice;
    let head = (best.0 << 5 | step) as u8;
    (head, coded.codes, coded.last, coded.before)
}

struct Coded {
    codes: [u8; BLOCK],
    error: f32,
    last: f32,
    before: f32,
}

fn encode(
    samples: &[f32; BLOCK],
    mut last: f32,
    mut before: f32,
    [a, b]: [f32; 2],
    step: f32,
) -> Coded {
    let mut codes = [0; BLOCK];
    let (mut error, inverse) = (0.0, 1.0 / step);
    for (code, &x) in codes.iter_mut().zip(samples) {
        let guess = b * before;
        let steps = (((x - (guess + a * last)) * inverse + 8.5) as i32).clamp(0, 15);
        *code = steps as u8;
        let heard = (steps - 8) as f32 * step + guess + a * last;
        error += (x - heard) * (x - heard);
        (last, before) = (heard, last);
    }
    Coded {
        codes,
        error,
        last,
        before,
    }
}

fn unpack(bytes: &Packed, past: &mut Past, out: &mut Block) {
    for (ear, out) in out.iter_mut().enumerate() {
        let (step, row) = ((bytes[ear] & 31) as usize, (bytes[ear] >> 5) as usize);
        let (step, b) = (STEPS[step], PREDICTORS[row][1]);
        for (sample, &byte) in out.iter_mut().zip(&bytes[2..]) {
            *sample = ((byte >> (4 * ear) & 15) as i32 - 8) as f32 * step;
        }
        let [h0, h1, h2, h3, h4] = AHEAD[row];
        let (mut last, mut before) = (past.last[ear], past.before[ear]);
        for four in out.as_chunks_mut::<4>().0 {
            let [x0, x1, x2, _] = *four;
            let (one, two, three) = ([0.0, x0, x1, x2], [0.0, 0.0, x0, x1], [0.0, 0.0, 0.0, x0]);
            let (from_last, from_before) = ([h1, h2, h3, h4], [h0 * b, h1 * b, h2 * b, h3 * b]);
            for at in 0..4 {
                let new = four[at] + h1 * one[at] + h2 * two[at] + h3 * three[at];
                four[at] = new + (from_last[at] * last + from_before[at] * before);
            }
            (last, before) = (four[3], four[2]);
        }
        (past.last[ear], past.before[ear]) = (last, before);
    }
}

/// Reads a clip round and round.
pub struct Cursor {
    clip: Clip,
    at: u32,
    past: Past,
}

impl Cursor {
    /// Starts at a block whose past the writer has noted.
    pub fn new(clip: Clip, at: u32, past: Past) -> Cursor {
        Cursor { clip, at, past }
    }

    /// The block that comes next.
    pub fn at(&self) -> u32 {
        self.at
    }

    pub fn next(&mut self, out: &mut Block) {
        if self.at >= self.clip.len() || self.at == 0 {
            self.at = 0;
            self.past = self.clip.start;
        }
        match self.clip.blocks.get(self.at as usize) {
            Some(bytes) => unpack(bytes, &mut self.past, out),
            None => *out = SILENCE,
        }
        self.at += 1;
    }
}
