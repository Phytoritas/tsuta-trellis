//! Small parts several panels are made of.

use crate::panel::View;
use std::time::Duration;
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::desk::PANE_RADIUS;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::layers::{self, Motion, Stage};
use tsuta_ui::motion::Curve;
use tsuta_ui::text_field::TextField;

/// Room around a floating pane for its shadow, which falls downwards. Use [around] and [inner] where it is possible.
pub const SHADOW: f32 = 48.0;
const SHADOW_ABOVE: f32 = 24.0;
const SHADOW_BELOW: f32 = 72.0;

/// The usual text of the design at a size.
pub const fn text(size: f32) -> Style {
    Style::new(size, Weight::Regular).tracked(-0.012).tabular()
}

pub const fn bold(size: f32) -> Style {
    Style::new(size, Weight::Semibold).tracked(-0.012).tabular()
}

/// The texts of the screens. Bright letters on a dark ground look bolder than they are, so they are set lighter.
pub fn body(dark: bool) -> Style {
    plain(13.5, dark)
}

pub const fn strong() -> Style {
    Style::new(13.5, Weight::Bold).tabular()
}

/// Facts beside a name, and the smallest text.
pub fn fact(dark: bool) -> Style {
    plain(12.5, dark)
}

pub fn small(dark: bool) -> Style {
    plain(12.0, dark)
}

/// Text of any size in the usual strength.
pub fn plain(size: f32, dark: bool) -> Style {
    Style::new(size, if dark { Weight::Regular } else { Weight::Medium }).tabular()
}

/// The pane of a window made with [around]. Goes with [pane_backdrop].
pub fn floating(canvas: &mut Canvas, view: &View) {
    canvas.pane(inner(view.area), view.desk, view.state.ground);
}

/// The same with a rail at the left.
pub fn floating_with_rail(canvas: &mut Canvas, rail: f32, view: &View) {
    canvas.pane_with_rail(inner(view.area), Some(rail), view.desk, view.state.ground);
}

/// The window for a pane, with room for its shadow.
pub fn around(pane: Rect) -> Rect {
    Rect::new(pane.x - SHADOW, pane.y - SHADOW_ABOVE, pane.w + SHADOW * 2.0, pane.h + SHADOW_ABOVE + SHADOW_BELOW)
}

/// The pane within a window made with [around].
pub fn inner(area: Rect) -> Rect {
    let height = area.h - SHADOW_ABOVE - SHADOW_BELOW;
    Rect::new(area.x + SHADOW, area.y + SHADOW_ABOVE, area.w - SHADOW * 2.0, height)
}

/// A floating screen comes down a little while it appears. Also turns one around that was going.
pub fn appear(stage: &Stage) {
    if stage.all.opacity(layers::now()) < 0.001 {
        stage.all.move_to(HIGHER, Motion::AT_ONCE);
    }
    stage.all.move_to(Point::default(), Motion::new(180, Curve::SETTLE));
    stage.all.fade_to(1.0, Motion::new(180, Curve::SETTLE));
}

/// The way back, with the time it takes for [crate::panel::Panel::closing].
pub fn vanish(stage: &Stage) -> Duration {
    stage.all.move_to(HIGHER, Motion::new(130, Curve::LEAVE));
    stage.all.fade_to(0.0, Motion::new(130, Curve::LEAVE));
    Duration::from_millis(130)
}

const HIGHER: Point = Point { x: 0.0, y: -10.0 };

pub fn pane_backdrop(view: &View) -> crate::panel::Backdrop {
    crate::panel::Backdrop::Rounds(vec![(inner(view.area), PANE_RADIUS)])
}

/// Draws a text field with selection, unfinished syllable and caret. The hint stands in an empty one. Tells the
/// field where its letters are, which the host needs for pointer and input method.
pub fn edit(canvas: &mut Canvas, field: &mut TextField, area: Rect, style: Style, hint: &str, view: &View) {
    let desk = view.desk;
    field.area = area;
    field.stops = canvas.stops_of(field.text(), style);
    field.follow_caret();
    let left = area.x - field.scroll;
    let line = Rect::new(area.x, area.center().y - style.size * 0.68, area.w, style.size * 1.36);
    let (selection, composing, caret) = (field.selection(), field.composing(), field.caret_x());
    let (from, to) = (field.x_of(selection.start), field.x_of(selection.end));
    let under = composing.map(|range| (field.x_of(range.start), field.x_of(range.end)));
    let words = field.text().to_owned();
    canvas.clipped(area.inset(-1.0, 0.0), |canvas| {
        if to > from {
            canvas.round(Rect::new(left + from, line.y, to - from, line.h), 3.0, desk.band);
        }
        if words.is_empty() {
            canvas.text(hint, area, style, desk.ink_faint);
        }
        let length = canvas.width(&words, style) + 4.0;
        canvas.text(&words, Rect::new(left, area.y, length, area.h), style, desk.ink);
        let thin = 1.0f32.max(1.0 / canvas.scale());
        if let Some((from, to)) = under {
            canvas.fill(Rect::new(left + from, line.bottom() - thin, to - from, thin), desk.accent);
        }
        let width = (style.size / 12.0).clamp(1.2, 3.0);
        canvas.round(Rect::new(canvas.snap(left + caret), line.y, width, line.h), 1.0, desk.accent);
    });
}

/// A line icon in the strength of the design, which counts it on a grid of 24.
pub fn sign(canvas: &mut Canvas, icon: Icon, area: Rect, color: Color) {
    let strength = if icon == Icon::Pause { 3.0 } else { 1.7 };
    canvas.icon(icon, area, strength * area.w / 24.0, color);
}

/// A row or button that is under the pointer or pressed.
pub fn touch(canvas: &Canvas, area: Rect, radius: f32, hovered: bool, pressed: bool, view: &View) {
    let ground: Option<Color> = match (hovered, pressed) {
        (_, true) => Some(view.desk.fill_strong),
        (true, false) => Some(view.desk.fill),
        _ => None,
    };
    if let Some(ground) = ground {
        canvas.round(area, radius, ground);
    }
}

// The field indexes UTF-8 byte boundaries. The dots have different lengths,
// so use the original character offsets with the painted advances.
pub(crate) fn credential(c: &mut Canvas, field: &mut TextField, r: Rect, hint: &str, show: bool, focused: bool, v: &View) {
    let style = body(v.desk.theme.dark);
    let text = if show { field.text().to_owned() } else { "•".repeat(field.text().chars().count()) };
    field.area = r;
    let mut stops = c.stops_of(&text, style);
    for ((offset, _), (i, ch)) in stops.iter_mut().skip(1).zip(field.text().char_indices()) {
        *offset = i + ch.len_utf8();
    }
    field.stops = stops;
    field.follow_caret();
    let left = r.x - field.scroll;
    c.clipped(r, |c| {
        if focused {
            let range = field.selection();
            let from = field.x_of(range.start);
            let width = field.x_of(range.end) - from;
            if width > 0. {
                c.round(Rect::new(left + from, r.y + 5., width, r.h - 10.), 3., v.desk.band);
            }
            c.fill(Rect::new(left + field.caret_x(), r.y + 6., 1.3, r.h - 12.), v.desk.accent);
        }
        if text.is_empty() {
            c.text(hint, r, style, v.desk.ink_faint);
        } else {
            let width = c.width(&text, style) + 4.;
            c.text(&text, Rect { x: left, w: width, ..r }, style, v.desk.ink);
        }
    });
}
