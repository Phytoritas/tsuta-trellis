//! Direct3D, Direct2D and DirectWrite devices, and the glass surface of a window.

use crate::glass::Light;
use std::cell::OnceCell;
use std::mem::ManuallyDrop;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionBackdropBrush, CompositionBrush, CompositionStretch, Compositor, SpriteVisual};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND};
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
pub struct Surface {
    pictures: Pictures,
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
    size: (u32, u32),
    /// The window shows them from the first finished picture on.
    shown: bool,
}

thread_local! {
    /// Composition needs one queue on the window thread for as long as that thread runs.
    static QUEUE: OnceCell<ManuallyDrop<DispatcherQueueController>> = const { OnceCell::new() };
}

fn ensure_queue() -> Result<()> {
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
            Ok(Pictures { chain, frame_ready, target: None, size, shown: false })
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.frame_ready) };
    }
}

impl Surface {
    pub fn new(device: &Device, window: HWND, size: (u32, u32)) -> Result<Surface> {
        unsafe {
            let size = (size.0.max(1), size.1.max(1));
            let pictures = Pictures::new(device, size)?;

            ensure_queue()?;
            let allow: BOOL = true.into();
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                &allow as *const BOOL as *const _,
                size_of::<BOOL>() as u32,
            )?;

            let compositor = Compositor::new()?;
            let window_target = compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, false)?;
            let root = compositor.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(WHOLE)?;
            window_target.SetRoot(&root)?;

            let backdrop = compositor.CreateSpriteVisual()?;
            backdrop.SetRelativeSizeAdjustment(WHOLE)?;
            let desktop = compositor.CreateHostBackdropBrush()?;
            root.Children()?.InsertAtBottom(&backdrop)?;
            let content = compositor.CreateSpriteVisual()?;
            content.SetRelativeSizeAdjustment(WHOLE)?;
            root.Children()?.InsertAtTop(&content)?;

            Ok(Surface { pictures, backdrop, desktop, content, _window_target: window_target, compositor })
        }
    }

    /// Goes on with another device. The last picture stays in sight until the next one is ready.
    pub fn change_device(&mut self, device: &Device) -> Result<()> {
        self.pictures = Pictures::new(device, self.pictures.size)?;
        Ok(())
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

    pub fn size(&self) -> (u32, u32) {
        self.pictures.size
    }

    pub fn resize(&mut self, device: &Device, size: (u32, u32)) -> Result<()> {
        let size = (size.0.max(1), size.1.max(1));
        let pictures = &mut self.pictures;
        if size == pictures.size {
            return Ok(());
        }
        pictures.target = None;
        unsafe {
            device.context.SetTarget(None);
            pictures.chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, BUFFER_FLAGS)?;
        }
        pictures.size = size;
        Ok(())
    }

    /// Waits until the previous picture is on its way.
    pub fn wait(&self) {
        unsafe { WaitForSingleObjectEx(self.pictures.frame_ready, 100, true) };
    }

    /// Draws and shows the result.
    pub fn draw(&mut self, device: &Device, dpi: f32, paint: impl FnOnce(&ID2D1DeviceContext)) -> Result<()> {
        let pictures = &mut self.pictures;
        unsafe {
            if pictures.target.is_none() {
                let buffer: IDXGISurface = pictures.chain.GetBuffer(0)?;
                pictures.target = Some(device.context.CreateBitmapFromDxgiSurface(
                    &buffer,
                    Some(&D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: dpi,
                        dpiY: dpi,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                        ..Default::default()
                    }),
                )?);
            }
            let context = &device.context;
            if let Some(target) = &pictures.target {
                context.SetTarget(target);
            }
            context.SetDpi(dpi, dpi);
            context.BeginDraw();
            context.Clear(Some(&D2D1_COLOR_F::default()));
            paint(context);
            let drawn = context.EndDraw(None, None);
            context.SetTarget(None);
            drawn?;
            pictures.chain.Present(1, DXGI_PRESENT(0)).ok()?;
        }
        if !self.pictures.shown {
            self.show_pictures()?;
            self.pictures.shown = true;
        }
        Ok(())
    }

    fn show_pictures(&self) -> Result<()> {
        let compositor: ICompositorInterop = self.compositor.cast()?;
        let surface = unsafe { compositor.CreateCompositionSurfaceForSwapChain(&self.pictures.chain)? };
        let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        self.content.SetBrush(&brush)
    }
}
