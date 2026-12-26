//! The name of the landscape in large letters, with a line that tells what can be heard.

use super::layout::title::{GAP, LETTERS, LINE, LINE_TEXT, SMALLEST};
use super::map::Map;
use super::{snapped, whole};
use crate::panel::Cx;
use crate::state::State;
use crate::words::either;
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::layers::{Layer, Motion, Stage};
use tsuta_ui::motion::Curve;

const WHITE: Color = Color::rgb(0xFFFFFF);
const BELOW: Style = Style::new(LINE_TEXT, Weight::Medium).tracked(-0.012);
/// Around the letters, whose ends may stick out.
const ROOM: f32 = 12.0;

const fn letters(size: f32) -> Style {
    Style::new(size, Weight::Regular).tracked(-0.035).titled()
}

pub struct Title {
    pub layer: Layer,
    /// Where the letters end.
    end: f32,
    line: Layer,
    long: f32,
    words: String,
}

impl Title {
    pub fn new(map: &Map, begun: bool, cx: &mut Cx) -> Title {
        let (stage, scale, scene) = (cx.stage, cx.scale, cx.state.scenery.scene);
        let (at, width) = map.title(&scene.places());
        let layer = stage.group();
        let mut size = LETTERS * map.size;
        let wide = cx.canvas.width(scene.title(), letters(size));
        size = (size * (width / wide).min(1.0)).max(SMALLEST);
        let high = size * 1.12;
        let area = (whole(width + ROOM * 2.0, scale), whole(high + ROOM * 2.0, scale));
        let title = stage.painted(cx.canvas, area.0, area.1, |canvas| {
            canvas.text(scene.title(), Rect::new(ROOM, ROOM, width + ROOM, high), letters(size), WHITE);
        });
        let put = |part: &Layer, x: f32, y: f32| {
            part.move_to(Point { x: snapped(x, scale), y: snapped(y, scale) }, Motion::AT_ONCE);
            layer.add(part);
        };
        put(&title, at.x - ROOM, at.y - LINE - GAP - high - ROOM);
        let words = line(cx.state, begun);
        let long = whole(map.line_width(&scene.places(), LINE), scale);
        let line = stage.painted(cx.canvas, long, whole(LINE, scale), |canvas| write(canvas, &words, long));
        put(&line, at.x, at.y - LINE);
        let end = at.x + cx.canvas.width(scene.title(), letters(size)).min(width);
        Title { layer, end, line, long, words }
    }

    /// How far to the right the shade below the title has to reach.
    pub fn shade_width(&self, area: Rect) -> f32 {
        (SHADE.0 * area.w).max((self.end - SHADE_X * area.w) / 0.48)
    }

    /// Says what can be heard now.
    pub fn follow(&mut self, begun: bool, cx: &mut Cx) {
        let words = line(cx.state, begun);
        if words != self.words {
            let long = self.long;
            cx.stage.paint_again(&self.line, cx.canvas, |canvas| write(canvas, &words, long));
            self.words = words;
        }
    }
}

fn write(canvas: &mut Canvas, words: &str, width: f32) {
    canvas.text(words, Rect::new(0.0, 0.0, width, LINE), BELOW, Color::rgb(0xE2F1E9));
}

fn line(state: &State, begun: bool) -> String {
    let scenery = &state.scenery;
    let places = scenery.scene.places();
    let heard = places.iter().zip(scenery.spots()).filter(|(_, spot)| spot.on);
    // The sentence has the word for sound already.
    let names: Vec<&str> = heard.map(|(place, _)| place.name().trim_end_matches(" 소리")).collect();
    if names.is_empty() {
        return either("지금은 조용해요", "It is quiet now").to_owned();
    }
    let names = names.join(", ").to_lowercase();
    let softer = scenery.duck && state.song.as_ref().is_some_and(|song| song.playing);
    if !scenery.playing && begun {
        either("잠시 멈췄어요", "Paused").to_owned()
    } else if !scenery.playing {
        either("재생을 누르면 {} 소리가 들려요", "Press play to hear {}").replace("{}", &names)
    } else if softer {
        either("노래가 나오는 동안 작게 들려요", "Softer while music plays").to_owned()
    } else {
        either("{} 소리가 들려요", "You hear {}").replace("{}", &names)
    }
}

/// Middle of the shade and its reach, as parts of the window.
const SHADE_X: f32 = 0.06;
const SHADE: (f32, f32) = (0.62, 0.46);

/// Shade below the title, so that it can be read on every landscape. It lies in the lower left corner of the window.
pub fn scrim(stage: &Stage, area: Rect, reach: f32) -> Layer {
    // So soft a picture needs few pixels.
    const COARSE: f32 = 8.0;
    let (middle, radius) = ((SHADE_X * area.w, 1.04 * area.h), (reach, SHADE.1 * area.h));
    let columns = ((middle.0 + radius.0) / COARSE).ceil().max(1.0) as u32;
    let rows = ((area.h - middle.1 + radius.1) / COARSE).ceil().max(1.0) as u32;
    let (width, height) = (columns as f32 * COARSE, rows as f32 * COARSE);
    let color = Color::rgb(0x031A18);
    let mut pixels = Vec::with_capacity((columns * rows * 4) as usize);
    for row in 0..rows {
        let y = area.h - height + (row as f32 + 0.5) * COARSE;
        for column in 0..columns {
            let x = (column as f32 + 0.5) * COARSE;
            let far = ((x - middle.0) / radius.0).hypot((y - middle.1) / radius.1);
            let alpha = if far < 0.45 { 0.86 - 0.26 * far / 0.45 } else { (0.6 * (1.0 - far) / 0.55).max(0.0) };
            pixels.extend([color.b, color.g, color.r, 1.0].map(|part| (part * alpha * 255.0).round() as u8));
        }
    }
    let scrim = stage.photo(&Arc::new(Picture { width: columns, height: rows, pixels }), width, height);
    scrim.move_to(Point { x: 0.0, y: area.h - height }, Motion::AT_ONCE);
    scrim
}

/// One title goes and the next one comes.
pub const CHANGES: Motion = Motion::new(320, Curve::EVEN);
