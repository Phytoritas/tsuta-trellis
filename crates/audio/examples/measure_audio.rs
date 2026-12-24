//! Measures time and memory of seven spots that play at once. No device is opened.
//!
//! cargo run --release -p tsuta-audio --example measure_audio [sound files]

use std::{
    alloc::{GlobalAlloc, Layout, System},
    path::Path,
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
    time::{Duration, Instant},
};
use tsuta_audio::{Player, Sound};
use windows::Win32::{
    Foundation::FILETIME,
    System::{ProcessStatus::*, Threading::*},
};

/// Knows how much the program has on its heap.
struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LIVE.fetch_add(layout.size() as isize, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size() as isize, Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

const MB: f64 = 1e6;

fn heap() -> f64 {
    LIVE.load(Relaxed) as f64 / MB
}

/// Private memory of the process as the task manager counts it.
fn private() -> f64 {
    let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&memory) as u32;
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut memory).cast(), size) };
    memory.PrivateUsage as f64 / MB
}

/// Seconds that this thread, or the whole process, has worked. Other programs do not count.
fn worked(whole: bool) -> f64 {
    let [mut made, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    let _ = unsafe {
        if whole {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut made,
                &mut ended,
                &mut kernel,
                &mut user,
            )
        } else {
            GetThreadTimes(
                GetCurrentThread(),
                &mut made,
                &mut ended,
                &mut kernel,
                &mut user,
            )
        }
    };
    [kernel, user]
        .map(|time| ((time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64) as f64 * 1e-7)
        .iter()
        .sum()
}

fn seven_spots(rate: u32) -> std::io::Result<()> {
    let private_before = private();
    let (player, mut tape) = Player::offline(rate, |event| println!("{event:?}"))?;
    player.set_scene(&Sound::BUILT_IN.map(|sound| (sound, 0.7)));
    let (start, work) = (Instant::now(), worked(true));
    player.set_playing(true);
    tape.settle();
    println!(
        "{rate} Hz: loaded in {:.0} ms with {:.0} ms of work",
        start.elapsed().as_secs_f64() * 1e3,
        (worked(true) - work) * 1e3
    );
    // Pieces of 10 ms, as a device asks for them.
    let mut out = vec![0.0f32; rate as usize / 100 * 2];
    let mut render = |seconds: usize| {
        let (start, work) = (Instant::now(), worked(false));
        (0..seconds * 100).for_each(|_| tape.render(&mut out));
        let each = |time: f64| time * 1e3 / seconds as f64;
        (
            each(start.elapsed().as_secs_f64()),
            each(worked(false) - work),
        )
    };
    let (once, _) = render(60);
    let (_, long) = render(3000);
    println!("  60 s took {once:.3} ms per second of sound on the clock");
    println!(
        "  3000 s took {long:.3} ms per second of sound of thread time, {:.3} % of a core",
        long / 10.0
    );
    println!(
        "  private memory {:.2} MB more than before",
        private() - private_before
    );
    player.set_playing(false);
    (0..300).for_each(|_| tape.render(&mut out));
    tape.settle();
    println!(
        "  after the pause private memory {:.2} MB more than before",
        private() - private_before
    );
    Ok(())
}

/// The other way to do it, which decodes the files again and again while they play.
fn streaming() -> Result<(), Box<dyn std::error::Error>> {
    let mut packets = Vec::new();
    for sound in Sound::BUILT_IN {
        let name = format!("assets/{}.ogg", sound.name().unwrap_or_default());
        let file = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(name))?;
        let mut reader = opus_pure::OggOpusReader::new(std::io::Cursor::new(file))?;
        packets.push(reader.packets().collect::<Result<Vec<_>, _>>()?);
    }
    let before = heap();
    let mut decoders = Vec::new();
    for _ in &packets {
        decoders.push(opus_pure::OpusDecoder::new(48_000, 2)?);
    }
    let mut out = vec![0.0; opus_pure::MAX_PACKET_SAMPLES * 2];
    let (mut frames, work) = (0, worked(false));
    for _ in 0..20 {
        for (decoder, packets) in decoders.iter_mut().zip(&packets) {
            for packet in packets {
                frames += decoder.decode(&packet.data, opus_pure::MAX_PACKET_SAMPLES, &mut out)?;
            }
        }
    }
    let seconds = frames as f64 / 48_000.0 / 7.0;
    let each = (worked(false) - work) * 1e3 / seconds;
    println!(
        "Seven decoders in a stream: {each:.3} ms per second of sound, {:.2} MB of heap",
        heap() - before
    );
    Ok(())
}

fn files() -> std::io::Result<()> {
    for path in std::env::args().skip(1) {
        let sound = Sound::File(path.clone().into());
        let before = private();
        let (player, mut tape) = Player::offline(48_000, |event| println!("{event:?}"))?;
        player.set_sound(&sound, 1.0);
        player.set_playing(true);
        let start = Instant::now();
        tape.settle();
        let loaded = start.elapsed().as_secs_f64() * 1e3;
        let mut out = vec![0.0; 48_000 * 2];
        let work = worked(true);
        let levels: Vec<_> = (0..60)
            .map(|_| {
                tape.render(&mut out);
                player.level(&sound)
            })
            .collect();
        let (least, most) = levels
            .iter()
            .fold((f32::MAX, 0.0f32), |(a, b), x| (a.min(*x), b.max(*x)));
        println!(
            "{path}: ready in {loaded:.0} ms, {:.2} MB, {:.3} ms per second of sound, level {least:.3} to {most:.3}",
            private() - before,
            (worked(true) - work) * 1e3 / 60.0
        );
    }
    Ok(())
}

/// The real player with a scene that is paused. It opens no device.
fn idle() -> std::io::Result<()> {
    let before = private();
    let player = Player::new(|_| ())?;
    player.set_scene(&Sound::BUILT_IN.map(|sound| (sound, 0.7)));
    std::thread::sleep(Duration::from_millis(300));
    let work = worked(true);
    std::thread::sleep(Duration::from_secs(5));
    println!(
        "Paused for 5 s: {:.3} ms of work, private memory {:.2} MB more than before",
        (worked(true) - work) * 1e3,
        private() - before
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    files()?;
    idle()?;
    for rate in [48_000, 44_100, 96_000] {
        seven_spots(rate)?;
    }
    streaming()
}
