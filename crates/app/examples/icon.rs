//! Rebuild the application and tray icons with `cargo run -p tsuta-trellis --example icon`.
//! An optional output path writes just the application ICO.

use std::fmt::Write;
use std::path::Path;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::emblems::{Emblem, SIDE, Tone};
use tsuta_ui::geometry::Rect;
use tsuta_ui::graphics::Device;
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Result};

const FOLDER: Emblem = Emblem::Folder(Tone::Jade);
const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = generate();
    unsafe { CoUninitialize() };
    result
}

fn generate() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let images: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
    let mut canvas = Canvas::new(Device::quick()?)?;
    let mut frames = Vec::new();
    for side in SIZES {
        let image = draw(&images, &mut canvas, side)?;
        let mut pixels = vec![0; (side * side * 4) as usize];
        unsafe { image.CopyPixels(std::ptr::null(), side * 4, &mut pixels)? };
        frames.push((side, pixels));
    }
    if let Some(path) = std::env::args_os().nth(1) {
        std::fs::write(path, ico(&frames))?;
    } else {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("icon");
        std::fs::write(folder.join("tsuta-trellis.ico"), ico(&frames))?;
        let tray = ico(&frames[..SIZES.partition_point(|&side| side <= 48)]);
        for name in ["tray-light.ico", "tray-dark.ico"] {
            std::fs::write(folder.join(name), &tray)?;
        }
        let large = draw(&images, &mut canvas, 1024)?;
        png(&images, &large, &folder.join("tsuta-trellis-1024.png"))?;
        std::fs::write(folder.join("mark.svg"), svg())?;
    }
    Ok(())
}

/// The folder spans 112 of the emblem's 128 units. Seven samples per pixel let both sides
/// land on whole pixels even at 16 px. Keep a pixel clear on each side from 20 to 40 px.
fn draw(images: &IWICImagingFactory, canvas: &mut Canvas, side: u32) -> Result<IWICBitmapSource> {
    let margin = match side {
        16 => 0,
        20..=40 => 1,
        _ => (side + 15) / 30,
    };
    let samples = if side <= 256 { 7 } else { 2 };
    let width = side * samples;
    let extent = (side - 2 * margin) as f32 * samples as f32 * SIDE / 112.0;
    let mut area = Rect::new(0.0, 0.0, width as f32, width as f32).centered(extent, extent);
    if side <= 48 {
        // The base at y = 111 should end on a full row, too.
        let bottom = area.y + extent * 111.0 / SIDE;
        area.y += (bottom / samples as f32).round() * samples as f32 - bottom;
    }
    let context = canvas.device.context.clone();
    let bitmap = |options| {
        let about = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        };
        unsafe { context.CreateBitmap(D2D_SIZE_U { width, height: width }, None, 0, &about) }
    };
    let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET)?;
    let readable = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
    unsafe {
        context.SetTarget(&target);
        context.BeginDraw();
        context.Clear(None);
        canvas.begin(1.0);
        canvas.emblem(FOLDER, area, 1.0);
        context.EndDraw(None, None)?;
        context.SetTarget(None);
        readable.CopyFromBitmap(None, &target, None)?;
        let mapped = readable.Map(D2D1_MAP_OPTIONS_READ)?;
        let pixels = std::slice::from_raw_parts(mapped.bits, (mapped.pitch * width) as usize);
        // Canvas skips an emblem if its device was lost. Never ship an empty icon.
        let center = (width / 2 * mapped.pitch + width / 2 * 4) as usize;
        assert_eq!(pixels[center + 3], 255, "missing Trellis emblem");
        let source = images.CreateBitmapFromMemory(width, width, &GUID_WICPixelFormat32bppPBGRA, mapped.pitch, pixels);
        readable.Unmap()?;
        // Filter premultiplied colours before converting to straight alpha for both file formats.
        let scaler = images.CreateBitmapScaler()?;
        scaler.Initialize(&source?, side, side, WICBitmapInterpolationModeFant)?;
        WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &scaler)
    }
}

fn png(images: &IWICImagingFactory, picture: &IWICBitmapSource, path: &Path) -> Result<()> {
    unsafe {
        let stream = images.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let encoder = images.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.WriteSource(picture, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

/// Keep the same framing as the large Windows icon, with four units trimmed on each side.
fn svg() -> String {
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="4 4 120 120">"#);
    for (i, layer) in FOLDER.layers().into_iter().enumerate() {
        assert!(layer.place.is_none());
        let (x, y) = layer.ramp.from;
        let (u, v) = layer.ramp.to;
        svg.push('\n');
        writeln!(svg, r#"  <linearGradient id="g{i}" x1="{x}" y1="{y}" x2="{u}" y2="{v}">"#).unwrap();
        for (offset, color) in layer.ramp.stops {
            let [r, g, b] = [color.r, color.g, color.b].map(|c| (c * 255.0).round() as u8);
            let alpha = color.a;
            writeln!(svg, r##"    <stop offset="{offset}" stop-color="#{r:02X}{g:02X}{b:02X}" stop-opacity="{alpha}"/>"##)
                .unwrap();
        }
        writeln!(svg, "  </linearGradient>").unwrap();
        if let Some(clip) = layer.within {
            writeln!(svg, r#"  <clipPath id="c{i}"><path d="{clip}"/></clipPath>"#).unwrap();
        }
        write!(svg, r#"  <path opacity="{}" d="{}" "#, layer.opacity, layer.path).unwrap();
        if layer.within.is_some() {
            write!(svg, r#"clip-path="url(#c{i})" "#).unwrap();
        }
        if let Some(width) = layer.line {
            write!(
                svg,
                r#"fill="none" stroke="url(#g{i})" stroke-width="{width}" stroke-linecap="round" stroke-linejoin="round"/>"#
            )
            .unwrap();
        } else {
            write!(svg, r#"fill="url(#g{i})"/>"#).unwrap();
        }
    }
    svg.push_str("\n</svg>\n");
    svg
}

/// Windows DIBs have bottom-up rows of straight BGRA and a DWORD-aligned AND mask.
fn ico(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut data = Vec::new();
    for word in [0u16, 1, frames.len() as u16] {
        data.extend(word.to_le_bytes());
    }
    let mut offset = 6 + 16 * frames.len() as u32;
    for (side, pixels) in frames {
        let n = *side as u8; // 256 is encoded as zero.
        let length = 40 + pixels.len() as u32 + side.div_ceil(32) * 4 * side;
        data.extend([n, n, 0, 0, 1, 0, 32, 0]);
        data.extend(length.to_le_bytes());
        data.extend(offset.to_le_bytes());
        offset += length;
    }
    for &(side, ref pixels) in frames {
        for word in [40, side, side * 2] {
            data.extend(word.to_le_bytes());
        }
        data.extend([1, 0, 32, 0]);
        data.extend([0; 24]);
        let rows = pixels.chunks_exact(side as usize * 4).rev();
        for row in rows.clone() {
            data.extend_from_slice(row);
        }
        for row in rows {
            let mut mask = vec![0; side.div_ceil(32) as usize * 4];
            for (i, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] == 0 {
                    mask[i / 8] |= 0x80 >> (i % 8);
                }
            }
            data.extend(mask);
        }
    }
    data
}
