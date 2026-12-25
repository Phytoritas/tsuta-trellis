//! Texts, signs, sliders and buttons in the way Trellis draws them. Everything on the sheet is made of these.

use super::layout::*;
use crate::panel::View;
use crate::parts;
use crate::weather::Sky;
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_ui::canvas::{Align, Canvas, Keep, Style, Weight};
use tsuta_ui::desk::{BUTTON_HEIGHT, BUTTON_RADIUS};
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::theme::Desk;

/// The colours of a row, which are others on the band of the chosen one.
#[derive(Clone, Copy)]
pub struct Look {
    pub ink: Color,
    pub soft: Color,
    pub accent: Color,
    pub chosen: bool,
}

impl Look {
    pub fn usual(desk: &Desk) -> Look {
        Look { ink: desk.ink, soft: desk.ink_soft, accent: desk.accent, chosen: false }
    }

    pub fn chosen(desk: &Desk) -> Look {
        let ink = desk.chosen_ink;
        Look { ink, soft: ink.fade(0.94), accent: ink, chosen: true }
    }

    pub fn style(&self, view: &View) -> Style {
        if self.chosen { parts::strong() } else { body(view) }
    }
}

pub fn body(view: &View) -> Style {
    parts::body(view.desk.theme.dark)
}

pub fn fact(view: &View) -> Style {
    parts::fact(view.desk.theme.dark)
}

pub fn small(view: &View) -> Style {
    parts::small(view.desk.theme.dark)
}

pub fn button_style() -> Style {
    Style { weight: Weight::Semibold, size: 13.0, ..parts::strong() }
}

pub fn title() -> Style {
    Style { size: 17.0, ..parts::strong() }
}

/// Sundays and holidays, dark enough for small figures on glass.
pub fn red(view: &View) -> Color {
    Color::rgb(if view.desk.theme.dark { 0xFFA27A } else { 0xA63A12 })
}

/// The colours of the sun and the rain belong to the sky and stay the same in every theme.
pub fn color_of(sky: Sky, view: &View) -> Color {
    let dark = view.desk.theme.dark;
    match sky {
        Sky::Clear => Color::rgb(if dark { 0xF5BC5E } else { 0xB86A00 }),
        Sky::Rain | Sky::Storm | Sky::Snow => Color::rgb(if dark { 0x86C3F0 } else { 0x1F6FA8 }),
        _ => view.desk.ink_soft,
    }
}

pub fn sign(canvas: &mut Canvas, icon: Icon, center: Point, side: f32, color: Color) {
    let area = Rect::new(center.x - side / 2.0, center.y - side / 2.0, side, side);
    canvas.icon(icon, area, if icon == Icon::Pause { side * 0.125 } else { (side * 0.078).max(1.2) }, color);
}

/// Canvas::width shapes an unconstrained line. Draw that layout again at the measured position
/// wherever it fits, even when the same words appear in columns of different widths.
pub fn label(canvas: &mut Canvas, words: &str, area: Rect, style: Style, ink: Color) -> f32 {
    const MEASURED: f32 = 100_000.0;
    let width = canvas.width(words, style);
    if width > area.w {
        canvas.text(words, area, style, ink);
    } else {
        let x = match style.align {
            Align::Left => area.x,
            Align::Right => area.right() - width,
            Align::Center => area.center().x - width / 2.0,
        };
        canvas.text(words, Rect { x, w: MEASURED, ..area }, style.aligned(Align::Left).keeping(Keep::Start), ink);
    }
    width
}

/// A text that ends at the right side of the area. Gives its width.
pub fn ending(canvas: &mut Canvas, words: &str, area: Rect, style: Style, color: Color) -> f32 {
    if words.is_empty() {
        return 0.0;
    }
    label(canvas, words, area, style.aligned(Align::Right), color)
}

/// The name of a part, with a quiet note at its right end.
pub fn heading(canvas: &mut Canvas, view: &View, area: Rect, words: &str, note: &str) {
    canvas.text(words, area, parts::strong(), view.desk.ink);
    ending(canvas, note, area, small(view), view.desk.ink_soft);
}

pub fn hairline(canvas: &mut Canvas, view: &View, x: f32, y: f32, w: f32) {
    let theme = &view.desk.theme;
    canvas.fill(Rect::new(x, canvas.snap(y), w, 1.0), theme.line.fade(if theme.dark { 1.2 } else { 1.35 }));
}

/// A small track with a white knob.
pub fn slider(canvas: &mut Canvas, view: &View, area: Rect, value: f32, look: Look) {
    let theme = &view.desk.theme;
    let middle = area.center().y;
    let end = area.x + area.w * value.clamp(0.0, 1.0);
    let track = if look.chosen { look.ink.alpha(0.3) } else { theme.ink.alpha(if theme.dark { 0.17 } else { 0.14 }) };
    canvas.round(Rect::new(area.x, middle - 1.5, area.w, 3.0), 1.5, track);
    canvas.round(Rect::new(area.x, middle - 1.5, end - area.x, 3.0), 1.5, look.accent);
    let knob = Rect::new(end - 5.5, middle - 5.5, 11.0, 11.0);
    canvas.shadow(knob, 5.5, 2.5, Color::rgb(0).alpha(0.3));
    canvas.outline(knob.inset(-0.75, -0.75), 6.25, 0.75, Color::rgb(0x0A3222).alpha(0.3));
    canvas.circle(knob.center(), 5.5, Color::rgb(0xFFFFFF));
}

/// A slider of something that is off.
pub fn volume(canvas: &mut Canvas, view: &View, area: Rect, value: f32, off: bool) {
    let look = Look::usual(view.desk);
    if off {
        canvas.faded(area.inset(-10.0, 0.0), 0.45, |canvas| slider(canvas, view, area, value, look));
    } else {
        slider(canvas, view, area, value, look);
    }
}

/// A page with lines of text, as in the columns of Trellis.
pub fn page(canvas: &mut Canvas, view: &View, center: Point, side: f32, look: Look) {
    let unit = side / 24.0;
    let area = Rect::new(center.x - 7.6 * unit, center.y - 9.1 * unit, 15.2 * unit, 18.2 * unit);
    let ground = if view.desk.theme.dark || look.chosen { 0.1 } else { 0.72 };
    canvas.round(area, 3.2 * unit, Color::rgb(0xFFFFFF).alpha(ground));
    canvas.outline(area, 3.2 * unit, 1.35 * unit, look.soft.fade(0.85));
    let whole = Rect::new(center.x - side / 2.0, center.y - side / 2.0, side, side);
    canvas.icon(Icon::TextLines, whole, 1.5 * unit, look.soft);
}

pub fn photo(canvas: &mut Canvas, picture: &Arc<Picture>, area: Rect, radius: f32, edge: Color) {
    let area = canvas.snapped(area);
    canvas.picture(picture, area, radius, 1.0);
    canvas.outline(area, radius, 0.5, edge.alpha(0.18));
}

/// Where a photo will be, or a sign for something without one.
pub fn blank(canvas: &mut Canvas, view: &View, area: Rect, radius: f32, icon: Option<Icon>) {
    canvas.round(area, radius, view.desk.fill);
    if let Some(icon) = icon {
        sign(canvas, icon, area.center(), (area.h * 0.3).min(46.0), view.desk.ink_soft);
    }
}

/// The box of a thing to do.
pub fn tick(canvas: &mut Canvas, view: &View, center: Point, done: bool, look: Look) {
    let area = Rect::new(center.x - 8.5, center.y - 8.5, 17.0, 17.0);
    if done {
        let (ground, mark) = if look.chosen { (look.ink, view.desk.chosen) } else { (view.desk.chosen, view.desk.chosen_ink) };
        canvas.round(area, 5.0, ground);
        sign(canvas, Icon::Check, area.center(), 13.0, mark);
    } else {
        canvas.outline(area, 5.0, 1.4, if look.chosen { look.soft } else { view.desk.ink_faint });
    }
}

/// A text that is struck through when it is done.
pub fn task(canvas: &mut Canvas, view: &View, words: &str, area: Rect, done: bool, look: Look) {
    let color = if done { look.soft } else { look.ink };
    let style = look.style(view);
    let width = label(canvas, words, area, style, color).min(area.w);
    if done && width > 0.0 {
        canvas.fill(Rect::new(area.x, canvas.snap(area.center().y), width, 1.0), color.fade(0.8));
    }
}

/// What is known about something, one line each with hairlines between them. Gives the height.
pub fn facts(canvas: &mut Canvas, view: &View, area: Rect, facts: &[(&str, String)]) -> f32 {
    let mut y = area.y;
    for (index, (name, value)) in facts.iter().filter(|fact| !fact.1.is_empty()).enumerate() {
        if y + FACT > area.bottom() + 1.0 {
            break;
        }
        if index > 0 {
            hairline(canvas, view, area.x, y, area.w);
        }
        let row = Rect::new(area.x, y, area.w, FACT);
        canvas.text(name, Rect { w: FACT_NAME - 4.0, ..row }, fact(view), view.desk.ink_soft);
        let value_area = Rect::new(row.x + FACT_NAME, row.y, row.w - FACT_NAME, row.h);
        canvas.text(value, value_area, fact(view), view.desk.ink);
        y += FACT;
    }
    y - area.y
}

/// Keep the last visible baseline above the facts, including when the whole text has just one extra line.
pub fn excerpt(canvas: &mut Canvas, text: &str, area: Rect, style: Style, ink: Color) -> f32 {
    let pitch = style.line_height();
    let room = Rect { h: (area.h / pitch).floor() * pitch, ..area };
    if room.h < pitch {
        return 0.0;
    }
    let whole = canvas.paragraph_height(text, room.w, style);
    if whole <= room.h + 0.01 {
        return canvas.paragraph(text, room, style, ink);
    }
    canvas.clipped(room, |canvas| {
        if room.h < 78.0 {
            let last = Rect { y: room.bottom() - pitch, h: pitch, ..room };
            canvas.clipped(Rect { h: room.h - pitch, ..room }, |canvas| canvas.paragraph(text, room, style, ink));
            canvas.clipped(last, |canvas| canvas.paragraph(text, room, style, ink.fade(0.5)));
        } else {
            canvas.soft_ends(room, 0.0, 26.0, |canvas| canvas.paragraph(text, room, style, ink));
        }
    });
    room.h
}

/// A button with words, and perhaps the key that does the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub words: &'static str,
    pub key: &'static str,
    /// What Enter does.
    pub main: bool,
}

impl Button {
    pub fn new(words: &'static str) -> Button {
        Button { words, key: "", main: false }
    }

    pub fn main(words: &'static str) -> Button {
        Button { words, key: "Enter", main: true }
    }

    pub fn width(&self, canvas: &mut Canvas, view: &View, side: f32, with_key: bool) -> f32 {
        let tail = if self.key.is_empty() || !with_key { 0.0 } else { 9.0 + canvas.width(self.key, small(view)) };
        side * 2.0 + canvas.width(self.words, button_style()) + tail
    }

    pub fn paint(&self, canvas: &mut Canvas, view: &View, area: Rect, (hovered, held): (bool, bool)) {
        let theme = &view.desk.theme;
        let style = button_style();
        let wide = canvas.width(self.words, style);
        let tail = if self.key.is_empty() { 0.0 } else { 9.0 + canvas.width(self.key, small(view)) };
        let tail = if wide + tail + 12.0 > area.w { 0.0 } else { tail };
        let quiet = if theme.dark { 0.1 } else { 0.075 };
        let (ground, ink, soft) = match (self.main, hovered) {
            (true, false) => (theme.chosen, theme.chosen_ink, theme.chosen_ink.fade(0.94)),
            (true, true) => (theme.chosen.mix(theme.accent, 0.22), theme.chosen_ink, theme.chosen_ink.fade(0.94)),
            (false, hovered) => (theme.ink.alpha(if hovered { quiet * 1.7 } else { quiet }), theme.ink, theme.ink_soft),
        };
        canvas.round(area, BUTTON_RADIUS, if held { ground.mix(theme.ink.alpha(ground.a), 0.12) } else { ground });
        let x = area.x + (area.w - wide - tail) / 2.0;
        label(canvas, self.words, Rect::new(x, area.y, wide + 2.0, area.h), style, ink);
        if tail > 0.0 {
            label(canvas, self.key, Rect::new(x + wide + 9.0, area.y, tail, area.h), small(view), soft);
        }
    }
}

/// Lays buttons out side by side from the left. Narrow areas get narrower buttons.
pub fn row_of(canvas: &mut Canvas, view: &View, area: Rect, buttons: &[&Button]) -> Vec<Rect> {
    const APART: f32 = 8.0;
    let mut wide: Vec<f32> = Vec::new();
    for (side, with_key) in [(13.0, true), (13.0, false), (9.0, false)] {
        wide = buttons.iter().map(|button| button.width(canvas, view, side, with_key)).collect();
        if wide.iter().sum::<f32>() + APART * (wide.len().max(1) - 1) as f32 <= area.w {
            break;
        }
    }
    let mut x = area.x;
    let place = |wide: f32| {
        let button = Rect::new(x, area.bottom() - BUTTON_HEIGHT, wide.min(area.right() - x).max(0.0), BUTTON_HEIGHT);
        x += wide + APART;
        button
    };
    wide.into_iter().map(place).collect()
}

/// A short text in which the digits stand alone, because beside Korean letters they lose their equal widths.
pub fn digits(canvas: &mut Canvas, words: &str, area: Rect, style: Style, ink: Color) {
    let mut left = 0.0;
    let mut rest = words;
    while let Some(first) = rest.chars().next() {
        let same = |letter: char| letter.is_ascii_digit() == first.is_ascii_digit() || letter == ':';
        let (run, after) = rest.split_at(rest.find(|letter| !same(letter)).unwrap_or(rest.len()));
        let shown = run.trim_end();
        left += label(canvas, shown, Rect::new(area.x + left, area.y, area.w - left, area.h), style, ink);
        left += canvas.advance(' ', style) * (run.len() - shown.len()) as f32;
        rest = after;
    }
}

/// The words of an empty list.
pub fn nothing(canvas: &mut Canvas, view: &View, area: Rect, words: &str, hint: &str) {
    let line = Rect::new(area.x + 10.0, area.y, area.w - 20.0, 31.0);
    canvas.text(words, line, parts::strong(), view.desk.ink);
    canvas.paragraph(hint, Rect { y: line.bottom() - 2.0, h: 80.0, ..line }, fact(view), view.desk.ink_soft);
}
