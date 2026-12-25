//! Direct3D, Direct2D and DirectWrite devices, and the glass surface of a window.

use crate::geometry::Rect;
use crate::glass::{GlassShape, Light};
use crate::layers::{self, Stage};
use std::cell::{Cell, OnceCell};
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionBrush, CompositionStretch, Compositor, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObjectEx;
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::{BOOL, Interface, Result};
use windows_numerics::Vector2;

/// GPU devices and text factory. One per process, rebuilt when the GPU is lost.
#[derive(Clone)]
pub struct Device {
    pub d3d: ID3D11Device,
    pub d2d_factory: ID2D1Factory1,
    pub context: ID2D1DeviceContext,
    pub dwrite: IDWriteFactory3,
}

impl Device {
    pub fn new() -> Result<Device> {
        Device::on(graphics_card().or_else(|_| driver(D3D_DRIVER_TYPE_WARP))?)
    }

    /// Ready at once, because the processor draws.
    pub fn quick() -> Result<Device> {
        Device::on(driver(D3D_DRIVER_TYPE_WARP).or_else(|_| graphics_card())?)
    }

    pub fn on(d3d: ID3D11Device) -> Result<Device> {
        unsafe {
            let dxgi: IDXGIDevice = d3d.cast()?;
            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dxgi)?;
            let context = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dwrite: IDWriteFactory3 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Device { d3d, d2d_factory, context, dwrite })
        }
    }

    /// True when the GPU was reset and every GPU resource has to be created again.
    pub fn is_lost(&self) -> bool {
        unsafe { self.d3d.GetDeviceRemovedReason().is_err() }
    }

    /// Whether this PC has a graphics card. Without one, as in many virtual machines, Windows shows black in place
    /// of what lies behind a window.
    pub fn has_card(&self) -> bool {
        let factory = || unsafe { self.d3d.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent::<IDXGIFactory1>() };
        let Ok(factory) = factory() else { return true };
        let mut adapters = (0..).map_while(|index| unsafe { factory.EnumAdapters1(index).ok()?.GetDesc1().ok() });
        // The Microsoft Basic Render Driver draws when there is no card. It lacks the software flag while it also
        // serves a screen, so its number decides.
        adapters.any(|about| (about.VendorId, about.DeviceId) != (0x1414, 0x8C))
    }

    /// Gives back the memory the driver and Direct2D keep in reserve. Worth its time only when nothing is going to
    /// be drawn for a while, and never between the start and the end of a picture. Everything in use stays.
    pub fn trim(&self) {
        unsafe {
            if let Ok(device) = self.context.GetDevice() {
                device.ClearResources(0);
            }
            if let Ok(context) = self.d3d.GetImmediateContext() {
                // Swap chains that were let go are really gone after this.
                context.ClearState();
                context.Flush();
            }
            if let Ok(device) = self.d3d.cast::<IDXGIDevice3>() {
                device.Trim();
            }
        }
    }
}

/// Takes a while, because the driver of the graphics card has to be loaded.
pub fn graphics_card() -> Result<ID3D11Device> {
    driver(D3D_DRIVER_TYPE_HARDWARE)
}

fn driver(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut made = None;
    let (none, flags) = (HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT);
    unsafe { D3D11CreateDevice(None, kind, none, flags, None, D3D11_SDK_VERSION, Some(&mut made), None, None)? };
    made.ok_or_else(|| DXGI_ERROR_UNSUPPORTED.into())
}

/// What a window draws on: the blurred desktop below, our own picture above.
///
/// The pictures take most of the memory. They are made with the first drawing, and [`Surface::release`] lets them go
/// while the window is out of sight. The next drawing makes them again.
pub struct Surface {
    pictures: Option<Pictures>,
    size: (u32, u32),
    root: ContainerVisual,
    /// Holds the backdrop and the content.
    body: ContainerVisual,
    backdrop: SpriteVisual,
    desktop: CompositionBackdropBrush,
    content: SpriteVisual,
    _window_target: DesktopWindowTarget,
    compositor: Compositor,
}

/// The pictures of one device that take turns on the screen.
struct Pictures {
    chain: IDXGISwapChain2,
    frame_ready: HANDLE,
    target: Option<ID2D1Bitmap1>,
    /// Resolution the target was made for.
    dpi: f32,
    /// The window shows them from the first finished picture on.
    shown: bool,
    /// The turn of the next picture has come, and nobody has to wait for it again.
    free: Cell<bool>,
    /// What the picture that is drawn on next lacks, because it was drawn on the other one. Physical pixels. None
    /// when the other one holds nothing of use either.
    behind: Option<Vec<RECT>>,
}

/// Copies what the next picture lacks out of the one on the screen, as far as it is not going to be drawn anyway.
/// That takes a fraction of the time of drawing it again.
fn catch_up(chain: &IDXGISwapChain2, device: &Device, missing: &[RECT], drawn: &[RECT]) -> Result<()> {
    let covers = |outer: &RECT, inner: &RECT| {
        outer.left <= inner.left && outer.top <= inner.top && outer.right >= inner.right && outer.bottom >= inner.bottom
    };
    let mut missing = missing.iter().filter(|part| !drawn.iter().any(|drawn| covers(drawn, part))).peekable();
    if missing.peek().is_none() {
        return Ok(());
    }
    unsafe {
        let (next, shown): (ID3D11Texture2D, ID3D11Texture2D) = (chain.GetBuffer(0)?, chain.GetBuffer(1)?);
        let context = device.d3d.GetImmediateContext()?;
        for part in missing {
            let (left, top) = (part.left as u32, part.top as u32);
            let from = D3D11_BOX { left, top, front: 0, right: part.right as u32, bottom: part.bottom as u32, back: 1 };
            context.CopySubresourceRegion(&next, 0, left, top, 0, &shown, 0, Some(&from));
        }
    }
    Ok(())
}

/// The pixels an area touches, within a picture of the given size. None when it touches none.
fn touched(area: Rect, scale: f32, size: (u32, u32)) -> Option<RECT> {
    let pixels = RECT {
        left: ((area.x * scale).floor() as i32).max(0),
        top: ((area.y * scale).floor() as i32).max(0),
        right: ((area.right() * scale).ceil() as i32).min(size.0 as i32),
        bottom: ((area.bottom() * scale).ceil() as i32).min(size.1 as i32),
    };
    (pixels.left < pixels.right && pixels.top < pixels.bottom).then_some(pixels)
}

thread_local! {
    /// Composition needs one queue on the window thread for as long as that thread runs.
    static QUEUE: OnceCell<ManuallyDrop<DispatcherQueueController>> = const { OnceCell::new() };
}

pub(crate) fn ensure_queue() -> Result<()> {
    QUEUE.with(|queue| {
        if queue.get().is_none() {
            let made = unsafe {
                CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                })?
            };
            let _ = queue.set(ManuallyDrop::new(made));
        }
        Ok(())
    })
}

const BUFFER_FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
const WHOLE: Vector2 = Vector2 { x: 1.0, y: 1.0 };

impl Pictures {
    fn new(device: &Device, size: (u32, u32)) -> Result<Pictures> {
        let about = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: BUFFER_FLAGS.0 as u32,
            ..Default::default()
        };
        unsafe {
            let dxgi: IDXGIDevice = device.d3d.cast()?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let chain: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&device.d3d, &about, None)?.cast()?;
            chain.SetMaximumFrameLatency(1)?;
            let frame_ready = chain.GetFrameLatencyWaitableObject();
            Ok(Pictures { chain, frame_ready, target: None, dpi: 0.0, shown: false, free: Cell::new(false), behind: None })
        }
    }

    /// Nothing that was drawn so far is of use any more.
    fn forget(&mut self) {
        self.target = None;
        self.behind = None;
    }

    /// Returns true when the turn of the next picture has come within the time.
    fn wait(&self, milliseconds: u32) -> bool {
        if !self.free.get() {
            self.free.set(unsafe { WaitForSingleObjectEx(self.frame_ready, milliseconds, true) } == WAIT_OBJECT_0);
        }
        self.free.get()
    }

    fn aim(&mut self, context: &ID2D1DeviceContext, dpi: f32) -> Result<()> {
        if self.target.is_none() || self.dpi != dpi {
            self.forget();
            self.dpi = dpi;
            let about = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let buffer: IDXGISurface = unsafe { self.chain.GetBuffer(0)? };
            self.target = Some(unsafe { context.CreateBitmapFromDxgiSurface(&buffer, Some(&about))? });
        }
        if let Some(target) = &self.target {
            unsafe { context.SetTarget(target) };
        }
        unsafe { context.SetDpi(dpi, dpi) };
        Ok(())
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.frame_ready) };
    }
}

impl Surface {
    /// Works for every kind of window that has WS_EX_NOREDIRECTIONBITMAP. The size is in physical pixels.
    pub fn new(device: &Device, window: HWND, size: (u32, u32)) -> Result<Surface> {
        let mut surface = Surface::without_pictures(window, size)?;
        surface.pictures = Some(Pictures::new(device, surface.size)?);
        Ok(surface)
    }

    /// The same for a window that is not going to be seen yet.
    pub fn without_pictures(window: HWND, size: (u32, u32)) -> Result<Surface> {
        unsafe {
            let size = (size.0.max(1), size.1.max(1));
            let compositor = layers::compositor()?;
            let allow: BOOL = true.into();
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &allow as *const BOOL as *const _,
                size_of::<BOOL>() as u32,
            )?;

            let window_target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)?;
            let root = compositor.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(WHOLE)?;
            window_target.SetRoot(&root)?;

            let backdrop = compositor.CreateSpriteVisual()?;
            backdrop.SetRelativeSizeAdjustment(WHOLE)?;
            let desktop = compositor.CreateHostBackdropBrush()?;
            let body = compositor.CreateContainerVisual()?;
            body.SetRelativeSizeAdjustment(WHOLE)?;
            root.Children()?.InsertAtBottom(&body)?;
            body.Children()?.InsertAtBottom(&backdrop)?;
            let content = compositor.CreateSpriteVisual()?;
            content.SetRelativeSizeAdjustment(WHOLE)?;
            body.Children()?.InsertAtTop(&content)?;

            Ok(Surface {
                pictures: None,
                size,
                root,
                body,
                backdrop,
                desktop,
                content,
                _window_target: window_target,
                compositor,
            })
        }
    }

    /// Room for moving layers around the painted picture. Ask once for each surface.
    pub fn stage(&self, device: &Device) -> Result<Stage> {
        let [behind, below, above] = [(); 3].map(|()| self.compositor.CreateContainerVisual());
        let (behind, below, above) = (behind?, below?, above?);
        self.root.Children()?.InsertAtBottom(&behind)?;
        self.root.Children()?.InsertAtTop(&above)?;
        self.body.Children()?.InsertBelow(&below, &self.content)?;
        Stage::in_window(device, [&self.root, &behind, &self.body, &below, &self.content.cast()?, &above])
    }

    /// Everything in the window, for tests that look at what Windows makes of it.
    pub fn root(&self) -> &ContainerVisual {
        &self.root
    }

    /// Goes on with another device. The last picture stays in sight until the next one is ready.
    pub fn change_device(&mut self, device: &Device) -> Result<()> {
        if self.pictures.is_some() {
            self.pictures = Some(Pictures::new(device, self.size)?);
        }
        Ok(())
    }

    /// Lets the pictures go. The window shows nothing but glass from now on, so it should be out of sight. Their
    /// memory is free after the next [`Device::trim`].
    pub fn release(&mut self) {
        if self.pictures.take().is_some() {
            let _ = self.content.SetBrush(None);
        }
    }

    pub fn is_released(&self) -> bool {
        self.pictures.is_none()
    }

    /// Shows what lies behind the window in the given light, or nothing of it when Windows
    /// transparency effects are off.
    pub fn show_backdrop(&self, light: Option<Light>) -> Result<()> {
        self.backdrop.SetIsVisible(light.is_some())?;
        let Some(light) = light else { return Ok(()) };
        let desktop: CompositionBrush = self.desktop.cast()?;
        let brush = light.over(&self.compositor, &desktop).unwrap_or(desktop);
        self.backdrop.SetBrush(&brush)
    }

    /// Keeps the blurred desktop inside a shape, for a window that is larger than its pane. The shape is measured in
    /// physical pixels. None stands for the whole window.
    pub fn shape_backdrop(&self, shape: Option<&ID2D1Geometry>) -> Result<()> {
        let Some(shape) = shape else {
            return self.backdrop.SetClip(None);
        };
        let path = GlassShape::path(shape)?;
        let geometry = self.compositor.CreatePathGeometryWithPath(&path)?;
        self.backdrop.SetClip(&self.compositor.CreateGeometricClipWithGeometry(&geometry)?)
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn resize(&mut self, device: &Device, size: (u32, u32)) -> Result<()> {
        let size = (size.0.max(1), size.1.max(1));
        if size == self.size {
            return Ok(());
        }
        if let Some(pictures) = &mut self.pictures {
            pictures.forget();
            unsafe {
                device.context.SetTarget(None);
                pictures.chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, BUFFER_FLAGS)?;
            }
        }
        self.size = size;
        Ok(())
    }

    /// Waits until the previous picture is on its way.
    pub fn wait(&self) {
        if let Some(pictures) = &self.pictures {
            pictures.wait(100);
        }
    }

    /// The same without waiting. A thread with several windows draws those that are ready, and gives
    /// [`Surface::turn`] of the others to MsgWaitForMultipleObjects.
    pub fn is_ready(&self) -> bool {
        self.pictures.as_ref().is_none_or(|pictures| pictures.wait(0))
    }

    /// Is signalled when the next picture can be drawn, which is not the case for a released surface. A wait that
    /// succeeds uses the signal up, so tell it with [`Surface::turn_came`].
    pub fn turn(&self) -> Option<HANDLE> {
        self.pictures.as_ref().filter(|pictures| !pictures.free.get()).map(|pictures| pictures.frame_ready)
    }

    pub fn turn_came(&self) {
        if let Some(pictures) = &self.pictures {
            pictures.free.set(true);
        }
    }

    /// Draws and shows the result.
    pub fn draw(&mut self, device: &Device, dpi: f32, paint: impl FnOnce(&ID2D1DeviceContext)) -> Result<()> {
        let mut paint = Some(paint);
        self.show(device, dpi, None, |context, _| {
            if let Some(paint) = paint.take() {
                paint(context);
            }
        })
    }

    /// Draws only what changed, given in device independent pixels. The painter is called for each part with the area
    /// it has to cover, and may leave out everything beside it. What it draws there anyway is cut off. The first
    /// picture is a whole one. The painter cannot use [`frost`](crate::canvas::Canvas::frost), because Direct2D
    /// copies nothing while a part is cut out.
    pub fn draw_parts(
        &mut self,
        device: &Device,
        dpi: f32,
        changes: &[Rect],
        paint: impl FnMut(&ID2D1DeviceContext, Rect),
    ) -> Result<()> {
        let changes: Vec<RECT> = changes.iter().filter_map(|change| touched(*change, dpi / 96.0, self.size)).collect();
        if changes.is_empty() {
            return Ok(());
        }
        self.show(device, dpi, Some(changes), paint)
    }

    fn show(
        &mut self,
        device: &Device,
        dpi: f32,
        changes: Option<Vec<RECT>>,
        mut paint: impl FnMut(&ID2D1DeviceContext, Rect),
    ) -> Result<()> {
        let size = self.size;
        let pictures = match &mut self.pictures {
            Some(pictures) => pictures,
            none => none.insert(Pictures::new(device, size)?),
        };
        pictures.wait(100);
        let context = &device.context;
        pictures.aim(context, dpi)?;
        // Parts need the rest of the picture.
        let mut parts = changes.filter(|_| pictures.behind.is_some());
        if let (Some(parts), Some(missing)) = (&parts, &pictures.behind) {
            catch_up(&pictures.chain, device, missing, parts)?;
        }
        let whole = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        let units = |pixels: i32| pixels as f32 * 96.0 / dpi;
        let area = |part: &RECT| {
            Rect::new(units(part.left), units(part.top), units(part.right - part.left), units(part.bottom - part.top))
        };
        unsafe {
            context.BeginDraw();
            match &parts {
                None => {
                    context.Clear(Some(&D2D1_COLOR_F::default()));
                    paint(context, area(&whole));
                }
                Some(parts) => {
                    for area in parts.iter().map(area) {
                        let edges = D2D_RECT_F { left: area.x, top: area.y, right: area.right(), bottom: area.bottom() };
                        context.PushAxisAlignedClip(&edges, D2D1_ANTIALIAS_MODE_ALIASED);
                        context.Clear(Some(&D2D1_COLOR_F::default()));
                        paint(context, area);
                        context.PopAxisAlignedClip();
                    }
                }
            }
            let ended = context.EndDraw(None, None);
            context.SetTarget(None);
            let presented = ended.and_then(|()| {
                let Some(parts) = &mut parts else {
                    return pictures.chain.Present(1, DXGI_PRESENT(0)).ok();
                };
                let (count, first) = (parts.len() as u32, parts.as_mut_ptr());
                let about = DXGI_PRESENT_PARAMETERS { DirtyRectsCount: count, pDirtyRects: first, ..Default::default() };
                pictures.chain.Present1(1, DXGI_PRESENT(0), &about).ok()
            });
            if presented.is_err() {
                // Nobody knows what the picture holds now.
                pictures.forget();
                return presented;
            }
            pictures.behind = Some(parts.unwrap_or_else(|| vec![whole]));
        }
        pictures.free.set(false);
        if !pictures.shown {
            pictures.shown = true;
            self.show_pictures()?;
        }
        Ok(())
    }

    fn show_pictures(&self) -> Result<()> {
        let Some(pictures) = &self.pictures else {
            return Ok(());
        };
        let compositor: ICompositorInterop = self.compositor.cast()?;
        let surface = unsafe { compositor.CreateCompositionSurfaceForSwapChain(&pictures.chain)? };
        let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        self.content.SetBrush(&brush)
    }
}

/// Tells when something out of use has rested long enough to give its memory back. The owner sets one timer for
/// [`Cooldown::rest`] and asks again when it fires, so nothing runs in between.
#[derive(Clone, Copy, Debug)]
pub struct Cooldown {
    after: Duration,
    since: Option<Instant>,
}

impl Cooldown {
    pub const fn new(after: Duration) -> Cooldown {
        Cooldown { after, since: None }
    }

    /// The last user went away. Returns the time until the timer should fire.
    pub fn rest(&mut self, now: Instant) -> Duration {
        self.since = Some(now);
        self.after
    }

    /// It is needed again.
    pub fn wake(&mut self) {
        self.since = None;
    }

    /// How much longer to wait. None when nothing rests.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        self.since.map(|since| self.after.saturating_sub(now.saturating_duration_since(since)))
    }

    /// True once, when the time has come to release.
    pub fn is_over(&mut self, now: Instant) -> bool {
        let over = self.left(now) == Some(Duration::ZERO);
        if over {
            self.since = None;
        }
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::geometry::Color;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    /// A window nobody ever sees.
    struct Hidden(HWND);

    impl Hidden {
        fn new() -> Hidden {
            let made = unsafe {
                let (extra, plain) = (WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP);
                CreateWindowExW(extra, w!("STATIC"), None, plain, 0, 0, 64, 32, None, None, None, None)
            };
            Hidden(made.unwrap())
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    /// Four fields side by side, 16 pixels wide, drawn in the given colours.
    fn paint(canvas: &mut Canvas, colors: [u32; 4]) {
        canvas.begin(1.0);
        for (index, hex) in colors.into_iter().enumerate() {
            canvas.fill(field(index), Color::rgb(hex));
        }
    }

    fn field(index: usize) -> Rect {
        Rect::new(index as f32 * 16.0, 0.0, 16.0, 32.0)
    }

    /// The colours in the picture that is drawn on next, which is the one shown before the last.
    fn older(device: &Device, surface: &Surface) -> [u32; 4] {
        unsafe {
            let buffer: ID3D11Texture2D = surface.pictures.as_ref().unwrap().chain.GetBuffer(0).unwrap();
            let mut about = D3D11_TEXTURE2D_DESC::default();
            buffer.GetDesc(&mut about);
            let (usage, access) = (D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32);
            let about = D3D11_TEXTURE2D_DESC { Usage: usage, BindFlags: 0, MiscFlags: 0, CPUAccessFlags: access, ..about };
            let mut copy = None;
            device.d3d.CreateTexture2D(&about, None, Some(&mut copy)).unwrap();
            let (copy, context) = (copy.unwrap(), device.d3d.GetImmediateContext().unwrap());
            context.CopyResource(&copy, &buffer);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).unwrap();
            let row = mapped.pData.cast::<u8>().add(mapped.RowPitch as usize * 9).cast::<u32>();
            let found = [8, 24, 40, 56].map(|x| row.add(x).read() & 0xFF_FFFF);
            context.Unmap(&copy, 0);
            found
        }
    }

    #[test]
    fn a_part_drawn_anew_leaves_nothing_old_in_either_picture() {
        let window = Hidden::new();
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let device = canvas.device.clone();
        let mut surface = Surface::new(&device, window.0, (64, 32)).unwrap();
        let mut colors = [0x101010, 0x202020, 0x303030, 0x404040];
        surface.draw(&device, 96.0, |_| paint(&mut canvas, colors)).unwrap();
        let mut areas = Vec::new();
        for (step, index) in [0, 2, 3, 3, 1].into_iter().enumerate() {
            let before = colors;
            colors[index] = 0x111111 * (step as u32 + 5);
            surface
                .draw_parts(&device, 96.0, &[field(index)], |_, area| {
                    areas.push(area);
                    paint(&mut canvas, colors);
                })
                .unwrap();
            assert_eq!(older(&device, &surface), before);
        }
        assert_eq!(areas, [0, 2, 3, 3, 1].map(field));
        // Distant parts of one moment.
        let before = colors;
        (colors[0], colors[3]) = (0xABCDEF, 0xFEDCBA);
        surface.draw_parts(&device, 96.0, &[field(0), field(3)], |_, _| paint(&mut canvas, colors)).unwrap();
        assert_eq!(older(&device, &surface), before);
        surface.draw_parts(&device, 96.0, &[field(1)], |_, _| paint(&mut canvas, colors)).unwrap();
        assert_eq!(older(&device, &surface), colors);

        surface.resize(&device, (64, 40)).unwrap();
        for width in [64.0, 16.0, 16.0] {
            let part = |_: &ID2D1DeviceContext, area: Rect| {
                assert_eq!(area.w, width);
                paint(&mut canvas, colors);
            };
            surface.draw_parts(&device, 96.0, &[field(0)], part).unwrap();
        }
        assert_eq!(older(&device, &surface), colors);
        // Nothing of the window changed.
        surface.draw_parts(&device, 96.0, &[Rect::new(64.0, 0.0, 9.0, 9.0)], |_, _| panic!("nothing to draw")).unwrap();
    }

    #[test]
    fn a_released_surface_comes_back() {
        let window = Hidden::new();
        let mut canvas = Canvas::new(Device::quick().unwrap()).unwrap();
        let device = canvas.device.clone();
        let mut surface = Surface::without_pictures(window.0, (64, 32)).unwrap();
        assert!(surface.is_released() && surface.is_ready() && surface.turn().is_none());
        let colors = [0xAA0000, 0x00BB00, 0x0000CC, 0xDDDDDD];
        for _ in 0..2 {
            surface.draw(&device, 96.0, |_| paint(&mut canvas, colors)).unwrap();
            surface.draw(&device, 96.0, |_| paint(&mut canvas, colors)).unwrap();
            assert!(!surface.is_released());
            assert_eq!(older(&device, &surface), colors);
            surface.release();
            canvas.cool();
            surface.resize(&device, (64, 36)).unwrap();
            assert!(surface.is_released() && !device.is_lost());
        }
        let corners = [(4.0, 4.0), (60.0, 4.0), (60.0, 28.0)]
            .map(|(x, y)| crate::outline::Corner { at: crate::geometry::Point { x, y }, radius: 6.0 });
        let shape = canvas.shape_of(&corners).unwrap();
        surface.shape_backdrop(Some(shape.geometry())).unwrap();
        surface.show_backdrop(Some(crate::theme::LIGHT.light)).unwrap();
        surface.shape_backdrop(None).unwrap();
    }

    #[test]
    fn only_touched_pixels_count() {
        let found = touched(Rect::new(10.2, -3.0, 5.0, 9.0), 1.5, (100, 100)).unwrap();
        assert_eq!((found.left, found.top, found.right, found.bottom), (15, 0, 23, 9));
        assert!(touched(Rect::new(70.0, 0.0, 5.0, 9.0), 1.5, (100, 100)).is_none());
    }

    #[test]
    fn a_cooldown_ends_once_and_only_without_a_user() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut cooldown = Cooldown::new(Duration::from_secs(10));
        assert_eq!(cooldown.left(start), None);
        assert_eq!(cooldown.rest(start), Duration::from_secs(10));
        assert_eq!(cooldown.left(after(4)), Some(Duration::from_secs(6)));
        assert!(!cooldown.is_over(after(9)));
        cooldown.wake();
        assert!(!cooldown.is_over(after(20)));
        cooldown.rest(after(20));
        assert!(cooldown.is_over(after(30)) && !cooldown.is_over(after(31)));
    }
}
