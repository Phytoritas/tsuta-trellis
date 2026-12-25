//! The small pictures of the screen, with the windows where a layout would put them. The program paints the desktop
//! and a pane with the icon of the program, and Windows lays its living picture of the window over that.

use super::layout::*;
use crate::parts;
use crate::state::{App, State};
use crate::words;
use std::sync::Arc;
use trellis_files::api::Picture;
use tsuta_shell::windows::Thumbnail;
use tsuta_shell::{Rect as Pixels, WindowId};
use tsuta_ui::canvas::Canvas;
use tsuta_ui::emblems::{Emblem, Tone};
use tsuta_ui::geometry::{Color, Rect};
use tsuta_ui::icons::Icon;
use tsuta_ui::theme::Desk;

/// So much wider than high can the screen become to fill the picture, as in the drawing.
const WIDER: f32 = 1.26;

/// A window in a small picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mini {
    pub window: WindowId,
    pub area: Rect,
    /// The part no other window lies on.
    pub free: Rect,
    /// Stays on top of all others.
    pub pinned: bool,
}

/// From the screen to a small picture of it.
pub fn shrunk(work: Pixels, place: Pixels, into: Rect) -> Rect {
    let (w, h) = (work.width().max(1) as f32, work.height().max(1) as f32);
    let room = into.inset(EDGE.0, EDGE.1);
    let down = (room.w / w).min(room.h / h);
    let across = (room.w / w).min(down * WIDER);
    let screen = room.centered(w * across, h * down);
    Rect::new(
        screen.x + (place.left - work.left) as f32 * across,
        screen.y + (place.top - work.top) as f32 * down,
        place.width() as f32 * across,
        place.height() as f32 * down,
    )
}

/// The windows from the lowest to the topmost one. Those that lie completely behind another one are left out. The
/// places come with the main window first, and the pinned ones lie above all of them.
pub fn stacked(places: &[(WindowId, Rect)], pinned: &[(WindowId, Rect)]) -> Vec<Mini> {
    let mini = |pinned| move |&(window, area): &(WindowId, Rect)| Mini { window, area, free: area, pinned };
    let mut minis: Vec<Mini> = Vec::new();
    for new in pinned.iter().map(mini(true)).chain(places.iter().map(mini(false))) {
        let covers = |above: &Mini| {
            let shared = above.area.overlap(new.area);
            shared.w >= new.area.w - 0.1 && shared.h >= new.area.h - 0.1
        };
        if minis.iter().any(covers) {
            continue;
        }
        let free = minis.iter().fold(new.area, |free, above| beside(free, above.area.inset(-MINI_RIM, -MINI_RIM)));
        minis.push(Mini { free, ..new });
    }
    minis.reverse();
    minis
}

/// What is left of an area when another one covers a whole side of it. Otherwise it stays as it is.
fn beside(area: Rect, above: Rect) -> Rect {
    let shared = above.overlap(area);
    if shared.w <= 0.0 || shared.h <= 0.0 {
        return area;
    }
    let (full_height, full_width) = (shared.h >= area.h - 0.1, shared.w >= area.w - 0.1);
    let (left, right) = (above.x > area.x, above.right() < area.right());
    let (top, bottom) = (above.y > area.y, above.bottom() < area.bottom());
    match (full_height, full_width) {
        (true, false) if left && !right => Rect { w: above.x - area.x, ..area },
        (true, false) if right && !left => Rect { x: above.right(), w: area.right() - above.right(), ..area },
        (false, true) if top && !bottom => Rect { h: above.y - area.y, ..area },
        (false, true) if bottom && !top => Rect { y: above.bottom(), h: area.bottom() - above.bottom(), ..area },
        _ => area,
    }
}

pub fn app_of(state: &State, window: WindowId) -> Option<&App> {
    state.apps.iter().find(|app| app.windows.iter().any(|open| open.id == window))
}

/// A short word for a window. A program that shows a picture is called by what it shows.
pub fn word_for(state: &State, window: WindowId) -> &str {
    const PICTURES: [&str; 8] = [".jpg", ".jpeg", ".png", ".webp", ".heic", ".gif", ".bmp", ".tif"];
    let title = state.title(window).to_lowercase();
    // Programs write their own name behind that of the file.
    let file = title.split(" - ").next().unwrap_or_default().trim_end();
    if PICTURES.iter().any(|end| file.ends_with(end)) {
        return words::either("사진", "Photo");
    }
    let name = app_of(state, window).map(|app| &app.name[..]).filter(|name| !name.is_empty());
    // There is little room, and everybody knows these without their maker.
    let short = |name| ["Microsoft ", "Google "].iter().find_map(|maker| str::strip_prefix(name, maker)).unwrap_or(name);
    name.map(short).unwrap_or_else(|| state.title(window))
}

/// The icon of the program a window belongs to.
pub fn icon(canvas: &mut Canvas, state: &State, window: WindowId, area: Rect, ink: Color) {
    match app_of(state, window) {
        Some(app) if app.is_trellis() => canvas.emblem(Emblem::Folder(Tone::Jade), area, 1.0),
        Some(App { icon: Some(picture), .. }) => canvas.picture(picture, area, 0.0, 1.0),
        _ => parts::sign(canvas, Icon::Program, area, ink),
    }
}

/// The desktop alone.
pub fn paint_desktop(canvas: &mut Canvas, area: Rect, wall: Option<&Arc<Picture>>, desk: &Desk) {
    match wall {
        Some(wall) => canvas.picture(wall, area, SMALL_RADIUS, 1.0),
        None => canvas.round(area, SMALL_RADIUS, desk.band_soft),
    }
    if desk.theme.dark {
        canvas.round(area, SMALL_RADIUS, Color::rgb(0).alpha(if wall.is_some() { 0.38 } else { 0.2 }));
    }
}

pub fn paint_window(canvas: &mut Canvas, state: &State, mini: &Mini, desk: &Desk) {
    let area = mini.area;
    let (rim, color) = match (mini.pinned, desk.theme.dark) {
        (true, _) => (MINI_PINNED, desk.accent),
        (_, true) => (MINI_RIM, desk.edge.alpha(0.6)),
        (_, false) => (MINI_RIM * 0.9, desk.ink.alpha(0.42)),
    };
    // The colours of a large pane would cost much and could not be seen at this size.
    canvas.round(area, MINI_RADIUS, desk.ground);
    canvas.outline(area.inset(-rim, -rim), MINI_RADIUS + rim, rim, color);
    if area.h > 16.0 && area.w > 14.0 {
        canvas.round(Rect::new(area.x + 3.0, area.y + 2.6, (area.w * 0.3).min(14.0), 1.4), 0.7, desk.ink_faint.alpha(0.6));
    }
    let shown = mini.free.overlap(area);
    let side = (shown.w.min(shown.h) * 0.56).min(MINI_ICON);
    if side >= 5.0 {
        icon(canvas, state, mini.window, shown.centered(side, side), desk.ink_soft);
    }
}

struct Shown {
    window: WindowId,
    /// None when Windows gives no picture of this window.
    thumbnail: Option<Thumbnail>,
    area: Pixels,
    free: Pixels,
    /// How large the window was when its picture was placed.
    source: (i32, i32),
}

impl Shown {
    fn new(own: WindowId, window: WindowId) -> Shown {
        let thumbnail = Thumbnail::new(own, window).ok();
        Shown { window, thumbnail, area: Pixels::default(), free: Pixels::default(), source: (0, 0) }
    }

    fn place(&self, opacity: f32) {
        if let Some(thumbnail) = &self.thumbnail {
            let _ = thumbnail.place_part(self.free, part(self.source, self.area, self.free), opacity);
        }
    }
}

/// The living pictures over the small pictures.
#[derive(Default)]
pub struct Live {
    pictures: Vec<Shown>,
    opacity: f32,
}

impl Live {
    pub fn clear(&mut self) {
        self.pictures.clear();
        self.opacity = 0.0;
    }

    pub fn fade_to(&mut self, opacity: f32) {
        if self.opacity != opacity {
            self.opacity = opacity;
            self.pictures.iter().for_each(|picture| picture.place(opacity));
        }
    }

    /// Shows these windows in our own one. The minis count from the corner of the window. The later ones lie above.
    pub fn show(&mut self, own: WindowId, scale: f32, minis: &[Mini]) {
        if !self.pictures.iter().map(|picture| picture.window).eq(minis.iter().map(|mini| mini.window)) {
            self.pictures.clear();
            self.pictures = minis.iter().map(|mini| Shown::new(own, mini.window)).collect();
        }
        let pixel = |length: f32| (length * scale).round() as i32;
        let pixels = |area: Rect| Pixels {
            left: pixel(area.x),
            top: pixel(area.y),
            right: pixel(area.right()),
            bottom: pixel(area.bottom()),
        };
        for (picture, mini) in self.pictures.iter_mut().zip(minis) {
            let (area, free) = (pixels(mini.area), pixels(mini.free));
            let source = picture.thumbnail.as_ref().and_then(|thumbnail| thumbnail.size().ok());
            let source = source.unwrap_or((area.width(), area.height()));
            if (picture.area, picture.free, picture.source) != (area, free, source) {
                (picture.area, picture.free, picture.source) = (area, free, source);
                picture.place(self.opacity);
            }
        }
    }
}

/// Which part of a window is seen. It fills the area without losing its shape, and begins at its left upper corner
/// as if the window had been made smaller.
fn part(window: (i32, i32), area: Pixels, free: Pixels) -> Pixels {
    let (width, height) = (f64::from(window.0.max(1)), f64::from(window.1.max(1)));
    let grow = (f64::from(area.width()) / width).max(f64::from(area.height()) / height).max(1e-6);
    let along = |length: i32| (f64::from(length) / grow).round() as i32;
    Pixels {
        left: along(free.left - area.left),
        top: along(free.top - area.top),
        right: along(free.right - area.left).min(window.0),
        bottom: along(free.bottom - area.top).min(window.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_nearly_keeps_its_shape_in_a_small_picture() {
        let work = Pixels::new(-1920, 100, 1920, 1000);
        let into = Rect::new(7.0, 7.0, 134.0, 70.0);
        let whole = shrunk(work, work, into);
        assert!(whole.w == into.w - EDGE.0 * 2.0 && whole.h == into.h - EDGE.1 * 2.0);
        assert_eq!(whole.center(), into.center());
        let tall = shrunk(Pixels::new(0, 0, 1000, 2000), Pixels::new(0, 1000, 1000, 1000), into);
        assert!((tall.y - into.center().y).abs() < 0.01 && (tall.w - whole.h / 2.0 * WIDER).abs() < 0.01);
    }

    #[test]
    fn hidden_windows_are_left_out_and_covered_ones_are_cut() {
        let at = |id, x, y, w, h| (WindowId(id), Rect::new(x, y, w, h));
        let places = [
            at(1, 40.0, 0.0, 40.0, 60.0),
            at(2, 20.0, 5.0, 40.0, 50.0),
            at(3, 60.0, 5.0, 40.0, 50.0),
            at(4, 20.0, 5.0, 40.0, 50.0),
        ];
        let minis = stacked(&places, &[at(5, 90.0, 40.0, 8.0, 8.0)]);
        let order: Vec<isize> = minis.iter().map(|mini| mini.window.0).collect();
        assert_eq!(order, [3, 2, 1, 5]);
        let near = |one: f32, other: f32| (one - other).abs() < 0.001;
        assert!(minis[1].free.x == 20.0 && near(minis[1].free.w, 20.0 - MINI_RIM));
        assert!(near(minis[0].free.x, 80.0 + MINI_RIM));
        assert_eq!(minis[2].free, minis[2].area);
    }

    #[test]
    fn a_living_picture_is_cut_but_not_stretched() {
        let area = Pixels::new(100, 100, 100, 100);
        assert_eq!(part((2000, 1000), area, area), Pixels::new(0, 0, 1000, 1000));
        assert_eq!(part((1000, 2000), area, Pixels::new(150, 100, 50, 100)), Pixels::new(500, 0, 500, 1000));
    }
}
