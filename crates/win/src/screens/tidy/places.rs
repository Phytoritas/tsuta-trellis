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
    pub fn start(&mut self, view: &View) {
        let tidy = &view.state.tidying;
        let start = tidy.start.unwrap_or(view.room.monitor);
        self.selected = tidy.monitors.iter().find(|one| one.handle == start).map(|one| one.name.clone());
        self.all = false;
        self.read(view);
    }

    /// Keep the order of use within each monitor. The first window of each group is its main one.
    pub fn read(&mut self, view: &View) -> bool {
        let state = view.state;
        let tidy = &state.tidying;
        let monitors = &tidy.monitors;
        let changed = self.monitors != *monitors;
        if changed {
            self.monitors.clone_from(monitors);
        }
        self.all &= monitors.len() > 1;
        let selected = monitors
            .iter()
            .find(|one| Some(&one.name) == self.selected.as_ref())
            .or_else(|| monitors.iter().find(|one| one.handle == view.room.monitor))
            .or(monitors.first());
        self.selected = selected.map(|one| one.name.clone());
        let mut groups = Vec::new();
        let mut windows = Vec::new();
        let mut pinned = Vec::new();
        let mut held = Vec::new();
        let mut take = |screen: Option<isize>| {
            let here = |window: &&WindowId| state.screen_of(**window).is_some_and(|id| screen.is_none_or(|one| id == one));
            let moves = |window: &&WindowId| here(window) && !tidy.on_top.contains(window);
            windows.extend(tidy.windows.iter().filter(moves).copied());
            held.extend(tidy.held.iter().filter(moves).copied());
            pinned.extend(tidy.on_top.iter().filter(here).copied());
            windows.len()
        };
        if monitors.is_empty() {
            take(None);
        } else {
            let mut from = 0;
            for one in monitors.iter().filter(|one| self.all || Some(*one) == selected) {
                let end = take(Some(one.handle));
                groups.push((one.clone(), from..end));
                from = end;
            }
        }
        let differs = changed || (&windows, &pinned, &held, &groups) != (&self.windows, &self.pinned, &self.held, &self.groups);
        (self.windows, self.pinned, self.held, self.groups) = (windows, pinned, held, groups);
        differs
    }

    pub fn used_layout(&self, state: &State) -> Option<tsuta_shell::tidy::Layout> {
        if self.groups.is_empty() {
            return state.tidying.layout;
        }
        let mut used = self
            .groups
            .iter()
            .filter(|(_, range)| !range.is_empty())
            .map(|(one, _)| state.tidying.layouts.get(&one.name).copied());
        let first = used.next()?;
        used.all(|layout| layout == first).then_some(first).flatten()
    }

    /// The work area of the preview in screen pixels and in units of the board's monitor.
    pub fn reckon(&mut self, view: &View) {
        if let Some((first, _)) = self.groups.first() {
            let own = self.monitors.iter().find(|one| one.handle == view.room.monitor).unwrap_or(first);
            let work = self.groups.iter().fold(first.work, |area, (one, _)| Pixels {
                left: area.left.min(one.work.left),
                top: area.top.min(one.work.top),
                right: area.right.max(one.work.right),
                bottom: area.bottom.max(one.work.bottom),
            });
            (self.work, self.dpi, self.origin) = (work, first.dpi, (work.left, work.top));
            let part = |length: i32| length as f32 / view.scale;
            let (x, y) = (work.left - own.area.left, work.top - own.area.top);
            self.area = Some(Rect::new(part(x), part(y), part(work.width()), part(work.height())));
        } else {
            let work = if view.window.0 == 0 { view.room.free() } else { view.room.work };
            let corner = scaled(view.room.work, view.scale);
            (self.work, self.dpi) = (scaled(work, view.scale), (96.0 * view.scale).round() as u32);
            (self.origin, self.area) = ((corner.left, corner.top), None);
        }
        let sizes: Vec<_> =
            self.windows.iter().map(|id| self.known(*id).map(|known| known.smallest).unwrap_or_default()).collect();
        self.frames = LAYOUTS.map(|layout| {
            let frames =
                |area, dpi, sizes: &[Smallest]| frames_with(layout, area, pixels(GAP, dpi), self.main.0, self.main.1, sizes);
            if self.groups.is_empty() {
                return frames(self.work, self.dpi, &sizes);
            }
            self.groups.iter().flat_map(|(one, range)| frames(one.work, one.dpi, &sizes[range.clone()])).collect()
        });
    }

    pub fn tall(&self) -> bool {
        !self.all && self.work.height() > self.work.width()
    }

    pub fn swaps(&self) -> bool {
        if self.groups.is_empty() { self.windows.len() > 1 } else { self.groups.iter().any(|(_, range)| range.len() > 1) }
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
        if self.all {
            return None;
        }
        let frames = &self.frames[WIDE];
        let (main, other) = (frames.first()?, frames.get(1)?);
        if self.tall() {
            let (top, bottom) = if self.main.0 { (other.bottom, main.top) } else { (main.bottom, other.top) };
            if top > bottom {
                return None;
            }
            let small = shrunk(self.work, Pixels { top, bottom, ..self.work }, plan.small());
            return Some(Rect::new(small.x, small.center().y - 5.0, small.w, 10.0));
        }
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
