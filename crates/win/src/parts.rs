//! Small parts several panels are made of.

use crate::panel::View;
use tsuta_ui::canvas::{Canvas, Style, Weight};
use tsuta_ui::desk::PANE_RADIUS;
use tsuta_ui::geometry::{Color, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::text_field::TextField;

/// Room around a small floating pane for its shadow.
pub const SHADOW: f32 = 44.0;

/// The usual text of the design at a size.
pub const fn text(size: f32) -> Style {
    Style::new(size, Weight::Regular).tracked(-0.012).tabular()
}

pub const fn bold(size: f32) -> Style {
    Style::new(size, Weight::Semibold).tracked(-0.012).tabular()
}

/// The pane of a window that is larger by [SHADOW] on every side. Goes with [crate::panel::Backdrop::Rounds] of
/// [inner].
pub fn floating(canvas: &mut Canvas, view: &View) {
    canvas.pane(inner(view.area), view.desk, view.state.ground);
}

/// The pane within the window of [floating].
pub fn inner(area: Rect) -> Rect {
    area.inset(SHADOW, SHADOW)
}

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
