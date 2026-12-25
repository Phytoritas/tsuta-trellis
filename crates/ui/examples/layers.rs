//! Shows the layers of a hidden window as Windows composes them, next to the picture that a stage without a window
//! paints of the same moment. Both should be alike.
//!
//! cargo run -p tsuta-ui --example layers -- <folder>

use std::time::{Duration, Instant};
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::figures::Figures;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::graphics::{Device, Surface};
use tsuta_ui::layers::{Motion, Ring, Stage};
use tsuta_ui::motion::Curve;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::UI::Composition::Visual;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

const SIZE: (u32, u32) = (640, 360);

/// Returns a change for later, when every movement has ended.
fn fill(stage: &Stage, canvas: &mut Canvas) -> impl FnOnce(&Stage) + use<> {
    let photo = trellis_files::api::Picture {
        width: 640,
        height: 360,
        pixels: (0..640 * 360u32).flat_map(|at| [(at / 640 / 2) as u8, 120, (at % 640 / 3) as u8, 255]).collect(),
    };
    stage.below.add(&stage.photo(&std::sync::Arc::new(photo), 640.0, 360.0));
    let ring = stage.ring(Ring { most: 60.0, ..Ring::new(30.0, 4.0, Color::rgb(0xFFFFFF)) });
    ring.move_to(Point { x: 120.0, y: 110.0 }, Motion::AT_ONCE);
    ring.part_to(0.7, Motion::AT_ONCE);
    ring.radius_to(50.0, Motion::new(200, Curve::EVEN));
    stage.above.add(&ring);
    let dashed = stage.ring(Ring { dashes: Some((0.0, 2.6)), ..Ring::new(40.0, 3.0, Color::rgb(0xFFE08A)) });
    dashed.move_to(Point { x: 260.0, y: 110.0 }, Motion::AT_ONCE);
    stage.above.add(&dashed);
    let word = stage.painted(canvas, 200.0, 60.0, |canvas| {
        canvas.round(Rect::new(0.0, 0.0, 200.0, 60.0), 10.0, Color::rgb(0x203028).alpha(0.7));
        let style = Style::new(20.0, Weight::Bold);
        canvas.text("움직이는 글자", Rect::new(14.0, 16.0, 180.0, 28.0), style, Color::rgb(0xFFFFFF));
    });
    word.move_to(Point { x: 400.0, y: 60.0 }, Motion::new(200, Curve::SETTLE));
    word.fade_to(0.8, Motion::new(200, Curve::EVEN));
    stage.above.add(&word);
    let plate = stage.plate(90.0, 40.0, 12.0, Color::rgb(0x57B07A));
    plate.move_to(Point { x: 430.0, y: 150.0 }, Motion::AT_ONCE);
    plate.turn_to(12.0, Motion::new(200, Curve::EVEN));
    stage.above.add(&plate);
    // Values that are set while something still moves there.
    let jumper = stage.plate(20.0, 20.0, 4.0, Color::rgb(0xE07A5F));
    jumper.move_to(Point { x: 600.0, y: 300.0 }, Motion::new(5000, Curve::EVEN));
    jumper.size_to(200.0, 90.0, Motion::new(5000, Curve::EVEN));
    jumper.move_to(Point { x: 300.0, y: 190.0 }, Motion::AT_ONCE);
    jumper.size_to(50.0, 24.0, Motion::AT_ONCE);
    stage.above.add(&jumper);
    let figures = Figures::new(stage, canvas, Style::new(24.0, Weight::Bold), Color::rgb(0xFFFFFF));
    let mut number = figures.number(stage);
    figures.show(stage, &mut number, "10:00", Point { x: 300.0, y: 230.0 });
    figures.show(stage, &mut number, "9:41", Point { x: 310.0, y: 230.0 });
    stage.above.add(number.layer());
    // The whole window comes down a little, as the floating panes do.
    stage.all.move_to(Point { x: 0.0, y: -10.0 }, Motion::AT_ONCE);
    stage.all.move_to(Point::default(), Motion::new(180, Curve::SETTLE));
    move |stage| {
        plate.move_to(Point { x: 480.0, y: 170.0 }, Motion::AT_ONCE);
        plate.turn_to(-8.0, Motion::AT_ONCE);
        ring.radius_to(40.0, Motion::AT_ONCE);
        word.move_to(Point { x: 390.0, y: 70.0 }, Motion::AT_ONCE);
        word.fade_to(0.5, Motion::AT_ONCE);
        figures.show(stage, &mut number, "12:58", Point { x: 310.0, y: 230.0 });
    }
}

fn content(canvas: &mut Canvas) {
    canvas.round(Rect::new(20.0, 200.0, 220.0, 60.0), 10.0, Color::rgb(0x101820).alpha(0.6));
    let style = Style::new(15.0, Weight::Regular);
    canvas.text("그려진 그림", Rect::new(34.0, 218.0, 200.0, 24.0), style, Color::rgb(0xFFFFFF));
}

fn save(path: &str, device: &Device, texture: &ID3D11Texture2D) -> Result<()> {
    let mut about = D3D11_TEXTURE2D_DESC::default();
    unsafe {
        texture.GetDesc(&mut about);
        about.Usage = D3D11_USAGE_STAGING;
        about.BindFlags = 0;
        about.MiscFlags = 0;
        about.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut copy = None;
        device.d3d.CreateTexture2D(&about, None, Some(&mut copy))?;
        let copy = copy.expect("a texture");
        let context = device.d3d.GetImmediateContext()?;
        context.CopyResource(&copy, texture);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut pixels = Vec::new();
        for row in 0..about.Height as usize {
            let line = (map.pData as *const u8).add(row * map.RowPitch as usize);
            pixels.extend_from_slice(std::slice::from_raw_parts(line, about.Width as usize * 4));
        }
        context.Unmap(&copy, 0);
        write_raw(path, about.Width, about.Height, &pixels);
    }
    Ok(())
}

/// Size and pixels in the order blue, green, red, opacity. The reader makes a picture of it.
fn write_raw(path: &str, width: u32, height: u32, pixels: &[u8]) {
    let mut whole = [width.to_le_bytes(), height.to_le_bytes()].concat();
    whole.extend_from_slice(pixels);
    std::fs::write(path, whole).expect("the folder can be written to");
}

fn pump(time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn main() -> Result<()> {
    let folder = std::env::args().nth(1).expect("a folder");
    let device = Device::quick()?;
    let mut canvas = Canvas::new(device.clone())?;
    let window = unsafe {
        let extra = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        CreateWindowExW(extra, w!("STATIC"), None, WS_POPUP, 0, 0, SIZE.0 as i32, SIZE.1 as i32, None, None, None, None)?
    };
    let mut surface = Surface::new(&device, window, SIZE)?;
    let stage = surface.stage(&device)?;
    // Nobody sees the window, so nothing tells the layers how large it is.
    surface.root().SetSize(windows_numerics::Vector2 { x: SIZE.0 as f32, y: SIZE.1 as f32 })?;
    let start = Instant::now();
    let mut change = Some(fill(&stage, &mut canvas));
    println!("layers made in {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    surface.draw(&device, 96.0, |_| {
        canvas.begin(1.0);
        content(&mut canvas);
    })?;

    let dxgi: IDXGIDevice = device.d3d.cast()?;
    let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
    let item = GraphicsCaptureItem::CreateFromVisual(&surface.root().cast::<Visual>()?)?;
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let size = windows::Graphics::SizeInt32 { Width: SIZE.0 as i32, Height: SIZE.1 as i32 };
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, format, 2, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    session.StartCapture()?;
    let mut last = None;
    let mut count = 0;
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_millis(1200) {
        pump(Duration::from_millis(5));
        if begin.elapsed() > Duration::from_millis(800)
            && let Some(change) = change.take()
        {
            change(&stage);
        }
        if let Ok(frame) = pool.TryGetNextFrame() {
            count += 1;
            if let Some(old) = last.replace(frame) {
                let _ = Direct3D11CaptureFrame::Close(&old);
            }
        }
    }
    println!("{count} frames came");
    if let Some(frame) = last {
        let texture: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
        save(&format!("{folder}/window.raw"), &device, &texture)?;
    }
    session.Close()?;
    pool.Close()?;

    let model = Stage::without_window(&device, 1.0);
    fill(&model, &mut canvas)(&model);
    let whole = Rect::new(0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32);
    let later = Instant::now() + Duration::from_secs(2);
    let picture = canvas.picture_of(SIZE, 1.0, |canvas| model.paint(canvas, whole, later, |_| {}, content))?;
    write_raw(&format!("{folder}/model.raw"), SIZE.0, SIZE.1, &picture.pixels);
    drop(surface);
    unsafe { DestroyWindow(window) }
}
