//! Which windows the board is about, and where every layout would put them.

use super::facts::Known;
use super::plan::Plan;
use super::small::{self, Mini, shrunk};
use super::{GAP, LAYOUTS, MIDDLE, Tidy, WIDE};
use crate::panel::View;
use crate::state::State;
use tsuta_shell::tidy::{Smallest, WIDE_SHARE, frames_with};
use tsuta_shell::{Rect as Pixels, WindowId, pixels};
use tsuta_ui::geometry::Rect;

fn scaled(area: Rect, scale: f32) -> Pixels {
    let pixel = |length: f32| (length * scale).round() as i32;
    Pixels { left: pixel(area.x), top: pixel(area.y), right: pixel(area.right()), bottom: pixel(area.bottom()) }
}

impl Tidy {
    /// Takes the windows over from the state. Returns whether they are other ones.
    pub fn read(&mut self, state: &State) -> bool {
        let tidying = &state.tidying;
        let is_there = |window: &&WindowId| {
            let open = state.apps.iter().flat_map(|app| &app.windows).find(|open| open.id == **window);
            open.is_some_and(|open| !open.minimized)
        };
        let pinned: Vec<WindowId> = tidying.on_top.iter().filter(is_there).copied().collect();
        let moves = |window: &&WindowId| is_there(window) && !pinned.contains(window);
        let windows: Vec<WindowId> = tidying.windows.iter().filter(moves).copied().collect();
        let held: Vec<WindowId> = tidying.held.iter().filter(moves).copied().collect();
        let differs = (&windows, &pinned, &held) != (&self.windows, &self.pinned, &self.held);
        (self.windows, self.pinned, self.held) = (windows, pinned, held);
        differs
    }

    /// The monitor the windows are on.
    pub fn monitor(&self, view: &View) -> isize {
        let first = self.windows.first().or(self.held.first()).or(self.pinned.first());
        let open = first.and_then(|first| {
            view.state.apps.iter().flat_map(|app| &app.windows).find(|open| open.id == *first).map(|open| open.monitor)
        });
        open.unwrap_or(view.room.monitor)
    }

    /// Works out all places at once. The engine corrects them afterwards, because only it knows how small a window
    /// can get.
    pub fn reckon(&mut self, view: &View) {
        let monitors = &self.facts.monitors;
        let monitor = self.monitor(view);
        let at = |handle| monitors.iter().position(|one| one.handle == handle);
        if let (Some(place), Some(own)) = (at(monitor), at(view.room.monitor)) {
            let (target, own) = (&monitors[place], &monitors[own]);
            (self.work, self.dpi, self.origin) = (target.work, target.dpi, (target.work.left, target.work.top));
            let part = |length: i32| length as f32 / view.scale;
            let (x, y) = (target.work.left - own.area.left, target.work.top - own.area.top);
            self.area = Some(Rect::new(part(x), part(y), part(target.work.width()), part(target.work.height())));
            self.other_monitor = (monitor != view.room.monitor).then_some(place + 1);
        } else {
            // Pictures have no window and no monitor. Their windows stand below the bar.
            let work = if view.window.0 == 0 { view.room.free() } else { view.room.work };
            let corner = scaled(view.room.work, view.scale);
            (self.work, self.dpi) = (scaled(work, view.scale), (96.0 * view.scale).round() as u32);
            (self.origin, self.area, self.other_monitor) = ((corner.left, corner.top), None, None);
        }
        let smallest = vec![Smallest::default(); self.windows.len()];
        let gap = pixels(GAP, self.dpi);
        self.frames = LAYOUTS.map(|layout| frames_with(layout, self.work, gap, self.main.0, self.main.1, &smallest));
    }

    pub fn known(&self, window: WindowId) -> Option<&Known> {
        self.facts.windows.iter().find(|known| known.window == window)
    }

    /// Where the windows will really stand. One that cannot change its size stands in the middle of its frame.
    pub fn places(&self, layout: usize) -> Vec<(WindowId, Pixels)> {
        let place = |(window, frame): (&WindowId, &Pixels)| match self.known(*window) {
            Some(known) if known.fixed => {
                let (width, height) = (known.place.width(), known.place.height());
                let left = frame.left + (frame.width() - width) / 2;
                (*window, Pixels::new(left, frame.top + (frame.height() - height) / 2, width, height))
            }
            _ => (*window, *frame),
        };
        self.windows.iter().zip(&self.frames[layout]).map(place).collect()
    }

    /// The windows that stay, behind all others.
    pub fn staying(&self) -> impl Iterator<Item = (WindowId, Pixels)> {
        self.held.iter().filter_map(|window| self.known(*window)).map(|known| (known.window, known.place))
    }

    /// The place of a window on top. Before it is known, it is one at the lower end of the main window.
    fn pin_place(&self, window: WindowId, layout: usize) -> Pixels {
        if let Some(known) = self.known(window) {
            return known.place;
        }
        let main = self.frames[layout].first().copied().unwrap_or(self.work);
        let part = if main.width() * 5 < self.work.width() * 2 { 0.1275 } else { 0.1875 };
        let width = (self.work.width() as f32 * part) as i32;
        let out = self.work.width() * if layout == MIDDLE { -26 } else { 38 } / 1600;
        let bottom = main.bottom + self.work.height() * 26 / 856;
        Pixels::new(main.right + out - width, bottom - width * 2 / 3, width, width * 2 / 3).kept_in(&self.work)
    }

    /// The windows of a small picture, within its entry.
    pub fn minis(&self, layout: usize, plan: &Plan) -> Vec<Mini> {
        let into = plan.small();
        let small = |place: Pixels| shrunk(self.work, place.shared(&self.work), into);
        let places: Vec<_> =
            self.places(layout).into_iter().chain(self.staying()).map(|(window, place)| (window, small(place))).collect();
        let pinned: Vec<_> = self.pinned.iter().map(|window| (*window, small(self.pin_place(*window, layout)))).collect();
        small::stacked(&places, &pinned).into_iter().filter(|mini| mini.area.w > 1.0 && mini.area.h > 1.0).collect()
    }

    /// The border between the main window and the others in the small picture of the wide layout, within its entry.
    pub fn border(&self, plan: &Plan) -> Option<Rect> {
        let frames = &self.frames[WIDE];
        let (main, other) = (frames.first()?, frames.get(1)?);
        let between = if self.main.0 { (other.right, main.left) } else { (main.right, other.left) };
        if between.0 > between.1 {
            return None;
        }
        let small = shrunk(self.work, Pixels { left: between.0, right: between.1, ..self.work }, plan.small());
        Some(Rect::new(small.center().x - 5.0, small.y, 10.0, small.h))
    }

    pub fn share(&self) -> f32 {
        self.main.1.unwrap_or(WIDE_SHARE)
    }

    /// Whether the windows stand as this layout would put them. Terminals and others that only take certain sizes
    /// come close to it.
    pub fn stands(&self, layout: usize) -> bool {
        let near = pixels(36, self.dpi);
        let places = self.places(layout);
        let fits = |(window, place): &(WindowId, Pixels)| {
            self.known(*window).is_some_and(|known| {
                let sides = |area: Pixels| [area.left, area.top, area.right, area.bottom];
                sides(known.place).iter().zip(sides(*place)).all(|(one, other)| (one - other).abs() <= near)
            })
        };
        !places.is_empty() && places.iter().all(fits)
    }

    /// The window the first switch is for.
    pub fn pin_target(&self) -> Option<WindowId> {
        self.pinned.first().or(self.windows.first()).copied()
    }

    /// The entry with the button for taking back.
    pub fn undo_entry(&self) -> Option<usize> {
        let used = || LAYOUTS.iter().position(|layout| Some(*layout) == self.used);
        (self.undo > 0).then(|| self.chosen.or_else(used)).flatten()
    }
}
