//! Measures the bar and the screens with real windows that lie outside of every monitor. Nothing is put into this PC,
//! the pointer moves are given to the program directly. Usage, with TSUTA_HOME set to an empty folder
//!     bench_win [demo|real] [size=2560x1600] [dpi=144] [rest=20] [rounds=30]
//! With demo the contents are those of the pictures and no engine runs. With real the engines of this PC run, and
//! only numbers are written.

use std::time::{Duration, Instant};
use trellis_words::Language;
use tsuta_ui::geometry::Point;
use tsuta_win::demo::{self, Demo};
use tsuta_win::engine::Reply;
use tsuta_win::engines::Engines;
use tsuta_win::host::{Host, Options, Stand};
use tsuta_win::panel::{Mods, Pointer};
use tsuta_win::screens::Screen;
use tsuta_win::settings;
use tsuta_win::state::{Command, Part, What};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread};
use windows::Win32::System::WindowsProgramming::{QueryProcessCycleTime, QueryThreadCycleTime};

const SCREENS: [Screen; 5] = [Screen::Sheet, Screen::Sound, Screen::Find, Screen::Tidy, Screen::Resume];

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| arguments.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    let number = |name: &str, usual: u64| option(name).map_or(usual, |number| number.parse().expect("a number"));
    assert!(std::env::var_os("TSUTA_HOME").is_some(), "set TSUTA_HOME to an empty folder");
    let real = arguments.iter().any(|word| word == "real");
    let (width, height) = option("size").and_then(|size| size.split_once('x')).unwrap_or(("2560", "1600"));
    let (width, height) = (width.parse().expect("a width"), height.parse().expect("a height"));
    let dpi = number("dpi", 144) as u32;
    let (rest, rounds) = (Duration::from_secs(number("rest", 20)), number("rounds", 30));
    Language::Korean.select();

    let speed = cycles_in_a_second();
    let started = Instant::now();
    let options = Options { stand: Stand::Aside { width, height, dpi }, monitor: None, keys: false };
    let mut host = Host::start(options, |window| {
        if real {
            let shell = tsuta_shell::Options::default();
            let (engines, state) = Engines::start(window, tsuta_win::glass::WM_NEWS, &settings::home(), shell, false)?;
            return Ok((Box::new(engines), state));
        }
        let mut engine = Demo::new(None);
        let mut state = demo::state(false);
        engine.dress(&mut state);
        Ok((Box::new(engine), state))
    })
    .expect("the bar starts");
    while host.program.borrow().panes.iter().any(|pane| host.program.borrow().waits_to_paint(pane)) {
        turn(&mut host, 1);
    }
    println!("start to the first picture of the bar  {}", ms(started.elapsed()));

    let mut bench = Bench { host, speed };
    bench.run(Duration::from_secs(10));
    println!("private memory 10 s after the start    {}", memory());
    println!("processor at rest, {:>3} s               {:.4} % of a core", rest.as_secs(), bench.busy(rest));
    bench.sweep();
    bench.run(Duration::from_secs(8));
    bench.changes(rounds);
    for screen in SCREENS {
        bench.opening(screen, rounds);
    }
    bench.run(Duration::from_secs(10));
    println!("private memory 10 s after all screens  {}", memory());
    println!("processor at rest, {:>3} s               {:.4} % of a core", rest.as_secs(), bench.busy(rest));
    bench.host.program.borrow_mut().command(Command::Quit);
    bench.host.run(None);
}

struct Bench {
    host: Host,
    /// Cycles of a core in a second.
    speed: f64,
}

fn turn(host: &mut Host, milliseconds: u64) {
    host.turn(Some(Instant::now() + Duration::from_millis(milliseconds)), None);
}

impl Bench {
    fn run(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.host.turn(Some(end), None);
        }
    }

    /// How much of a core all threads of the program take, in percent.
    fn busy(&mut self, time: Duration) -> f64 {
        let (cycles, start) = (process_cycles(), Instant::now());
        self.run(time);
        (process_cycles() - cycles) as f64 / self.speed / start.elapsed().as_secs_f64() * 100.0
    }

    /// The pointer goes to and fro over the whole bar for four seconds, with 125 places a second.
    fn sweep(&mut self) {
        const PLACES: u32 = 500;
        let (bar, width) = {
            let program = self.host.program.borrow();
            let bar = program.panes.iter().find(|pane| pane.is_bar()).expect("a bar");
            (bar.number, bar.shown.area.w)
        };
        let (cycles, start) = (process_cycles(), Instant::now());
        for place in 0..PLACES {
            let part = place as f32 / 250.0;
            let x = if part < 1.0 { part } else { 2.0 - part } * width;
            self.host.program.borrow_mut().pointer(bar, Pointer::Move(Point { x, y: 20.0 }), Mods::default());
            let next = start + Duration::from_millis(8) * (place + 1);
            while Instant::now() < next {
                self.host.turn(Some(next), None);
            }
        }
        let share = (process_cycles() - cycles) as f64 / self.speed / start.elapsed().as_secs_f64() * 100.0;
        self.host.program.borrow_mut().pointer(bar, Pointer::Leave, Mods::default());
        println!("pointer over the bar, 4 s              {share:.2} % of a core");
    }

    /// Painting times of things that change in the bar at rest.
    fn changes(&mut self, rounds: u64) {
        let mut clock = Vec::new();
        let mut rings = Vec::new();
        let (cycles, mut spent) = (process_cycles(), 0.0);
        for round in 0..rounds {
            let mut now = self.host.program.borrow().state.now;
            now.minute = (now.minute + 1) % 1440;
            clock.push(self.painted(|program| program.minute(now)));
            rings.push(self.painted(|program| {
                if let Some(load) = &mut program.state.load {
                    load.processor = round as f32 / rounds as f32;
                }
                program.take_over(Reply { changed: vec![What::Load], commands: Vec::new() });
                program.settle();
            }));
        }
        spent += (process_cycles() - cycles) as f64 / self.speed * 1000.0;
        println!("processor for one of these changes      {:.2} ms", spent / rounds as f64 / 2.0);
        print_times("painting a new minute", &mut clock);
        print_times("painting a ring", &mut rings);
    }

    /// Changes something and paints it at once.
    fn painted(&mut self, change: impl FnOnce(&mut tsuta_win::program::Program<tsuta_win::glass::Glass>)) -> Duration {
        self.run(Duration::from_millis(40));
        let mut program = self.host.program.borrow_mut();
        let start = Instant::now();
        change(&mut program);
        program.paint();
        start.elapsed()
    }

    /// From the command to the moment Windows has the first picture. The first round has to make the window.
    fn opening(&mut self, screen: Screen, rounds: u64) {
        let mut times = Vec::new();
        let mut moving = 0.0;
        for _ in 0..rounds {
            let (start, cycles) = (Instant::now(), process_cycles());
            self.host.program.borrow_mut().command(Command::Open(screen, Part::Usual));
            while self.waits(screen) {
                turn(&mut self.host, 1);
            }
            times.push(start.elapsed());
            self.run(Duration::from_millis(900));
            self.host.program.borrow_mut().command(Command::Close(screen));
            self.run(Duration::from_millis(600));
            moving += (process_cycles() - cycles) as f64 / self.speed * 1000.0;
        }
        let first = times.remove(0);
        println!("{}, the first time {}", screen.name(), ms(first));
        print_times("  open again", &mut times);
        println!("  processor for opening and closing    {:.1} ms", moving / rounds as f64);
        println!("  private memory afterwards            {}", memory());
        // The window goes after its rest, and the next opening starts anew.
        self.run(Duration::from_secs(8));
        let start = Instant::now();
        self.host.program.borrow_mut().command(Command::Open(screen, Part::Usual));
        while self.waits(screen) {
            turn(&mut self.host, 1);
        }
        println!("  after a rest                         {}", ms(start.elapsed()));
        self.run(Duration::from_millis(900));
        self.host.program.borrow_mut().command(Command::Close(screen));
        self.run(Duration::from_secs(8));
    }

    fn waits(&self, screen: Screen) -> bool {
        let program = self.host.program.borrow();
        program.screen(screen).is_none_or(|pane| program.waits_to_paint(pane))
    }
}

fn ms(time: Duration) -> String {
    format!("{:.2} ms", time.as_secs_f64() * 1000.0)
}

fn print_times(name: &str, times: &mut [Duration]) {
    times.sort();
    let part = |part: usize| ms(times[(times.len() * part / 100).min(times.len() - 1)]);
    println!("{name:<38} middle {}, p95 {}, worst {}", part(50), part(95), part(100));
}

fn process_cycles() -> u64 {
    let mut cycles = 0;
    let _ = unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut cycles) };
    cycles
}

/// Keeps one core busy for a moment and counts.
fn cycles_in_a_second() -> f64 {
    let count = || {
        let mut cycles = 0;
        let _ = unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
        cycles
    };
    let best = |_| {
        let (start, before) = (Instant::now(), count());
        while start.elapsed() < Duration::from_millis(60) {
            std::hint::spin_loop();
        }
        (count() - before) as f64 / start.elapsed().as_secs_f64()
    };
    (0..5).map(best).fold(0.0, f64::max)
}

fn memory() -> String {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let _ = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    format!("{:.1} MB", counters.PrivateUsage as f64 / 1_048_576.0)
}
