//! The landscape. A small picture is there at once, the sharp one follows from another thread. The next landscape
//! comes over the one before it, and that one goes when nothing of it can be seen any more.

use super::map::Map;
use crate::assets;
use crate::panel::Cx;
use crate::scenery::Scene;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;
use trellis_files::api::Picture;
use tsuta_ui::layers::{Layer, Motion};
use tsuta_ui::motion::Curve;

/// Time for one landscape to take the place of another.
const TURNS: u64 = 800;
/// Time for the sharp picture to come over the small one.
const CLEARS: u64 = 160;
/// Light behind the bar, in pixels of a very small picture.
const SOFT: (u32, u32) = (120, 68);

/// A landscape in the pixels of the window, read on another thread.
pub struct Sharp {
    scene: Scene,
    picture: Arc<Picture>,
}

struct Wall {
    scene: Scene,
    size: (u32, u32),
    layer: Layer,
    /// Holds the pictures, below the light of the bar.
    pictures: Layer,
    asked: bool,
    sharp: bool,
}

#[derive(Default)]
pub struct Walls {
    group: Option<Layer>,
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
    pub fn layers(&mut self, map: &Map, small: &Arc<Picture>, cx: &mut Cx) {
        let group = cx.stage.group();
        cx.stage.below.add(&group);
        let size = pixels(cx);
        let last = self.list.pop().filter(|wall| wall.scene == cx.state.scenery.scene && wall.size == size);
        (self.list, self.until) = (Vec::new(), None);
        if let Some(wall) = last {
            wall.layer.fade_to(1.0, Motion::AT_ONCE);
            group.add(&wall.layer);
            self.list.push(wall);
        }
        self.group = Some(group);
        if self.list.is_empty() {
            self.show(map, small, Motion::AT_ONCE, cx);
        }
    }

    /// Goes to the landscape of the state.
    pub fn turn(&mut self, map: &Map, small: &Arc<Picture>, cx: &mut Cx) {
        self.show(map, small, Motion::new(TURNS, Curve::EVEN), cx);
    }

    fn show(&mut self, map: &Map, small: &Arc<Picture>, motion: Motion, cx: &mut Cx) {
        let Some(group) = &self.group else { return };
        let (whole, scene) = (cx.area, cx.state.scenery.scene);
        let (layer, pictures) = (cx.stage.group(), cx.stage.group());
        pictures.add(&cx.stage.photo(small, whole.w, whole.h));
        layer.add(&pictures);
        let light = cx.stage.photo(&softened(small, rows(map)), whole.w, whole.h);
        light.cut_to([0.0, map.bar.y, 0.0, whole.h - map.bar.bottom()], Motion::AT_ONCE);
        layer.add(&light);
        if !motion.time.is_zero() {
            layer.fade_to(0.0, Motion::AT_ONCE);
            layer.fade_to(1.0, motion);
            let until = cx.now + motion.time;
            self.until = Some(until);
            cx.orders.wake_at(until);
        }
        group.add(&layer);
        // Somebody who tries all of them quickly should not fill the memory.
        while self.list.len() > 1 {
            group.remove(&self.list.remove(0).layer);
        }
        self.list.push(Wall { scene, size: pixels(cx), layer, pictures, asked: false, sharp: false });
        self.ask(cx);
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
        if let Some(group) = &self.group {
            for wall in self.list.drain(..self.list.len().saturating_sub(1)) {
                group.remove(&wall.layer);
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

/// The rows of the soft picture that lie below the bar. A picture that is too high is cut above and below.
fn rows(map: &Map) -> Range<usize> {
    let grow = (map.whole.w / SOFT.0 as f32).max(map.whole.h / SOFT.1 as f32);
    let cut = (SOFT.1 as f32 * grow - map.whole.h) / 2.0;
    let row = |y: f32| ((y + cut) / grow).max(0.0);
    (row(map.bar.y) as usize).saturating_sub(1)..(row(map.bar.bottom()).ceil() as usize + 1).min(SOFT.1 as usize)
}

/// Rows of the picture very small and blurred, with a little more colour. They stand for the light that a pane of
/// glass over it lets through. The other rows stay black.
fn softened(small: &Picture, rows: Range<usize>) -> Arc<Picture> {
    const REACH: i32 = 5;
    const SPREAD: f32 = 2.0;
    const COLOUR: f32 = 1.3;
    let (width, height) = (SOFT.0 as usize, SOFT.1 as usize);
    let (wide, high) = (small.width as usize, small.height as usize);
    // Every pixel is the middle of the part of the picture that it stands for.
    let mut coarse = vec![[0.0f32; 3]; width * height];
    let near = rows.start.saturating_sub(REACH as usize)..(rows.end + REACH as usize).min(height);
    for (index, sum) in coarse.iter_mut().enumerate().take(near.end * width).skip(near.start * width) {
        let (x, y) = (index % width, index / width);
        let (left, right) = (x * wide / width, ((x + 1) * wide / width).max(x * wide / width + 1));
        let (top, bottom) = (y * high / height, ((y + 1) * high / height).max(y * high / height + 1));
        for row in top..bottom {
            let line = &small.pixels[(row * wide + left) * 4..(row * wide + right) * 4];
            for pixel in line.as_chunks::<4>().0 {
                (0..3).for_each(|part| sum[part] += f32::from(pixel[part]));
            }
        }
        let count = ((right - left) * (bottom - top)) as f32;
        sum.iter_mut().for_each(|part| *part /= count);
    }
    let weights: Vec<f32> = (-REACH..=REACH).map(|step| (-(step * step) as f32 / (2.0 * SPREAD * SPREAD)).exp()).collect();
    let whole: f32 = weights.iter().sum();
    let blurred = |from: &[[f32; 3]], across: bool, rows: &Range<usize>| -> Vec<[f32; 3]> {
        let at = |index: usize| {
            let (x, y) = ((index % width) as i32, (index / width) as i32);
            let mut sum = [0.0; 3];
            if !rows.contains(&(index / width)) {
                return sum;
            }
            for (step, weight) in (-REACH..=REACH).zip(&weights) {
                let (x, y) = if across { (x + step, y) } else { (x, y + step) };
                let near = y.clamp(0, height as i32 - 1) as usize * width + x.clamp(0, width as i32 - 1) as usize;
                (0..3).for_each(|part| sum[part] += from[near][part] * weight / whole);
            }
            sum
        };
        (0..from.len()).map(at).collect()
    };
    let soft = blurred(&blurred(&coarse, true, &near), false, &rows);
    let mut pixels = Vec::with_capacity(soft.len() * 4);
    for [blue, green, red] in soft {
        let grey = blue * 0.072 + green * 0.715 + red * 0.213;
        pixels.extend([blue, green, red].map(|part| (grey + (part - grey) * COLOUR).round().clamp(0.0, 255.0) as u8));
        pixels.push(255);
    }
    Arc::new(Picture { width: SOFT.0, height: SOFT.1, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_light_keeps_an_even_colour() {
        let pixels = [90, 140, 60, 255].repeat(480 * 270);
        let soft = softened(&Picture { width: 480, height: 270, pixels }, 0..68);
        let first: [u8; 4] = soft.pixels[..4].try_into().unwrap();
        assert!(first[1] > 140 && first[2] < 60, "more colour, {first:?}");
        assert!(soft.pixels.as_chunks::<4>().0.iter().all(|pixel| *pixel == first));
    }
}
