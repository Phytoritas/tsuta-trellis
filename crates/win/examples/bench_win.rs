//! Measures the bar and the screens with real windows that lie outside of every monitor. Nothing is put into this PC,
//! the pointer moves are given to the program directly. Usage, with TSUTA_HOME set to an empty folder
//!     bench_win [demo|real] [size=2560x1600] [dpi=144] [rest=20] [repeat=1] [rounds=30] [parts=rest,sweep,changes,screens]
//! With parts=first, only=resume opens just Resume. Without only this opens the sheet.
//! In demo only, parts=first only=switcher measures fourteen programs with four windows.
//! parts=sections measures Ctrl+2 through Ctrl+7 then Ctrl+1. start=10 is the initial rest in seconds.
//! only=sheet,sound limits parts=screens to those two. The load at rest is the
//! middle of the repeated rests, and a table tells which thread it came from and what had happened on the PC.
//! With demo the contents are those of the pictures and no engine runs. With real the engines of this PC run, and
//! only numbers are written.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use trellis_words::Language;
use tsuta_ui::geometry::Point;
use tsuta_win::demo::{self, Demo};
use tsuta_win::engine::Reply;
use tsuta_win::engines::Engines;
use tsuta_win::host::{Host, Options, Stand};
use tsuta_win::panel::{Key, Mods, Pointer};
use tsuta_win::screens::Screen;
use tsuta_win::settings;
use tsuta_win::state::{Command, Part, What};
use windows::Wdk::System::Threading::{NtQueryInformationThread, ThreadQuerySetWin32StartAddress};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::*;
use windows::Win32::System::WindowsProgramming::{QueryProcessCycleTime, QueryThreadCycleTime};
use windows::core::{HSTRING, PCWSTR};

const SCREENS: [Screen; 6] = [Screen::Sheet, Screen::Sound, Screen::Tidy, Screen::Resume, Screen::Drawer, Screen::Moments];

#[test]
fn benchmark_uses_the_shipping_heap() {
    use windows::Win32::UI::WindowsAndMessaging::RT_MANIFEST;
    // The application manifest has resource ID 1. Check what Windows loads
    // so a build script that only links the main binary cannot pass.
    unsafe {
        let id = PCWSTR(1u16 as _);
        let resource = FindResourceW(None, id, RT_MANIFEST);
        assert!(!resource.0.is_null());
        let length = SizeofResource(None, resource);
        let data = LockResource(LoadResource(None, resource).unwrap());
        assert!(!data.is_null() && length > 0);
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), length as usize);
        assert!(std::str::from_utf8(bytes).unwrap().contains(">SegmentHeap</heapType>"));
    }
}

fn main() {
    if trellis_files::serve_pages() || tsuta_shell::windows::serve_looks() {
        return;
    }
    trellis_files::keep_shell_apart();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| arguments.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    let number = |name: &str, usual: u64| option(name).map_or(usual, |number| number.parse().expect("a number"));
    assert!(std::env::var_os("TSUTA_HOME").is_some(), "set TSUTA_HOME to an empty folder");
    let real = arguments.iter().any(|word| word == "real");
    let (width, height) = option("size").and_then(|size| size.split_once('x')).unwrap_or(("2560", "1600"));
    let (width, height) = (width.parse().expect("a width"), height.parse().expect("a height"));
    let dpi = number("dpi", 144) as u32;
    let (rest, repeat, rounds) = (Duration::from_secs(number("rest", 20)), number("repeat", 1), number("rounds", 30));
    let parts = option("parts").unwrap_or("rest,sweep,changes,screens");
    let does = |part: &str| parts.split(',').any(|word| word == part);
    if !real && option("lang") == Some("en") { Language::English } else { Language::Korean }.select();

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
    let start = number("start", 10);
    bench.run(Duration::from_secs(start));
    println!("private memory {start} s after the start    {}", memory());
    println!("idle drawing completed                 {}", u8::from(bench.host.is_prepared()));
    if does("first") || does("sections") {
        let screen = if does("sections") {
            Screen::Sheet
        } else {
            let name = option("only").unwrap_or("sheet");
            Screen::from_name(name)
                .filter(|screen| SCREENS.contains(screen) || (!real && *screen == Screen::Switcher))
                .expect("one screen for parts=first")
        };
        bench.fill(screen);
        let (start, cycles, own) = (Instant::now(), process_cycles(), own_cycles());
        bench.open(screen);
        let (time, own, all) = (start.elapsed(), own_cycles() - own, process_cycles() - cycles);
        println!("{:<39}{}", format!("the {}, the first time", screen.name()), ms(time));
        println!("  processor of this thread, of all     {:.2} ms, {:.2} ms", bench.milliseconds(own), bench.milliseconds(all));
        bench.run(Duration::from_secs(1));
        if does("sections") {
            bench.sections(rounds);
        }
    }
    if does("rest") {
        bench.rests(rest, repeat);
    }
    if does("sweep") {
        bench.sweep();
        bench.run(Duration::from_secs(8));
    }
    if does("changes") {
        bench.changes(rounds);
    }
    if does("screens") {
        let only = option("only");
        for screen in SCREENS
            .into_iter()
            .filter(|screen| only.is_none_or(|only| only.split(',').any(|word| Screen::from_name(word) == Some(*screen))))
        {
            bench.opening(screen, rounds);
        }
        bench.run(Duration::from_secs(10));
        println!("private memory 10 s after all screens  {}", memory());
        bench.rests(rest, repeat);
    }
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

    fn milliseconds(&self, cycles: u64) -> f64 {
        cycles as f64 / self.speed * 1000.0
    }

    /// How much of a core all threads of the program take while nobody touches it, and what the PC did meanwhile.
    fn rests(&mut self, time: Duration, repeat: u64) {
        let mut shares = Vec::new();
        let mut threads: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        let mut events: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for _ in 0..repeat {
            let (known, told) = (threads_now(), self.told());
            let (cycles, own, start) = (process_cycles(), own_cycles(), Instant::now());
            let mut turns = 0;
            while start.elapsed() < time {
                self.host.turn(Some(start + time), None);
                turns += 1;
            }
            let (all, own) = (process_cycles() - cycles, own_cycles() - own);
            let minutes = start.elapsed().as_secs_f64() / 60.0;
            shares.push(all as f64 / self.speed / start.elapsed().as_secs_f64() * 100.0);
            let mut left = all.saturating_sub(own);
            let mut names: BTreeMap<String, u64> = BTreeMap::from([("main".to_owned(), own)]);
            for (id, (name, cycles)) in threads_now() {
                let spent = cycles - known.get(&id).map_or(0, |(_, cycles)| *cycles);
                left = left.saturating_sub(spent);
                *names.entry(name).or_default() += spent;
            }
            names.insert("threads that ended".to_owned(), left);
            let spent = names.into_iter().map(|(name, cycles)| (name, self.milliseconds(cycles) / minutes));
            put_together(&mut threads, spent, shares.len());
            let counts = self.told().into_iter().map(|(what, count)| {
                let before = told.get(&what).copied().unwrap_or_default();
                (what, f64::from(count - before) / minutes)
            });
            let turns = ("turns of the loop".to_owned(), f64::from(turns) / minutes);
            put_together(&mut events, counts.chain([turns]), shares.len());
        }
        shares.sort_by(f64::total_cmp);
        let (least, most) = (shares[0], shares[shares.len() - 1]);
        let (middle, seconds) = (shares[shares.len() / 2], time.as_secs());
        println!("processor at rest, {repeat} times {seconds:>3} s       {middle:.4} % of a core, from {least:.4} to {most:.4}");
        let middle = |mut values: Vec<f64>| {
            values.sort_by(f64::total_cmp);
            values[values.len() / 2]
        };
        for (name, values) in threads {
            let value = middle(values);
            if value >= 0.05 {
                println!("  {name:<37}{value:>7.2} ms a minute");
            }
        }
        for (what, values) in events {
            let value = middle(values);
            if value > 0.0 {
                println!("  {what:<37}{value:>7.1} times a minute");
            }
        }
    }

    /// Everything that is counted, since the start.
    fn told(&self) -> BTreeMap<String, u32> {
        let program = self.host.program.borrow();
        let of_pc = tsuta_shell::counts::counts().into_iter().map(|(what, count)| (format!("from Windows, {what:?}"), count));
        let told = program.work.told.iter().map(|(what, count)| (format!("news, {what:?}"), *count));
        of_pc.chain(told).chain([("pictures".to_owned(), program.work.pictures)]).collect()
    }

    fn open(&mut self, screen: Screen) {
        self.host.program.borrow_mut().command(Command::Open(screen, Part::Usual));
        while self.waits(screen) {
            turn(&mut self.host, 1);
        }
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

    fn sections(&mut self, rounds: u64) {
        let number = self.host.program.borrow().screen(Screen::Sheet).expect("open sheet").number;
        let (mut first, mut later) = (Vec::new(), Vec::new());
        for round in 0..rounds {
            for digit in "2345671".chars() {
                self.run(Duration::from_millis(150));
                let start = Instant::now();
                {
                    let mut program = self.host.program.borrow_mut();
                    program.key(number, Key::Letter(digit), Mods { ctrl: true, ..Mods::default() });
                    program.paint();
                }
                while self.waits(Screen::Sheet) {
                    turn(&mut self.host, 1);
                }
                let elapsed = start.elapsed();
                if round == 0 && digit != '1' {
                    first.push(elapsed);
                    println!("  section {digit}                            {}", ms(elapsed));
                } else {
                    later.push(elapsed);
                }
            }
        }
        print_times("  first visit", &mut first);
        print_times("  later visits", &mut later);
    }

    fn fill(&mut self, screen: Screen) {
        // These are empty until the user does something.
        match screen {
            Screen::Drawer => demo::drawer(&mut self.host.program.borrow_mut().state),
            Screen::Moments => demo::moments(&mut self.host.program.borrow_mut().state),
            Screen::Switcher => demo::switcher(&mut self.host.program.borrow_mut().state, 14, 4),
            _ => {}
        }
    }

    /// From the command to the moment Windows has the first picture. The first round has to make the window.
    fn opening(&mut self, screen: Screen, rounds: u64) {
        self.fill(screen);
        let mut times = Vec::new();
        let mut moving = 0.0;
        let mut costs = Vec::new();
        for _ in 0..rounds {
            let (start, cycles) = (Instant::now(), process_cycles());
            self.open(screen);
            times.push(start.elapsed());
            self.run(Duration::from_millis(900));
            self.host.program.borrow_mut().command(Command::Close(screen));
            self.run(Duration::from_millis(600));
            let spent = (process_cycles() - cycles) as f64 / self.speed * 1000.0;
            costs.push(spent);
            moving += spent;
        }
        let first = times.remove(0);
        println!("{}, the first time {}", screen.name(), ms(first));
        if let Some(driver) = driver() {
            println!("  WITH THE GRAPHICS CARD, {driver}");
        }
        print_times("  open again", &mut times);
        println!("  processor for opening and closing    {:.1} ms", moving / rounds as f64);
        if costs.len() > 1 {
            let first = costs.remove(0);
            costs.sort_by(f64::total_cmp);
            println!(
                "  processor first, later middle, worst {:.1} ms, {:.1} ms, {:.1} ms",
                first,
                costs[costs.len() / 2],
                costs.last().unwrap()
            );
        }
        println!("  private memory afterwards            {}", memory());
        // The window goes after its rest, and the next opening starts anew.
        self.run(Duration::from_secs(8));
        let start = Instant::now();
        self.open(screen);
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

/// The driver of a graphics card in this process, which costs memory and time and should never be there.
fn driver() -> Option<&'static str> {
    let drivers = ["nvwgf2umx.dll", "nvldumdx.dll", "igd10iumd64.dll", "igd10um64xe.dll", "amdxx64.dll", "atidxx64.dll"];
    drivers.into_iter().find(|name| unsafe { GetModuleHandleW(&HSTRING::from(*name)) }.is_ok())
}

fn ms(time: Duration) -> String {
    format!("{:.2} ms", time.as_secs_f64() * 1000.0)
}

fn print_times(name: &str, times: &mut [Duration]) {
    if times.is_empty() {
        return;
    }
    times.sort();
    let part = |part: usize| ms(times[(times.len() * part / 100).min(times.len() - 1)]);
    println!("{name:<38} middle {}, p95 {}, worst {}", part(50), part(95), part(100));
}

fn process_cycles() -> u64 {
    let mut cycles = 0;
    let _ = unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut cycles) };
    cycles
}

fn cycles_of(thread: HANDLE) -> u64 {
    let mut cycles = 0;
    let _ = unsafe { QueryThreadCycleTime(thread, &mut cycles) };
    cycles
}

fn own_cycles() -> u64 {
    cycles_of(unsafe { GetCurrentThread() })
}

/// Adds the values of one round. What was not there in earlier rounds counts as nothing.
fn put_together(all: &mut BTreeMap<String, Vec<f64>>, round: impl Iterator<Item = (String, f64)>, rounds: usize) {
    for (name, value) in round {
        let values = all.entry(name).or_default();
        values.resize(rounds - 1, 0.0);
        values.push(value);
    }
    all.values_mut().for_each(|values| values.resize(rounds, 0.0));
}

/// The other threads of this process with their names and the cycles they took so far.
fn threads_now() -> BTreeMap<u32, (String, u64)> {
    let mut found = BTreeMap::new();
    unsafe {
        let (process, own) = (GetCurrentProcessId(), GetCurrentThreadId());
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).expect("a list of threads");
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(list, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == process
                && entry.th32ThreadID != own
                && let Ok(thread) = OpenThread(THREAD_QUERY_INFORMATION, false, entry.th32ThreadID)
            {
                found.insert(entry.th32ThreadID, (name_of(thread), cycles_of(thread)));
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
    found
}

/// The name a thread was given, or the library it began in.
unsafe fn name_of(thread: HANDLE) -> String {
    unsafe {
        let name = GetThreadDescription(thread)
            .ok()
            .and_then(|name| {
                let text = name.to_string().ok();
                let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(name.0.cast())));
                text
            })
            .unwrap_or_default();
        if !name.is_empty() {
            return name;
        }
        let mut start = 0usize;
        let place = (&raw mut start).cast();
        let _ = NtQueryInformationThread(
            thread,
            ThreadQuerySetWin32StartAddress,
            place,
            size_of::<usize>() as u32,
            std::ptr::null_mut(),
        );
        let (mut module, mut letters) = (HMODULE::default(), [0u16; 260]);
        let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let _ = GetModuleHandleExW(flags, PCWSTR(start as *const u16), &mut module);
        let length = GetModuleFileNameW(Some(module), &mut letters) as usize;
        let path = String::from_utf16_lossy(&letters[..length]);
        format!("unnamed, {}", path.rsplit('\\').next().unwrap_or_default().to_lowercase())
    }
}

/// Keeps one core busy for a moment and counts.
fn cycles_in_a_second() -> f64 {
    let count = own_cycles;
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
