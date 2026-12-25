//! Measures what windows of Tsuta Win cost: the first picture, later ones as a whole and in part, and the memory
//! before and after they were released. The windows are never shown. Usage
//!     measure_surface [card=none|sheet|all] [width=3840] [height=2160] [scale=1.5] [rounds=300]
//! The processor draws whatever is not left to the graphics card.

use std::time::{Duration, Instant};
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::desk::{BAR_HEIGHT, Ground};
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::graphics::{Device, Surface, graphics_card};
use tsuta_ui::theme::{DESK_DARK, Desk};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

const DESK: &Desk = &DESK_DARK;

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let text = |name: &str| arguments.iter().find_map(|word| word.strip_prefix(name)?.strip_prefix('='));
    let option = |name: &str, usual: f32| text(name).map_or(usual, |value| value.parse().expect("expected a number"));
    let (width, height) = (option("width", 3840.0) as u32, option("height", 2160.0) as u32);
    let (scale, rounds) = (option("scale", 1.5), option("rounds", 300.0) as usize);
    println!("before anything              {}", memory(None));

    let start = Instant::now();
    let device = if text("card") == Some("all") { Device::on(graphics_card()?)? } else { Device::quick()? };
    println!("device after {:.1} ms         {}", millis(start.elapsed()), memory(Some(&device)));
    let mut canvas = Canvas::new(device.clone())?;
    let clock = Clock::new(&device)?;

    let bar = (width, (BAR_HEIGHT * scale) as u32);
    let window = Hidden::new(bar)?;
    let start = Instant::now();
    let mut surface = Surface::new(&device, window.0, bar)?;
    let first = steps(&mut surface, &mut canvas, scale, |canvas| paint_bar(canvas, scale, bar))?;
    println!("bar: {first}, together {:.1} ms", millis(start.elapsed()));
    println!("with the bar                 {}", memory(Some(&device)));
    let whole = clock.time(rounds, || {
        surface.wait();
        timed(|| surface.draw(&device, 96.0 * scale, |_| paint_bar(&mut canvas, scale, bar)))
    })?;
    println!("bar, whole                   {whole}");
    let across = bar.0 as f32 / scale;
    let change = Rect::new(across - 170.0, 0.0, 170.0, BAR_HEIGHT);
    let part = clock.time(rounds, || {
        surface.wait();
        timed(|| {
            surface.draw_parts(&device, 96.0 * scale, &[change], |_, area| {
                if area.x < change.x - 1.0 {
                    return paint_bar(&mut canvas, scale, bar);
                }
                canvas.begin(scale);
                canvas.bar_ground(Rect::new(0.0, 0.0, across, BAR_HEIGHT), DESK, Ground::Glass, true);
                paint_clock(&mut canvas, across);
            })
        })
    })?;
    println!("bar, only the clock          {part}");

    let sheet = (width, height);
    let below = Hidden::new(sheet)?;
    if text("card") != Some("sheet") {
        return sheets(&mut canvas, &below, sheet, scale, rounds / 3);
    }
    for _ in 0..2 {
        let start = Instant::now();
        let device = Device::on(graphics_card()?)?;
        println!("card for the sheet after {:.1} ms {}", millis(start.elapsed()), memory(Some(&device)));
        sheets(&mut Canvas::new(device)?, &below, sheet, scale, rounds / 3)?;
        std::thread::sleep(Duration::from_millis(500));
        println!("without the card again       {}", memory(None));
    }
    Ok(())
}

fn sheets(canvas: &mut Canvas, below: &Hidden, sheet: (u32, u32), scale: f32, rounds: usize) -> Result<()> {
    let device = canvas.device.clone();
    let clock = Clock::new(&device)?;
    let mut large = Surface::without_pictures(below.0, sheet)?;
    for round in 1..=3 {
        let start = Instant::now();
        let first = steps(&mut large, canvas, scale, |canvas| paint_sheet(canvas, scale, sheet))?;
        println!("sheet {round}: {first}, together {:.1} ms", millis(start.elapsed()));
        println!("with the sheet               {}", memory(Some(&device)));
        let frame = clock.time(rounds, || {
            large.wait();
            timed(|| large.draw(&device, 96.0 * scale, |_| paint_sheet(canvas, scale, sheet)))
        })?;
        println!("sheet, whole                 {frame}");
        large.release();
        let start = Instant::now();
        if round == 2 {
            println!("the sheet is only released");
        } else {
            canvas.cool();
            println!("cooled in {:.1} ms", millis(start.elapsed()));
        }
        std::thread::sleep(Duration::from_millis(500));
        println!("half a second later          {}", memory(Some(&device)));
    }
    Ok(())
}

/// Where the time of one picture goes.
fn steps(surface: &mut Surface, canvas: &mut Canvas, scale: f32, paint: impl FnOnce(&mut Canvas)) -> Result<String> {
    let device = canvas.device.clone();
    let start = Instant::now();
    let (mut begun, mut painted) = (start, start);
    surface.draw(&device, 96.0 * scale, |_| {
        begun = Instant::now();
        paint(canvas);
        painted = Instant::now();
    })?;
    let (buffers, painting) = (millis(begun - start), millis(painted - begun));
    Ok(format!("buffers {buffers:.1} ms, painting {painting:.1} ms, showing {:.1} ms", millis(painted.elapsed())))
}

fn timed(draw: impl FnOnce() -> Result<()>) -> Result<Duration> {
    let start = Instant::now();
    draw()?;
    Ok(start.elapsed())
}

fn paint_bar(canvas: &mut Canvas, scale: f32, (width, _): (u32, u32)) {
    canvas.begin(scale);
    let width = width as f32 / scale;
    canvas.bar_ground(Rect::new(0.0, 0.0, width, BAR_HEIGHT), DESK, Ground::Glass, true);
    canvas.emblem(Emblem::MarkDusk, Rect::new(width / 2.0 - 160.0, 8.0, 27.0, 27.0), 1.0);
    for index in 0..10 {
        let x = width / 2.0 - 120.0 + index as f32 * 42.0;
        canvas.emblem(Emblem::Folder(Tone::ALL[index % 8]), Rect::new(x, 8.0, 27.0, 27.0), 1.0);
    }
    for (index, name) in ["CPU 18", "RAM 46", "GPU 9"].into_iter().enumerate() {
        let x = width - 420.0 + index as f32 * 80.0;
        canvas.gauge(Point { x, y: 22.0 }, 0.3, DESK);
        let area = Rect::new(x + 18.0, 0.0, 60.0, BAR_HEIGHT);
        canvas.text(name, area, Style::new(12.0, Weight::Regular).tabular(), DESK.ink_soft);
    }
    paint_clock(canvas, width);
}

fn paint_clock(canvas: &mut Canvas, width: f32) {
    let style = Style::new(13.0, Weight::Semibold).tabular();
    canvas.text("오후 6:24", Rect::new(width - 160.0, 0.0, 70.0, BAR_HEIGHT), style, DESK.ink);
    canvas.text("12월 25일 금", Rect::new(width - 90.0, 0.0, 84.0, BAR_HEIGHT), style, DESK.ink_soft);
}

fn paint_sheet(canvas: &mut Canvas, scale: f32, (width, height): (u32, u32)) {
    canvas.begin(scale);
    let whole = Rect::new(0.0, 0.0, width as f32 / scale, height as f32 / scale);
    let area = whole.inset(56.0, 60.0);
    canvas.pane(area, DESK, Ground::Glass);
    let style = Style::new(15.0, Weight::Regular);
    for index in 0..240 {
        let place = Rect::new(area.x + 30.0 + (index % 8) as f32 * 180.0, area.y + 30.0 + (index / 8) as f32 * 38.0, 170.0, 36.0);
        canvas.emblem(Emblem::Folder(Tone::ALL[index % 8]), Rect::new(place.x, place.y + 6.0, 24.0, 24.0), 1.0);
        canvas.text(&format!("관찰 기록 {index}"), Rect::new(place.x + 34.0, place.y, 130.0, 36.0), style, DESK.ink);
    }
}

struct Hidden(HWND);

impl Hidden {
    fn new((width, height): (u32, u32)) -> Result<Hidden> {
        let extra = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let (class, width, height) = (w!("STATIC"), width as i32, height as i32);
        let made = unsafe { CreateWindowExW(extra, class, None, WS_POPUP, 0, 0, width, height, None, None, None, None)? };
        Ok(Hidden(made))
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Asks the graphics card how long it worked.
struct Clock {
    context: ID3D11DeviceContext,
    span: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
}

impl Clock {
    fn new(device: &Device) -> Result<Clock> {
        let query = |kind| {
            let mut made = None;
            let about = D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 };
            unsafe { device.d3d.CreateQuery(&about, Some(&mut made))? };
            made.ok_or_else(windows::core::Error::empty)
        };
        Ok(Clock {
            context: unsafe { device.d3d.GetImmediateContext()? },
            span: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            start: query(D3D11_QUERY_TIMESTAMP)?,
            end: query(D3D11_QUERY_TIMESTAMP)?,
        })
    }

    /// Median and 95th percentile of the processor and the graphics card.
    fn time(&self, rounds: usize, mut draw: impl FnMut() -> Result<Duration>) -> Result<String> {
        let (mut processor, mut card) = (Vec::new(), Vec::new());
        for _ in 0..rounds {
            unsafe {
                self.context.Begin(&self.span);
                self.context.End(&self.start);
                processor.push(millis(draw()?));
                self.context.End(&self.end);
                self.context.End(&self.span);
                let span = self.answer(&self.span, |span: &D3D11_QUERY_DATA_TIMESTAMP_DISJOINT| span.Frequency > 0);
                let (start, end): (u64, u64) = (self.answer(&self.start, |at| *at > 0), self.answer(&self.end, |at| *at > 0));
                if !span.Disjoint.as_bool() && span.Frequency > 0 {
                    card.push((end - start) as f64 * 1000.0 / span.Frequency as f64);
                }
            }
        }
        let show = |mut times: Vec<f64>| {
            times.sort_by(f64::total_cmp);
            let at = |part: f64| times.get((times.len() as f64 * part) as usize).copied().unwrap_or(f64::NAN);
            format!("{:.3} ms, 95th percentile {:.3} ms", at(0.5), at(0.95))
        };
        Ok(format!("processor {}  graphics card {}", show(processor), show(card)))
    }

    /// Asking goes on until the answer is there, because a query that is not ready reports no failure.
    unsafe fn answer<T: Default>(&self, query: &ID3D11Query, is_there: impl Fn(&T) -> bool) -> T {
        let mut value = T::default();
        let start = Instant::now();
        while !is_there(&value) && start.elapsed() < Duration::from_millis(200) {
            let place = Some((&raw mut value).cast());
            let _ = unsafe { self.context.GetData(query, place, size_of::<T>() as u32, 0) };
        }
        value
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn memory(device: Option<&Device>) -> String {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let known = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) }.is_ok();
    let own = if known { counters.PrivateUsage as f64 / 1048576.0 } else { f64::NAN };
    let card = device.and_then(|device| unsafe {
        let adapter: IDXGIAdapter3 = device.d3d.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.cast().ok()?;
        let mut about = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut about).ok()?;
        Some(format!(", graphics memory {:.1} MB", about.CurrentUsage as f64 / 1048576.0))
    });
    format!("private {own:.1} MB{}", card.unwrap_or_default())
}
