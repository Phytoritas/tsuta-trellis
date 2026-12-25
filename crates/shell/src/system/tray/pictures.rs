//! Cuts the icons out of what the taskbar draws. Its ground is one even colour around an icon, so everything that
//! differs from it belongs to the icon.

use crate::{Picture, Rect};
use std::hash::{DefaultHasher, Hasher};
use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, PW_RENDERFULLCONTENT};
use windows::core::Result;

/// A part of the taskbar as it looks right now.
pub(super) struct Print {
    area: Rect,
    /// The side of an icon in pixels.
    side: i32,
    /// Blue, green, red and nothing.
    pixels: Vec<[u8; 4]>,
}

impl Print {
    /// The area counts in pixels of the screen.
    pub fn of(taskbar: HWND, area: Rect, side: i32) -> Result<Print> {
        let mut whole = RECT::default();
        unsafe { GetWindowRect(taskbar, &mut whole) }?;
        // Windows always draws from the upper left corner of the taskbar, so everything before the area comes along.
        let inside = area.moved(-whole.left, -whole.top);
        let (width, height) = (inside.right, inside.bottom);
        let is_sane = inside.left >= 0 && inside.top >= 0 && !inside.is_empty();
        if !is_sane || width > 16_384 || height > 512 {
            return Err(E_FAIL.into());
        }
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let context = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let made = CreateDIBSection(Some(context), &header, DIB_RGB_COLORS, &mut bits, None, 0);
            let pixels = made.and_then(|bitmap| {
                let before = SelectObject(context, bitmap.into());
                let flags = PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT);
                let done = PrintWindow(taskbar, context, flags).as_bool();
                let _ = GdiFlush();
                let count = (width * height) as usize;
                let all = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), count);
                let rows = all.chunks_exact(width as usize).skip(inside.top as usize);
                let pixels = rows
                    .flat_map(|row| &row[inside.left as usize..])
                    .copied()
                    .collect();
                SelectObject(context, before);
                let _ = DeleteObject(bitmap.into());
                if done { Ok(pixels) } else { Err(E_FAIL.into()) }
            });
            let _ = DeleteDC(context);
            Ok(Print {
                area,
                side,
                pixels: pixels?,
            })
        }
    }

    /// The square an icon is cut from. It is a little larger, to see the ground around it.
    fn square(&self, button: Rect) -> Rect {
        let half = self.side / 2 + self.side / 8;
        let x = (button.left + button.right) / 2 - self.area.left;
        let y = (button.top + button.bottom) / 2 - self.area.top;
        let whole = button.moved(-self.area.left, -self.area.top);
        let whole = whole.shared(&Rect::new(0, 0, self.area.width(), self.area.height()));
        Rect::new(x - half, y - half, half * 2, half * 2).shared(&whole)
    }

    fn at(&self, x: i32, y: i32) -> [i32; 3] {
        let [blue, green, red, _] = self.pixels[(y * self.area.width() + x) as usize];
        [blue.into(), green.into(), red.into()]
    }

    /// Differs when the icon looks different.
    pub fn mark(&self, button: Rect) -> u64 {
        let square = self.square(button);
        let mut mark = DefaultHasher::new();
        for y in square.top..square.bottom {
            let row = (y * self.area.width()) as usize;
            let row = &self.pixels[row + square.left as usize..row + square.right as usize];
            mark.write(row.as_flattened());
        }
        mark.finish()
    }
}

/// So much a colour differs from another in one of its parts.
fn apart(one: [i32; 3], other: [i32; 3]) -> i32 {
    (0..3)
        .map(|part| (one[part] - other[part]).abs())
        .max()
        .unwrap_or(0)
}

/// Below this a pixel is ground, and from the second value on it is solid.
const GROUND: i32 = 5;
const SOLID: i32 = 24;

/// The icon of a button without the ground behind it, and whether it is a sign in one grey tone. None when there is
/// only ground.
pub(super) fn cut_out(print: &Print, button: Rect) -> Option<(Picture, bool)> {
    let square = print.square(button);
    if square.width() < 8 || square.height() < 8 {
        return None;
    }
    let ground = ground(print, square);
    let far = |x: i32, y: i32| apart(print.at(x, y), ground);
    let is_ground =
        |x: i32, y: i32| !square.contains(&Rect::new(x, y, 1, 1)) || far(x, y) <= GROUND;
    let around = |x: i32, y: i32, reach: i32| {
        (y - reach..=y + reach).flat_map(move |y| (x - reach..=x + reach).map(move |x| (x, y)))
    };
    let is_rim = |x: i32, y: i32| around(x, y, 1).any(|(x, y)| is_ground(x, y));

    // Exactly the icon, without the room that was only looked at.
    let side = print.side.min(square.width()).min(square.height());
    let left = (square.left + square.right - side) / 2;
    let top = (square.top + square.bottom - side) / 2;
    let all = (top..top + side).flat_map(|y| (left..left + side).map(move |x| (x, y)));
    let tone = all
        .clone()
        .map(|(x, y)| print.at(x, y))
        .max_by_key(|color| apart(*color, ground))?;
    let is_grey = apart([tone[0]; 3], tone) <= 24 && apart(tone, ground) >= 96;
    // Everything in such a sign is the tone, more or less covering.
    let covers = all.map(|(x, y)| share(print.at(x, y), tone, ground).map(|(_, part)| part));
    if is_grey && let Some(covers) = covers.collect::<Option<Vec<f32>>>() {
        let pixel = |cover: f32| {
            let [blue, green, red] = tone.map(|part| (part as f32 * cover).round() as u8);
            [blue, green, red, (cover * 255.0).round() as u8]
        };
        let pixels: Vec<u8> = covers.into_iter().flat_map(pixel).collect();
        return Some((
            Picture {
                width: side as u32,
                height: side as u32,
                pixels: pixels.into(),
            },
            true,
        ));
    }
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    let mut solid = 0;
    for y in top..top + side {
        for x in left..left + side {
            let (mut color, mut cover) = (print.at(x, y), 0.0);
            if !is_ground(x, y) {
                cover = (far(x, y) as f32 / SOLID as f32).min(1.0);
                // Pixels at the rim are the ground mixed with the solid colour beside them.
                let solid = around(x, y, 2).filter(|&(x, y)| !is_ground(x, y) && !is_rim(x, y));
                let beside = solid
                    .max_by_key(|&(x, y)| far(x, y))
                    .map(|(x, y)| print.at(x, y));
                match beside
                    .filter(|_| is_rim(x, y))
                    .and_then(|full| share(color, full, ground))
                {
                    Some((full, part)) => (color, cover) = (full, part),
                    None if cover < 1.0 => {
                        let full = |part: usize| {
                            let off = (color[part] - ground[part]) as f32 / cover;
                            (ground[part] as f32 + off).clamp(0.0, 255.0) as i32
                        };
                        color = [full(0), full(1), full(2)];
                    }
                    None => {}
                }
            }
            solid += u32::from(cover > 0.5);
            pixels.extend(color.map(|part| (part as f32 * cover).round() as u8));
            pixels.push((cover * 255.0).round() as u8);
        }
    }
    let side = side as u32;
    let picture = Picture {
        width: side,
        height: side,
        pixels: pixels.into(),
    };
    (solid >= 12).then_some((picture, false))
}

/// The colour most of the border has.
fn ground(print: &Print, square: Rect) -> [i32; 3] {
    let mut border: Vec<[i32; 3]> = Vec::new();
    for x in square.left..square.right {
        border.extend([print.at(x, square.top), print.at(x, square.bottom - 1)]);
    }
    for y in square.top..square.bottom {
        border.extend([print.at(square.left, y), print.at(square.right - 1, y)]);
    }
    [0, 1, 2].map(|part| {
        let mut values: Vec<i32> = border.iter().map(|color| color[part]).collect();
        values.sort_unstable();
        values[values.len() / 2]
    })
}

/// How much of the full colour is mixed with the ground here. None when it is another colour.
fn share(color: [i32; 3], full: [i32; 3], ground: [i32; 3]) -> Option<([i32; 3], f32)> {
    let off = |color: [i32; 3]| [0, 1, 2].map(|part| (color[part] - ground[part]) as f32);
    let (whole, here) = (off(full), off(color));
    let length: f32 = whole.iter().map(|part| part * part).sum();
    if length < 900.0 {
        return None;
    }
    let mixed: f32 = whole
        .iter()
        .zip(here)
        .map(|(whole, here)| whole * here)
        .sum();
    let part = (mixed / length).clamp(0.0, 1.0);
    let missed = whole
        .iter()
        .zip(here)
        .map(|(whole, here)| (here - part * whole).abs());
    (missed.fold(0.0, f32::max) <= 20.0).then_some((full, part))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [f32; 3] = [40.0, 40.0, 220.0];

    /// A taskbar with a disc in the middle of its only button.
    fn drawn(radius: f32, color: [f32; 3]) -> (Print, Rect) {
        let ground = [32.0, 30.0, 28.0];
        let pixel = |index: i32| {
            let (x, y) = (
                (index % 56) as f32 + 0.5 - 28.0,
                (index / 56) as f32 + 0.5 - 48.0,
            );
            let cover = (radius - x.hypot(y) + 0.5).clamp(0.0, 1.0);
            let mix = |part: usize| {
                let (from, to): (f32, f32) = (ground[part], color[part]);
                (from + (to - from) * cover).round() as u8
            };
            [mix(0), mix(1), mix(2), 0]
        };
        let area = Rect::new(100, 2000, 56, 96);
        (
            Print {
                area,
                side: 32,
                pixels: (0..56 * 96).map(pixel).collect(),
            },
            area,
        )
    }

    #[test]
    fn an_icon_loses_the_ground_behind_it() {
        let (print, button) = drawn(14.0, RED);
        let (picture, plain) = cut_out(&print, button).unwrap();
        assert!(!plain);
        assert_eq!((picture.width, picture.height), (32, 32));
        let at = |x: usize, y: usize| &picture.pixels[(y * 32 + x) * 4..][..4];
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(16, 16), [40, 40, 220, 255]);
        // The rim is the same red, only thinner, so no dark line stays around it.
        for pixel in picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[3] > 40)
        {
            let red = f32::from(pixel[2]) * 255.0 / f32::from(pixel[3]);
            assert!((red - 220.0).abs() < 8.0, "{pixel:?}");
        }
    }

    #[test]
    fn a_white_sign_is_told_from_a_picture() {
        let (print, button) = drawn(10.0, [250.0, 250.0, 250.0]);
        let (picture, plain) = cut_out(&print, button).unwrap();
        let cover = |x: usize, y: usize| picture.pixels[(y * 32 + x) * 4 + 3];
        assert!(plain && cover(16, 16) == 255 && cover(1, 1) == 0);
    }

    #[test]
    fn an_empty_place_has_no_picture() {
        let (print, button) = drawn(0.0, RED);
        assert_eq!(cut_out(&print, button), None);
        let (other, _) = drawn(9.0, RED);
        assert_ne!(print.mark(button), other.mark(button));
        assert_eq!(print.mark(button), drawn(0.0, RED).0.mark(button));
    }
}
