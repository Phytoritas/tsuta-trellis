//! Rebuild all three icons with `cargo run -p tsuta-trellis --example icon`.
//! An optional output path writes just the application ICO.
//! The PNG is the source for the large sizes. Small sizes have their own drawing.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{HSTRING, Result};

const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
const TRAY_SIZES: [u32; 6] = [16, 20, 24, 32, 40, 48];

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("icon");
    let output = std::env::args_os().nth(1).map(PathBuf::from);
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? }
    let icon = application(&source.join("tsuta-trellis-1024.png"));
    unsafe { CoUninitialize() }
    let icon = icon?;
    if let Some(path) = output {
        std::fs::write(path, icon)?;
    } else {
        std::fs::write(source.join("tsuta-trellis.ico"), icon)?;
        for (name, look) in [("tray-dark.ico", Look::Dark), ("tray-light.ico", Look::Light)] {
            let frames = TRAY_SIZES.map(|size| (size, draw(size, look)));
            std::fs::write(source.join(name), ico(&frames))?;
        }
    }
    Ok(())
}

fn application(path: &Path) -> Result<Vec<u8>> {
    unsafe {
        let images: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = images.CreateDecoderFromFilename(
            &HSTRING::from(path.as_os_str()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnLoad,
        )?;
        // Premultiply before filtering to keep the four cutouts and the outside edge clean.
        let frame = decoder.GetFrame(0)?;
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)?;
        let mut frames = Vec::new();
        for size in SIZES {
            let pixels = if size < 40 {
                draw(size, Look::App)
            } else {
                let scaler = images.CreateBitmapScaler()?;
                scaler.Initialize(&source, size, size, WICBitmapInterpolationModeFant)?;
                let straight = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &scaler)?;
                let mut pixels = vec![0; (size * size * 4) as usize];
                straight.CopyPixels(std::ptr::null(), size * 4, &mut pixels)?;
                pixels
            };
            frames.push((size, pixels));
        }
        Ok(ico(&frames))
    }
}

// Dimensions in physical pixels. Each rail is parallel to one of the diagonals.
// Keeping the centre on a half pixel leaves a clear row of pixels in each opening.
struct Grid {
    extent: f32,
    corner: f32,
    inside: f32,
    outside: f32,
    leaf: f32,
}

impl Grid {
    fn for_size(size: u32) -> Self {
        let (extent, corner, inside, outside, leaf) = match size {
            16 => (7.85, 2.55, 1.50, 5.45, 5.50),
            20 => (9.85, 2.85, 1.85, 6.80, 6.80),
            24 => (11.9, 3.50, 2.10, 8.20, 8.0),
            32 => (15.8, 4.2, 2.80, 11.30, 10.8),
            40 => (19.5, 5.4, 3.45, 14.00, 13.3),
            48 => (23.5, 6.5, 4.05, 16.65, 16.0),
            _ => unreachable!("only small icons use the pixel grid"),
        };
        Self { extent, corner, inside, outside, leaf }
    }

    fn trellis(&self, u: f32, v: f32) -> bool {
        let (a, b) = (u.abs(), v.abs());
        let rail = self.extent - self.corner;
        let x = (a - rail).max(0.0);
        let y = (b - rail).max(0.0);
        let hole = a.min(b) > self.inside && a.max(b) < self.outside;
        x * x + y * y <= self.corner * self.corner && !hole
    }

    // Width along the diagonal, from the point to the two lobes and the stalk.
    fn ivy(&self, u: f32, along: f32) -> bool {
        let t = (along - 0.25) / self.leaf - 0.05;
        if !(0.0..=1.0).contains(&t) {
            return false;
        }
        let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
        let w = if t < 0.41 {
            0.03 + 0.37 * t
        } else if t < 0.66 {
            0.182 + 0.228 * smooth((t - 0.41) / 0.25)
        } else {
            0.41 - 0.29 * smooth((t - 0.66) / 0.34)
        };
        u.abs() <= 2.0 * self.leaf * w
    }
}

#[derive(Clone, Copy)]
enum Look {
    App,
    Dark,
    Light,
}

fn bgr(rgb: u32) -> [f32; 3] {
    [0, 8, 16].map(|shift| ((rgb >> shift) & 255u32) as f32)
}

fn mix(a: u32, b: u32, amount: f32) -> [f32; 3] {
    let t = amount.clamp(0.0, 1.0);
    let (a, b) = (bgr(a), bgr(b));
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}

fn pigment(grid: &Grid, look: Look, side: f32, x: f32, y: f32) -> Option<[f32; 3]> {
    let u = x + y - side;
    let v = y - x - 1.0;
    let along = (side - x + y) * 0.5;
    let leaf = grid.ivy(u, along);
    if !leaf && !grid.trellis(u, v) {
        return None;
    }
    let stem = u.abs() <= grid.inside && v < grid.outside;

    let color = match look {
        Look::Dark => bgr(if leaf || stem { 0xB2EF78 } else { 0x72C9FF }),
        Look::Light => bgr(if leaf || stem { 0x007850 } else { 0x1464B6 }),
        Look::App if leaf => {
            let depth = along / grid.leaf;
            if u < 0.0 { mix(0xE2FF64, 0x68C20C, depth) } else { mix(0xC0F433, 0x0C9A52, depth) }
        }
        Look::App if stem => mix(0x08ABC9, 0x48F6FA, 0.62 - u / grid.inside * 0.49),
        Look::App if v.abs() < grid.inside => mix(0x1085F6, 0x084ECF, x / side),
        Look::App => {
            let edge = u.abs().max(v.abs());
            let rim = (edge - grid.outside) / (grid.extent - grid.outside);
            let light = if u < 0.0 { rim } else { 1.0 - rim };
            mix(0x054DC3, 0x20CCFF, 0.17 + 0.28 * v / grid.extent + 0.92 * light)
        }
    };
    Some(color)
}

/// Integrate coverage inside a pixel. No interpolation between sizes.
fn draw(size: u32, look: Look) -> Vec<u8> {
    let grid = Grid::for_size(size);
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    const SAMPLES: u32 = 12;
    let at = |x: u32, i: u32| x as f32 + (i as f32 + 0.5) / SAMPLES as f32;
    for y in 0..size {
        for x in 0..size {
            let mut count = 0u32;
            let mut sum = [0.0; 3];
            for j in 0..SAMPLES {
                for i in 0..SAMPLES {
                    if let Some(color) = pigment(&grid, look, size as f32, at(x, i), at(y, j)) {
                        count += 1;
                        for (s, c) in sum.iter_mut().zip(color) {
                            *s += c;
                        }
                    }
                }
            }
            pixels.extend(sum.map(|c| (c / count.max(1) as f32).round() as u8));
            pixels.push(((count * 255 + SAMPLES * SAMPLES / 2) / (SAMPLES * SAMPLES)) as u8);
        }
    }
    pixels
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
