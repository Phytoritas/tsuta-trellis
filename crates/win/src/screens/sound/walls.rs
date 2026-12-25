//! The landscape. A small picture is there at once, the sharp one follows from another thread. The next landscape
//! comes over the one before it, and that one goes when nothing of it can be seen any more.

use super::map::Map;
use super::pane;
use crate::assets;
use crate::panel::Cx;
use crate::scenery::Scene;
use std::sync::Arc;
use std::time::Instant;
use trellis_files::api::Picture;
use tsuta_ui::desk::PANE_RADIUS;
use tsuta_ui::geometry::{Point, Rect};
use tsuta_ui::glass::Light;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;
use tsuta_ui::theme::Desk;

/// Time for one landscape to take the place of another.
const TURNS: u64 = 800;
/// Time for the sharp picture to come over the small one.
const CLEARS: u64 = 160;
/// How far Windows blurs what lies behind glass, as a standard deviation.
const BLUR: f32 = 20.0;
/// Side of a pixel in a picture that is so soft.
const CELL: f32 = 8.0;

/// A landscape in the pixels of the window, read on another thread.
pub struct Sharp {
    scene: Scene,
    picture: Arc<Picture>,
}

struct Wall {
    scene: Scene,
    size: (u32, u32),
    layer: Layer,
    /// Holds the pictures, below the light behind the bar.
    pictures: Layer,
    /// The light behind the bar and that behind the panel.
    bar: Layer,
    glass: Layer,
    asked: bool,
    sharp: bool,
}

#[derive(Default)]
pub struct Walls {
    group: Option<Layer>,
    /// Lies directly below the panel, and moves with it.
    below: Option<Layer>,
    /// The last one lies on top.
    list: Vec<Wall>,
    /// When the ones below the last can go.
    until: Option<Instant>,
}

fn pixels(cx: &Cx) -> (u32, u32) {
    ((cx.area.w * cx.scale).round().max(1.0) as u32, (cx.area.h * cx.scale).round().max(1.0) as u32)
}

impl Walls {
    /// All layers of the window are new. A sharp picture of the right size is kept, because reading it takes long.
    pub fn layers(&mut self, map: &Map, small: &Arc<Picture>, below: &Layer, desk: &Desk, cx: &mut Cx) {
        let group = cx.stage.group();
        cx.stage.below.add(&group);
        let size = pixels(cx);
        let last = self.list.pop().filter(|wall| wall.scene == cx.state.scenery.scene && wall.size == size);
        (self.list, self.until) = (Vec::new(), None);
        if let Some(mut wall) = last {
            wall.layer.fade_to(1.0, Motion::AT_ONCE);
            group.add(&wall.layer);
            // The theme may be another one.
            wall.layer.remove(&wall.bar);
            wall.bar = behind_bar(map, small, cx);
            wall.layer.add(&wall.bar);
            wall.glass = behind_pane(map, small, desk, cx);
            below.add(&wall.glass);
            self.list.push(wall);
        }
        (self.group, self.below) = (Some(group), Some(below.clone()));
        if self.list.is_empty() {
            self.show(map, small, desk, Motion::AT_ONCE, cx);
        }
    }

    /// Goes to the landscape of the state.
    pub fn turn(&mut self, map: &Map, small: &Arc<Picture>, desk: &Desk, cx: &mut Cx) {
        self.show(map, small, desk, Motion::new(TURNS, Curve::EVEN), cx);
    }

    fn show(&mut self, map: &Map, small: &Arc<Picture>, desk: &Desk, motion: Motion, cx: &mut Cx) {
        let (Some(group), Some(below)) = (&self.group, &self.below) else { return };
        let (whole, scene) = (cx.area, cx.state.scenery.scene);
        let (layer, pictures) = (cx.stage.group(), cx.stage.group());
        pictures.add(&cx.stage.photo(small, whole.w, whole.h));
        layer.add(&pictures);
        let (bar, glass) = (behind_bar(map, small, cx), behind_pane(map, small, desk, cx));
        layer.add(&bar);
        if !motion.time.is_zero() {
            for layer in [&layer, &glass] {
                layer.fade_to(0.0, Motion::AT_ONCE);
                layer.fade_to(1.0, motion);
            }
            let until = cx.now + motion.time;
            self.until = Some(until);
            cx.orders.wake_at(until);
        }
        group.add(&layer);
        below.add(&glass);
        // Somebody who tries all of them quickly should not fill the memory.
        while self.list.len() > 1 {
            let old = self.list.remove(0);
            group.remove(&old.layer);
            below.remove(&old.glass);
        }
        self.list.push(Wall { scene, size: pixels(cx), layer, pictures, bar, glass, asked: false, sharp: false });
        self.ask(cx);
    }

    /// The panel gets other colours, and the light behind it follows. Returns the one before, which has to go.
    pub fn relight(&mut self, map: &Map, small: &Arc<Picture>, desk: &Desk, motion: Motion, cx: &mut Cx) -> Option<Layer> {
        let (below, wall) = (self.below.as_ref()?, self.list.last_mut()?);
        let glass = behind_pane(map, small, desk, cx);
        glass.fade_to(0.0, Motion::AT_ONCE);
        glass.fade_to(1.0, motion);
        below.add(&glass);
        Some(std::mem::replace(&mut wall.glass, glass))
    }

    /// Reads the sharp picture, unless it is there or on its way.
    pub fn ask(&mut self, cx: &mut Cx) {
        if let Some(wall) = self.list.last_mut().filter(|wall| !wall.sharp && !wall.asked) {
            wall.asked = true;
            let (scene, (width, height)) = (wall.scene, wall.size);
            cx.orders.work(move || assets::wallpaper(scene, width, height).ok().map(|picture| Sharp { scene, picture }));
        }
    }

    /// The sharp picture came when nobody looked. It is read again when the screen comes back.
    pub fn missed(&mut self) {
        self.list.iter_mut().for_each(|wall| wall.asked = false);
    }

    pub fn arrived(&mut self, sharp: &Sharp, cx: &mut Cx) {
        let size = (sharp.picture.width, sharp.picture.height);
        let Some(wall) = self.list.last_mut().filter(|wall| !wall.sharp && wall.scene == sharp.scene && wall.size == size) else {
            return;
        };
        let photo = cx.stage.photo(&sharp.picture, cx.area.w, cx.area.h);
        photo.fade_to(0.0, Motion::AT_ONCE);
        photo.fade_to(1.0, Motion::new(CLEARS, Curve::EVEN));
        wall.pictures.add(&photo);
        wall.sharp = true;
    }

    /// Lets go of what is covered.
    pub fn tidy(&mut self, cx: &mut Cx) {
        let Some(until) = self.until else { return };
        if cx.now < until {
            cx.orders.wake_at(until);
            return;
        }
        self.until = None;
        if let (Some(group), Some(below)) = (&self.group, &self.below) {
            for wall in self.list.drain(..self.list.len().saturating_sub(1)) {
                group.remove(&wall.layer);
                below.remove(&wall.glass);
            }
        }
    }

    /// How much of the landscape is there, for opening and closing.
    pub fn fade(&self, opacity: f32, motion: Motion) {
        if let Some(group) = &self.group {
            group.fade_to(opacity, motion);
        }
    }
}

/// What the glass of the bar shows of the landscape. The bar has the colours of the theme.
fn behind_bar(map: &Map, small: &Picture, cx: &Cx) -> Layer {
    let bar = map.bar;
    let soft = softened(small, map.whole, bar, cx.desk.light);
    let (wide, high) = (soft.width as f32 * CELL, soft.height as f32 * CELL);
    let light = cx.stage.photo(&soft, wide, high);
    light.cut_to([0.0, 0.0, wide - bar.w, high - bar.h], Motion::AT_ONCE);
    light.move_to(Point { x: bar.x, y: bar.y }, Motion::AT_ONCE);
    light
}

/// The same for the panel, counted from its corner.
fn behind_pane(map: &Map, small: &Picture, desk: &Desk, cx: &mut Cx) -> Layer {
    let place = pane::place(map, cx.scale);
    let soft = softened(small, map.whole, place, desk.light);
    let glass = cx.stage.painted(cx.canvas, place.w, place.h, |canvas| {
        canvas.picture(&soft, Rect::new(0.0, 0.0, place.w, place.h), PANE_RADIUS, 1.0);
    });
    glass.move_to(Point { x: place.x, y: place.y }, Motion::AT_ONCE);
    glass
}

/// What a pane of glass over this part of the window shows of the landscape. Windows does the same with the desktop
/// behind a window, but the landscape is in the window itself.
fn softened(small: &Picture, whole: Rect, part: Rect, light: Light) -> Arc<Picture> {
    const REACH: usize = 7;
    let spread = BLUR / CELL;
    let (columns, rows) = ((part.w / CELL).ceil().max(1.0) as usize, (part.h / CELL).ceil().max(1.0) as usize);
    let (wide, high) = (columns + REACH * 2, rows + REACH * 2);
    // The picture fills the window and is cut at the sides that are too long.
    let grow = (whole.w / small.width as f32).max(whole.h / small.height as f32);
    let cut = ((small.width as f32 * grow - whole.w) / 2.0, (small.height as f32 * grow - whole.h) / 2.0);
    let range = |at: f32, cut: f32, from: f32, to: f32, length: u32| {
        let pixel = |at: f32| ((at.clamp(from, to) + cut) / grow).clamp(0.0, length as f32 - 1.0) as usize;
        pixel(at)..pixel(at + CELL).max(pixel(at) + 1)
    };
    let mut cells = Vec::with_capacity(wide * high);
    for row in 0..high {
        let y = part.y + (row as f32 - REACH as f32) * CELL;
        let lines = range(y, cut.1, 0.0, whole.h, small.height);
        for column in 0..wide {
            let x = part.x + (column as f32 - REACH as f32) * CELL;
            let across = range(x, cut.0, 0.0, whole.w, small.width);
            let count = (lines.len() * across.len()) as f32 * 255.0;
            let mut sum = [0.0f32; 3];
            for line in lines.clone() {
                let line = line * small.width as usize;
                let pixels = &small.pixels[(line + across.start) * 4..(line + across.end) * 4];
                for pixel in pixels.as_chunks::<4>().0 {
                    (0..3).for_each(|part| sum[part] += f32::from(pixel[part]));
                }
            }
            cells.push(sum.map(|part| part / count));
        }
    }
    let mut weights: [f32; REACH * 2 + 1] = std::array::from_fn(|step| {
        let far = (step as f32 - REACH as f32) / spread;
        (-far * far / 2.0).exp()
    });
    let all: f32 = weights.iter().sum();
    weights.iter_mut().for_each(|weight| *weight /= all);
    // First across, then down. What is left has nothing beside it that is missing.
    let blurred = |from: &[[f32; 3]], width: usize, step: usize, columns: usize, rows: usize| -> Vec<[f32; 3]> {
        let mut to = Vec::with_capacity(columns * rows);
        for start in (0..rows).flat_map(|row| (0..columns).map(move |column| row * width + column)) {
            let mut sum = [0.0; 3];
            for (index, weight) in weights.iter().enumerate() {
                (0..3).for_each(|part| sum[part] += from[start + index * step][part] * weight);
            }
            to.push(sum);
        }
        to
    };
    let across = blurred(&cells, wide, 1, columns, high);
    let soft = blurred(&across, columns, columns, columns, rows);
    let mut pixels = Vec::with_capacity(soft.len() * 4);
    for [blue, green, red] in soft {
        let grey = red * 0.299 + green * 0.587 + blue * 0.114;
        let lit = |part: f32| part * light.color + (light.contrast - light.color) * grey + light.floor;
        pixels.extend([blue, green, red].map(|part| (lit(part) * 255.0).round().clamp(0.0, 255.0) as u8));
        pixels.push(255);
    }
    Arc::new(Picture { width: columns as u32, height: rows as u32, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_ui::theme::DESK_LIGHT;

    #[test]
    fn soft_light_keeps_an_even_colour() {
        let pixels = [90, 140, 60, 255].repeat(480 * 270);
        let small = Picture { width: 480, height: 270, pixels };
        let (whole, part) = (Rect::new(0.0, 0.0, 1600.0, 900.0), Rect::new(1216.0, 677.0, 356.0, 195.0));
        let light = Light { floor: 0.0, contrast: 1.0, color: 1.0 };
        let soft = softened(&small, whole, part, light);
        assert!((soft.width as f32 * CELL, soft.height as f32 * CELL) >= (part.w, part.h));
        assert!(soft.pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == [90, 140, 60, 255]));
        let soft = softened(&small, whole, Rect::new(0.0, 0.0, 1600.0, 40.0), DESK_LIGHT.light);
        assert!(soft.pixels.iter().all(|part| *part > 180), "a light pane is bright over every landscape");
    }
}
