use crate::{
    compact::{BLOCK, Block, Frame, SILENCE, to_frames},
    desk::{Clock, Desk, SLOTS, Wake},
    render::{Output, Refusal, Woken},
    resample::Resampler,
    *,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    result::Result,
    sync::{
        Mutex,
        atomic::AtomicBool,
        mpsc::{self, Receiver},
    },
};
use windows::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::*};

/// Counts what each thread allocates and frees.
struct Counting;
thread_local! {
    static CALLS: Cell<usize> = const { Cell::new(0) };
}
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.set(CALLS.get() + 1);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        CALLS.set(CALLS.get() + 1);
        unsafe { System.dealloc(at, layout) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "tsuta-audio-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Temp(path)
    }

    /// Writes a WAV file with sixteen bits and two channels.
    fn wave(&self, name: &str, rate: u32, seconds: f32, sound: impl Fn(f32) -> f32) -> Sound {
        let frames = (seconds * rate as f32) as u32;
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend((36 + frames * 4).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * 4).to_le_bytes());
        bytes.extend(b"\x04\0\x10\0data");
        bytes.extend((frames * 4).to_le_bytes());
        for frame in 0..frames {
            let sample = (sound(frame as f32 / rate as f32) * 32767.0) as i16;
            bytes.extend(sample.to_le_bytes());
            bytes.extend(sample.to_le_bytes());
        }
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        Sound::File(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn studio() -> (Player, Tape, Receiver<Event>) {
    let (tell, news) = mpsc::channel();
    let (player, tape) = Player::offline(RATE, move |event| {
        let _ = tell.send(event);
    })
    .unwrap();
    player.set_volume(1.0);
    (player, tape, news)
}

impl Tape {
    fn seconds(&mut self, seconds: f32) -> Vec<f32> {
        let mut out = vec![0.0; (seconds * self.rate as f32) as usize * 2];
        self.render(&mut out);
        out
    }

    /// The left ear after this time.
    fn after(&mut self, seconds: f32) -> f32 {
        let out = self.seconds(seconds);
        out[out.len() - 2]
    }
}

/// The largest difference between neighbours in the left ear.
fn jump(sound: &[f32]) -> f32 {
    let left = sound.iter().step_by(2);
    let pairs = left.clone().zip(left.skip(1));
    pairs.fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

fn power(sound: &[f32]) -> f32 {
    (sound.iter().map(|x| x * x).sum::<f32>() / sound.len() as f32).sqrt()
}

fn near(a: f32, b: f32, part: f32) -> bool {
    (a - b).abs() <= part * b.abs()
}

fn original(sound: &Sound) -> Vec<Frame> {
    let mut reader = reader::Reader::built_in(sound.bytes()).unwrap();
    let mut all = Vec::new();
    while reader.read(&mut all).unwrap() {}
    all
}

const LIFT: f32 = 1.6;

#[test]
fn the_loops_survive_packing_and_repeat_without_a_seam() {
    for sound in Sound::BUILT_IN {
        let all = original(&sound);
        assert_eq!(all.len() % BLOCK, 0, "{sound:?}");
        let blocks = all.len() / BLOCK;
        let mut cursor = loader::built_in(sound.bytes(), 0).unwrap();
        let mut block = SILENCE;
        let mut heard: Vec<Frame> = Vec::new();
        for _ in 0..blocks + 64 {
            cursor.next(&mut block);
            heard.extend(to_frames(&block));
        }
        let (mut signal, mut noise) = (0.0f64, 0.0f64);
        for (a, b) in all.as_flattened().iter().zip(heard.as_flattened()) {
            signal += (a * a) as f64;
            noise += ((a - b) * (a - b)) as f64;
        }
        let distance = 10.0 * (signal / noise).log10();
        println!("{sound:?}: noise {distance:.1} dB below the sound");
        assert!(distance > 24.0, "{sound:?} {distance}");

        // The second round equals the first, and the way between them is no larger than elsewhere.
        assert_eq!(heard[..64 * BLOCK], heard[all.len()..]);
        let seam = jump(heard[all.len() - 32..all.len() + 32].as_flattened());
        let elsewhere = jump(heard[..all.len()].as_flattened());
        assert!(seam <= elsewhere, "{sound:?} {seam} {elsewhere}");
        // Neither does the sound get softer there.
        let around = power(heard[all.len() - 1024..all.len() + 1024].as_flattened());
        let whole = power(all.as_flattened());
        assert!(around > whole * 0.2, "{sound:?} {around} {whole}");
    }
}

#[test]
fn a_loop_can_begin_anywhere() {
    let bytes = Sound::Tram.bytes();
    let mut whole = loader::built_in(bytes, 0).unwrap();
    let mut late = loader::built_in(bytes, 1000).unwrap();
    let (mut a, mut b): (Block, Block) = (SILENCE, SILENCE);
    (0..1000).for_each(|_| whole.next(&mut a));
    for _ in 0..10_000 {
        whole.next(&mut a);
        late.next(&mut b);
        // The writer rounds in another order than the reader, which leaves a trace in the last bits.
        let pairs = a.as_flattened().iter().zip(b.as_flattened());
        assert!(pairs.into_iter().all(|(a, b)| (a - b).abs() < 1e-6));
    }
}

#[test]
fn rates_are_converted_cleanly() {
    for (from, to) in [
        (44_100, 48_000),
        (48_000, 44_100),
        (96_000, 48_000),
        (48_000, 192_000),
        (22_050, 48_000),
    ] {
        let mut resampler = Resampler::new(from, to);
        let tone = |at: usize, rate: u32| {
            (at as f64 / rate as f64 * 1000.0 * std::f64::consts::TAU).sin() as f32 * 0.5
        };
        let mut out = Vec::new();
        for start in (0..from as usize).step_by(128) {
            let frames: Vec<Frame> = (start..start + 128).map(|at| [tone(at, from); 2]).collect();
            resampler.push(&frames);
            let mut piece = [[0.0; 2]; 64];
            loop {
                let done = resampler.pull(&mut piece);
                out.extend_from_slice(&piece[..done]);
                if done < 64 {
                    break;
                }
            }
        }
        assert!(
            near(out.len() as f32, to as f32, 0.01),
            "{from} {to} {}",
            out.len()
        );
        let wrong = (1000..out.len() - 1000).map(|at| (out[at][0] - tone(at, to)).abs());
        let wrong = wrong.fold(0.0, f32::max);
        assert!(wrong < 0.0005, "{from} to {to} is off by {wrong}");
    }
}

#[test]
fn volumes_are_squares_and_fades_are_smooth() {
    let temp = Temp::new();
    // A long file that holds one value shows the gain itself.
    let steady = temp.wave("steady.wav", RATE, 30.0, |_| 0.25);
    let (player, mut tape, _news) = studio();
    player.set_sound(&steady, 0.5);
    assert_eq!(tape.after(0.1), 0.0, "paused");
    player.set_playing(true);
    tape.settle();
    let start = tape.seconds(4.0);
    assert!(
        start[0].abs() < 0.0005 && jump(&start) < 0.0005,
        "{}",
        jump(&start)
    );
    let full = 0.25 * 0.25 * LIFT;
    assert!(
        near(start[start.len() - 2], full, 0.01),
        "{} {full}",
        start[start.len() - 2]
    );
    assert!(near(player.level(&steady), 0.25, 0.01));

    player.set_volume(0.5);
    assert!(near(tape.after(2.0), full / 4.0, 0.01));
    player.set_volume(1.0);
    player.set_muted(true);
    let end = tape.seconds(2.0);
    assert!(jump(&end) < 0.0005);
    assert_eq!(end[end.len() - 2], 0.0);
    tape.settle();
    assert_eq!(player.level(&steady), 0.0);
    assert!(
        player.desk.plan().places.iter().all(Option::is_none),
        "still in memory"
    );

    // It goes on where it was.
    player.set_muted(false);
    tape.settle();
    assert!(tape.after(1.0) > 0.0);
    player.remove_sound(&steady);
    let end = tape.seconds(3.0);
    assert!(jump(&end) < 0.0005);
    assert_eq!(end[end.len() - 2], 0.0);
}

#[test]
fn spots_add_up_and_never_leave_the_range() {
    let temp = Temp::new();
    let one = temp.wave("one.wav", RATE, 12.0, |_| 0.05);
    let two = temp.wave("two.wav", RATE, 12.0, |_| 0.1);
    let (player, mut tape, _news) = studio();
    player.set_scene(&[(one.clone(), 1.0), (two.clone(), 0.5)]);
    player.set_playing(true);
    tape.settle();
    assert!(near(tape.after(4.0), (0.05 + 0.025) * LIFT, 0.01));

    let loud: Vec<_> = (0..4)
        .map(|at| (temp.wave(&format!("{at}.wav"), RATE, 12.0, |_| 0.9), 1.0))
        .collect();
    player.set_scene(&loud);
    tape.settle();
    let most = tape.after(3.0);
    assert!(most > 0.9 && most < 1.0, "{most}");
}

#[test]
fn music_lowers_the_scene_and_lifts_it_again() {
    let temp = Temp::new();
    let steady = temp.wave("steady.wav", RATE, 30.0, |_| 0.1);
    let (player, mut tape, _news) = studio();
    player.set_sound(&steady, 1.0);
    player.set_playing(true);
    tape.settle();
    let full = tape.after(4.0);
    player.set_music(true);
    let down = tape.seconds(4.0);
    assert!(jump(&down) < 0.0005);
    assert!(near(down[down.len() - 2], full * 0.3, 0.01));
    player.set_ducking(false);
    assert!(near(tape.after(4.0), full, 0.01));
    player.set_ducking(true);
    tape.after(1.0);
    player.set_music(false);
    assert!(near(tape.after(4.0), full, 0.01));
}

#[test]
fn the_sleep_timer_fades_and_pauses() {
    let temp = Temp::new();
    // Longer than a minute, so that no seam of the loop lies in the measured part.
    let steady = temp.wave("steady.wav", 8_000, 70.0, |_| 0.1);
    let (player, mut tape, news) = studio();
    player.set_sleep(Some(Duration::from_secs(60)));
    assert_eq!(player.sleep_left(), None, "it waits for the start");
    player.set_sound(&steady, 1.0);
    player.set_playing(true);
    tape.settle();
    let full = tape.after(54.0);
    assert!(near(full, 0.1 * LIFT, 0.01), "{full}");
    let left = player.sleep_left().unwrap();
    assert!(
        left > Duration::from_millis(5900) && left < Duration::from_millis(6100),
        "{left:?}"
    );
    let half = tape.after(3.5);
    assert!(near(half, full * 0.25, 0.1), "{half} {full}");
    let end = tape.seconds(3.0);
    assert!(jump(&end) < 0.0005);
    assert_eq!(end[end.len() - 2], 0.0);
    assert_eq!(news.recv_timeout(Duration::from_secs(5)), Ok(Event::Slept));
    assert!(!player.playing());
    assert_eq!(player.sleep_left(), None);
    tape.settle();
    assert!(player.desk.plan().places.iter().all(Option::is_none));

    player.set_playing(true);
    assert!(player.sleep_left().unwrap() > Duration::from_secs(59));
    tape.settle();
    assert!(tape.after(1.0) > 0.0);
}

#[test]
fn files_of_any_length_loop_without_a_click() {
    let temp = Temp::new();
    let tone = |t: f32| (t as f64 * 220.0 * std::f64::consts::TAU).sin() as f32 * 0.2;
    // Twice the steepest part of the tone, because two phases of it are blended.
    let steepest = 0.2 * 220.0 * std::f32::consts::TAU / RATE as f32 * LIFT * 2.0;
    for (name, rate, seconds) in [("short.wav", 44_100, 3.3), ("long.wav", 32_000, 23.7)] {
        let sound = temp.wave(name, rate, seconds, tone);
        let (player, mut tape, _news) = studio();
        player.set_sound(&sound, 1.0);
        player.set_playing(true);
        tape.settle();
        tape.seconds(2.5);
        let heard = tape.seconds(60.0);
        assert!(
            jump(&heard) < steepest,
            "{name} {} {steepest}",
            jump(&heard)
        );
        for part in heard.chunks(RATE as usize / 5) {
            assert!(power(part) > 0.05, "{name} has a gap");
        }
    }
}

#[test]
fn a_long_file_goes_on_where_it_stopped() {
    let temp = Temp::new();
    let rising = temp.wave("rising.wav", RATE, 40.0, |t| t / 100.0);
    let (player, mut tape, _news) = studio();
    player.set_sound(&rising, 1.0);
    player.set_playing(true);
    tape.settle();
    assert!(near(tape.after(20.0), 0.2 * LIFT, 0.02));
    player.set_playing(false);
    tape.after(3.0);
    tape.settle();
    player.set_playing(true);
    tape.settle();
    let later = tape.after(3.0) / LIFT;
    assert!(later > 0.22 && later < 0.27, "{later}");
}

#[test]
fn a_broken_file_is_reported_and_the_others_play() {
    let temp = Temp::new();
    let path = temp.0.join("broken.ogg");
    std::fs::write(&path, b"OggS this is no sound").unwrap();
    let (broken, missing) = (Sound::File(path), Sound::File(temp.0.join("missing.mp3")));
    let (player, mut tape, news) = studio();
    player.set_scene(&[
        (broken.clone(), 1.0),
        (missing.clone(), 1.0),
        (Sound::Rain, 1.0),
    ]);
    player.set_playing(true);
    tape.settle();
    let failed: Vec<_> = news.try_iter().collect();
    for sound in [&broken, &missing] {
        assert!(
            failed
                .iter()
                .any(|event| matches!(event, Event::Failed { sound: s, .. } if s == sound)),
            "{failed:?}"
        );
    }
    assert_eq!(failed.len(), 2);
    assert!(power(&tape.seconds(2.0)) > 0.0);
    assert!(player.level(&Sound::Rain) > 0.0);
}

#[test]
fn more_sounds_than_places_wait_for_their_turn() {
    let temp = Temp::new();
    let sounds: Vec<_> = (0..SLOTS + 2)
        .map(|at| (temp.wave(&format!("{at}.wav"), 8_000, 1.0, |_| 0.01), 1.0))
        .collect();
    let (player, mut tape, _news) = studio();
    player.set_scene(&sounds);
    player.set_playing(true);
    let mut heard = |what: &str, wanted: &dyn Fn(&[bool]) -> bool| {
        wait_for(what, || {
            tape.seconds(0.1);
            let on: Vec<_> = sounds
                .iter()
                .map(|(sound, _)| player.level(sound) > 0.0)
                .collect();
            wanted(&on)
        });
    };
    let first = |on: &[bool]| on[..SLOTS] == [true; SLOTS] && on[SLOTS..] == [false; 2];
    heard("the first places", &first);
    player.remove_sound(&sounds[0].0);
    player.remove_sound(&sounds[1].0);
    heard("the others", &|on| {
        on[..2] == [false; 2] && on[2..] == [true; SLOTS]
    });
}

#[test]
fn rendering_neither_allocates_nor_frees() {
    let temp = Temp::new();
    let long = temp.wave("long.wav", 44_100, 30.0, |t| (t * 500.0).sin() * 0.1);
    let (player, mut tape) = Player::offline(44_100, |_| ()).unwrap();
    let mut scene: Vec<_> = Sound::BUILT_IN.map(|sound| (sound, 0.7)).to_vec();
    scene.push((long, 0.7));
    player.set_scene(&scene);
    player.set_playing(true);
    tape.settle();
    let mut out = vec![0.0; 882];
    let calls = |tape: &mut Tape, out: &mut [f32]| {
        let before = CALLS.get();
        (0..300).for_each(|_| tape.render(out));
        CALLS.get() - before
    };
    assert_eq!(calls(&mut tape, &mut out), 0);
    player.set_playing(false);
    assert_eq!(
        calls(&mut tape, &mut out),
        0,
        "while the sounds are given back"
    );
    assert_eq!(out.iter().fold(0.0f32, |most, x| most.max(x.abs())), 0.0);
}

/// A device that can be pulled out.
#[derive(Default)]
struct World {
    rate: Mutex<Option<u32>>,
    changed: AtomicBool,
    opened: AtomicU64,
    closed: AtomicU64,
    waits: AtomicU64,
    heard: AtomicU64,
}
struct Fake(Arc<World>);
impl Output for Fake {
    fn open(&mut self) -> Result<u32, Refusal> {
        self.0.changed.store(false, Ordering::Release);
        let rate = *self.0.rate.lock().unwrap();
        rate.inspect(|_| {
            self.0.opened.fetch_add(1, Ordering::AcqRel);
        })
        .ok_or(Refusal::Nothing)
    }
    fn close(&mut self) {
        self.0.closed.fetch_add(1, Ordering::AcqRel);
    }
    fn rest(&mut self) {}
    fn wait(&mut self, wake: &Wake) -> Woken {
        self.0.waits.fetch_add(1, Ordering::AcqRel);
        let woken = unsafe { WaitForSingleObject(wake.handle(), 2) };
        if self.0.changed.load(Ordering::Acquire) {
            Woken::Lost
        } else if woken == WAIT_OBJECT_0 {
            Woken::Called
        } else {
            Woken::Room
        }
    }
    fn pause(&mut self, wake: &Wake, time: Option<Duration>) {
        self.0.waits.fetch_add(1, Ordering::AcqRel);
        let time = time.map_or(INFINITE, |time| time.as_millis() as u32 + 1);
        unsafe { WaitForSingleObject(wake.handle(), time) };
    }
    fn fill(&mut self, mix: &mut dyn FnMut(&mut [f32], usize)) -> Result<(), ()> {
        if self.0.rate.lock().unwrap().is_none() {
            return Err(());
        }
        let mut out = [0.0; 480 * 6];
        mix(&mut out, 6);
        assert!(out.chunks(6).all(|frame| frame[2..] == [0.0; 4]));
        if out.iter().any(|x| *x != 0.0) {
            self.0.heard.fetch_add(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn stage(rate: Option<u32>) -> (Player, Arc<World>, Receiver<Event>) {
    let (tell, news) = mpsc::channel();
    let notify = move |event| {
        let _ = tell.send(event);
    };
    let desk = Desk::new(Clock::Real(Instant::now()), Box::new(notify)).unwrap();
    let mut player = Player::with(desk).unwrap();
    let world = Arc::new(World::default());
    *world.rate.lock().unwrap() = rate;
    let (desk, output) = (player.desk.clone(), Fake(world.clone()));
    player
        .spawn("fake", move || render::run(desk, output))
        .unwrap();
    (player, world, news)
}

fn count(number: &AtomicU64) -> u64 {
    number.load(Ordering::Acquire)
}

#[test]
fn the_device_may_change_and_vanish() {
    let (player, world, news) = stage(Some(48_000));
    let plug = |rate| {
        *world.rate.lock().unwrap() = rate;
        world.changed.store(true, Ordering::Release);
        player.desk.wake.signal();
    };
    player.set_scene(&[(Sound::Rain, 1.0), (Sound::Tram, 1.0)]);
    player.set_playing(true);
    wait_for("the first sound", || count(&world.heard) > 5);

    plug(Some(44_100));
    let before = count(&world.heard);
    wait_for("the second device", || {
        count(&world.opened) == 2 && count(&world.heard) > before + 5
    });

    plug(None);
    let time = Duration::from_secs(10);
    assert_eq!(news.recv_timeout(time), Ok(Event::Device(false)));
    wait_for("memory is freed", || {
        player.desk.plan().places.iter().all(Option::is_none)
    });
    // Nothing runs while there is no device.
    std::thread::sleep(Duration::from_millis(100));
    let waits = count(&world.waits);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(count(&world.waits), waits);

    plug(Some(96_000));
    assert_eq!(news.recv_timeout(time), Ok(Event::Device(true)));
    let before = count(&world.heard);
    wait_for("the scene goes on", || count(&world.heard) > before + 5);
}

#[test]
fn silence_closes_the_device_and_wakes_nobody() {
    let (player, world, _news) = stage(Some(48_000));
    player.set_sound(&Sound::Birds, 1.0);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(count(&world.opened), 0, "nothing plays yet");
    player.set_playing(true);
    wait_for("birds", || count(&world.heard) > 5);
    player.set_muted(true);
    wait_for("silence", || count(&world.closed) == 1);
    wait_for("memory is freed", || {
        player.desk.plan().places.iter().all(Option::is_none)
    });
    std::thread::sleep(Duration::from_millis(100));
    let waits = count(&world.waits);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(count(&world.waits), waits);
    player.set_muted(false);
    wait_for("birds again", || count(&world.opened) == 2);
}

#[test]
fn the_sleep_timer_runs_without_a_device() {
    let (player, _world, news) = stage(None);
    player.set_sound(&Sound::Birds, 1.0);
    player.set_sleep(Some(Duration::from_secs(3)));
    player.set_playing(true);
    let time = Duration::from_secs(10);
    assert_eq!(news.recv_timeout(time), Ok(Event::Device(false)));
    assert_eq!(news.recv_timeout(time), Ok(Event::Slept));
    assert!(!player.playing());
}

/// The real device, but every sample that reaches it is zero.
struct Hushed(wasapi::Device, Arc<World>);
impl Output for Hushed {
    fn open(&mut self) -> Result<u32, Refusal> {
        let rate = self.0.open()?;
        *self.1.rate.lock().unwrap() = Some(rate);
        self.1.opened.fetch_add(1, Ordering::AcqRel);
        Ok(rate)
    }
    fn close(&mut self) {
        self.0.close();
        self.1.closed.fetch_add(1, Ordering::AcqRel);
    }
    fn rest(&mut self) {
        self.0.rest();
    }
    fn wait(&mut self, wake: &Wake) -> Woken {
        self.0.wait(wake)
    }
    fn pause(&mut self, wake: &Wake, time: Option<Duration>) {
        self.0.pause(wake, time);
    }
    fn fill(&mut self, mix: &mut dyn FnMut(&mut [f32], usize)) -> Result<(), ()> {
        self.0.fill(&mut |out, channels| {
            mix(out, channels);
            out.fill(0.0);
            self.1.heard.fetch_add(1, Ordering::AcqRel);
        })
    }
}

/// Opens the default sound device for a few seconds and plays silence on it. It changes no setting.
#[test]
#[ignore = "opens the real sound device, with all samples at zero"]
fn the_real_device_takes_silence() {
    let desk = Desk::new(
        Clock::Real(Instant::now()),
        Box::new(|event| println!("{event:?}")),
    );
    let mut player = Player::with(desk.unwrap()).unwrap();
    let world = Arc::new(World::default());
    let (desk, seen) = (player.desk.clone(), world.clone());
    player
        .spawn("real", move || {
            let device = wasapi::Device::new(desk.clone()).unwrap();
            render::run(desk, Hushed(device, seen));
        })
        .unwrap();
    player.set_scene(&Sound::BUILT_IN.map(|sound| (sound, 1.0)));
    player.set_playing(true);
    wait_for("the device", || count(&world.heard) > 200);
    println!("{:?} frames per second", world.rate.lock().unwrap());
    player.set_playing(false);
    wait_for("the end", || count(&world.closed) == 1);
}
