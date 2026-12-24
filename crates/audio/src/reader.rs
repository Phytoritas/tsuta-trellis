//! Reads sound files as stereo frames at the rate of the engine.

use crate::{RATE, compact::Frame, resample::Resampler};
use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, OggPacket, OpusDecoder, Trim};
use std::{
    fs::File,
    io::{BufReader, Cursor, Read, Seek, SeekFrom},
    path::Path,
};
use symphonia::core::{
    audio::{Channels, Position},
    codecs::audio::{AudioDecoder, AudioDecoderOptions},
    errors::Error,
    formats::{FormatReader, SeekMode, SeekTo, TrackType, probe::Hint},
    io::MediaSourceStream,
    units::Time,
};

type Source = Box<dyn Read + Send>;

/// An open sound file. The memory it needs does not depend on its length.
pub struct Reader {
    kind: Kind,
    resampler: Option<(u32, Resampler)>,
    raw: Vec<Frame>,
    ended: bool,
}

enum Kind {
    Opus(Box<Opus>),
    Other(Box<Other>),
}

struct Opus {
    packets: OggOpusReader<Source>,
    packet: OggPacket,
    decoder: OpusDecoder,
    trim: Trim,
    ears: usize,
    samples: Vec<f32>,
}

struct Other {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    samples: Vec<f32>,
    weights: Vec<Frame>,
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Reader {
    /// Opens a file of the user. The first bytes decide how it is read, and the name is only a hint.
    pub fn open(path: &Path) -> Result<Reader, String> {
        let mut file = File::open(path).map_err(said)?;
        let mut head = Vec::new();
        file.by_ref()
            .take(512)
            .read_to_end(&mut head)
            .map_err(said)?;
        file.seek(SeekFrom::Start(0)).map_err(said)?;
        if head.starts_with(b"OggS") && head.windows(8).any(|bytes| bytes == b"OpusHead") {
            return Reader::opus(Box::new(BufReader::new(file)));
        }
        let mut hint = Hint::new();
        if let Some(ending) = path.extension().and_then(|ending| ending.to_str()) {
            hint.with_extension(ending);
        }
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, Default::default(), Default::default())
            .map_err(said)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or("no sound in this file")?;
        let codec = track
            .codec_params
            .as_ref()
            .and_then(|codec| codec.audio())
            .ok_or("unknown kind of sound")?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(codec, &AudioDecoderOptions::default())
            .map_err(said)?;
        let track = track.id;
        Ok(Reader::with(Kind::Other(Box::new(Other {
            format,
            decoder,
            track,
            samples: Vec::new(),
            weights: Vec::new(),
        }))))
    }

    /// Opens one of the sounds inside the program.
    pub fn built_in(bytes: &'static [u8]) -> Result<Reader, String> {
        Reader::opus(Box::new(Cursor::new(bytes)))
    }

    fn opus(source: Source) -> Result<Reader, String> {
        let packets = OggOpusReader::new(source).map_err(said)?;
        let head = packets.head();
        let ears = head.channel_count as usize;
        let decoder = head.decoder(RATE as i32).map_err(said)?;
        let trim = Trim::new(head, RATE as i32, ears).map_err(said)?;
        Ok(Reader::with(Kind::Opus(Box::new(Opus {
            packets,
            packet: OggPacket::new(Vec::new(), -1, false),
            decoder,
            trim,
            ears,
            samples: vec![0.0; MAX_PACKET_SAMPLES * ears],
        }))))
    }

    fn with(kind: Kind) -> Reader {
        Reader {
            kind,
            resampler: None,
            raw: Vec::new(),
            ended: false,
        }
    }

    /// Moves forward to about this frame. Only valid before the first read.
    pub fn skip(&mut self, frames: u64) -> Result<(), String> {
        match &mut self.kind {
            Kind::Opus(opus) => {
                while opus.trim.samples_emitted() < frames
                    && opus
                        .packets
                        .read_packet_into(&mut opus.packet)
                        .map_err(said)?
                {
                    let length = opus_pure::packet::samples_48k(&opus.packet.data).map_err(said)?;
                    opus.trim.keep_range(&opus.packet, length * opus.ears);
                }
            }
            Kind::Other(other) => {
                let to = SeekTo::Time {
                    time: Time::from_millis_u64(frames * 1000 / RATE as u64),
                    track_id: Some(other.track),
                };
                other.format.seek(SeekMode::Coarse, to).map_err(said)?;
                other.decoder.reset();
            }
        }
        Ok(())
    }

    /// Appends the next piece. Returns false once the file has ended.
    pub fn read(&mut self, out: &mut Vec<Frame>) -> Result<bool, String> {
        if self.ended {
            return Ok(false);
        }
        self.raw.clear();
        let rate = match &mut self.kind {
            Kind::Opus(opus) => opus.read(&mut self.raw)?,
            Kind::Other(other) => other.read(&mut self.raw)?,
        };
        let Some(rate) = rate else {
            self.ended = true;
            if let Some((_, mut resampler)) = self.resampler.take() {
                self.raw.resize(resampler.tail(), [0.0; 2]);
                through(&mut resampler, &self.raw, out);
            }
            return Ok(true);
        };
        if rate == RATE {
            out.extend_from_slice(&self.raw);
            return Ok(true);
        }
        if !(4_000..=768_000).contains(&rate) {
            return Err(format!("{rate} samples per second"));
        }
        if self
            .resampler
            .as_ref()
            .is_none_or(|(from, _)| *from != rate)
        {
            self.resampler = Some((rate, Resampler::new(rate, RATE)));
        }
        if let Some((_, resampler)) = &mut self.resampler {
            through(resampler, &self.raw, out);
        }
        Ok(true)
    }
}

fn through(resampler: &mut Resampler, frames: &[Frame], out: &mut Vec<Frame>) {
    let mut piece = [[0.0; 2]; 256];
    for frames in frames.chunks(Resampler::MOST) {
        resampler.push(frames);
        loop {
            let done = resampler.pull(&mut piece);
            out.extend_from_slice(&piece[..done]);
            if done < piece.len() {
                break;
            }
        }
    }
}

/// What each channel of a file gives to the left and to the right ear.
fn weights(channels: &Channels) -> Vec<Frame> {
    let count = channels.count();
    match channels {
        _ if count == 1 => vec![[1.0; 2]],
        Channels::Positioned(places) if count > 2 => places.iter().map(weight).collect(),
        // Without names the channels are taken as pairs.
        _ => (0..count)
            .map(|at| [[1.0, 0.0], [0.0, 1.0]][at % 2])
            .collect(),
    }
}

/// The usual shares of surround sound, a little lower, so that the sum of all has room.
fn weight(place: Position) -> Frame {
    const FRONT: f32 = 0.7;
    const OTHER: f32 = 0.5;
    let left = Position::REAR_LEFT
        | Position::SIDE_LEFT
        | Position::FRONT_LEFT_CENTER
        | Position::TOP_FRONT_LEFT
        | Position::TOP_REAR_LEFT;
    let right = Position::REAR_RIGHT
        | Position::SIDE_RIGHT
        | Position::FRONT_RIGHT_CENTER
        | Position::TOP_FRONT_RIGHT
        | Position::TOP_REAR_RIGHT;
    match place {
        Position::FRONT_LEFT => [FRONT, 0.0],
        Position::FRONT_RIGHT => [0.0, FRONT],
        // Deep effects are left out, as everywhere.
        Position::LFE1 | Position::LFE2 => [0.0; 2],
        _ if left.contains(place) => [OTHER, 0.0],
        _ if right.contains(place) => [0.0, OTHER],
        _ => [OTHER; 2],
    }
}

impl Opus {
    fn read(&mut self, out: &mut Vec<Frame>) -> Result<Option<u32>, String> {
        if !self
            .packets
            .read_packet_into(&mut self.packet)
            .map_err(said)?
        {
            return Ok(None);
        }
        let done = self
            .decoder
            .decode(&self.packet.data, MAX_PACKET_SAMPLES, &mut self.samples)
            .map_err(said)?;
        let kept = self
            .trim
            .keep(&self.packet, &self.samples[..done * self.ears]);
        // These files have one channel or two.
        let right = self.ears - 1;
        let frames = kept.chunks_exact(self.ears);
        out.extend(frames.map(|frame| [frame[0], frame[right]]));
        Ok(Some(RATE))
    }
}

impl Other {
    fn read(&mut self, out: &mut Vec<Frame>) -> Result<Option<u32>, String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                // A second track list belongs to another recording in the same file.
                Ok(None) | Err(Error::ResetRequired) => return Ok(None),
                Err(Error::IoError(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None);
                }
                Err(error) => return Err(said(error)),
            };
            if packet.track_id != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(sound) => {
                    let (rate, channels) = (sound.spec().rate(), sound.spec().channels());
                    if self.weights.len() != channels.count() {
                        self.weights = weights(channels);
                    }
                    sound.copy_to_vec_interleaved(&mut self.samples);
                    let frames = self.samples.chunks_exact(self.weights.len().max(1));
                    out.extend(frames.map(|frame| {
                        let parts = frame.iter().zip(&self.weights);
                        parts.fold([0.0; 2], |[left, right], (x, [to_left, to_right])| {
                            [left + x * to_left, right + x * to_right]
                        })
                    }));
                    return Ok(Some(rate));
                }
                // One damaged packet is no reason to give up the file.
                Err(Error::DecodeError(_)) => {}
                Err(error) => return Err(said(error)),
            }
        }
    }
}
