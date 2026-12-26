//! Where everything of 풍경 소리 lies. The sounds stay on the same things of the picture on every screen, and keep
//! clear of the bar, the panel, the edges and each other.

use super::layout::panel::{HIGH, MARGIN, WIDE};
use super::layout::rings::NAME;
use super::layout::title::{BELOW, BESIDE, LEFT};
use super::layout::view::{CLEAR, DESIGN, SIZES};
use crate::panel::Room;
use crate::scenery::{Place, Scene};
use tsuta_ui::geometry::{Point, Rect};

/// The window on the monitor, from the outer edge of the bar to the other end of the screen.
pub fn window(room: &Room) -> Rect {
    let (screen, bar) = (room.screen, room.bar);
    if room.at_bottom {
        Rect::new(screen.x, room.work.y, screen.w, bar.bottom() - room.work.y)
    } else {
        Rect::new(screen.x, bar.y, screen.w, screen.bottom() - bar.y)
    }
}

/// Places within the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    pub whole: Rect,
    pub bar: Rect,
    /// Without the bar.
    pub free: Rect,
    pub pane: Rect,
    /// Rings and the title grow a little with the screen.
    pub size: f32,
    pub spots: Vec<Point>,
}

impl Map {
    pub fn new(room: &Room, area: Rect, scene: Scene) -> Map {
        let window = window(room);
        let bar = room.bar.moved(-window.x, -window.y);
        let free = if room.at_bottom {
            Rect::new(0.0, 0.0, area.w, bar.y)
        } else {
            Rect::new(0.0, bar.bottom(), area.w, area.h - bar.bottom())
        };
        let width = WIDE.min(area.w - 2.0 * CLEAR);
        let right = MARGIN.min((area.w - width) / 2.0);
        let pane = Rect::new(free.right() - right - width, free.bottom() - MARGIN - HIGH, width, HIGH);
        // The picture fills the window and is cut at the sides that are too long.
        let grow = (area.w / DESIGN.0).max(area.h / DESIGN.1);
        let mut map = Map { whole: area, bar, free, pane, size: grow.clamp(SIZES.0, SIZES.1), spots: Vec::new() };
        let (left, top) = ((DESIGN.0 * grow - area.w) / 2.0, (DESIGN.1 * grow - area.h) / 2.0);
        let places = scene.places();
        map.spots = places.iter().map(|place| Point { x: place.x * grow - left, y: place.y * grow - top }).collect();
        map.make_room(&places);
        map
    }

    /// Moves sounds that would be cut off or covered.
    fn make_room(&mut self, places: &[Place]) {
        const ROUNDS: usize = 24;
        for _ in 0..ROUNDS {
            for (index, place) in places.iter().enumerate() {
                self.spots[index] = self.kept_clear(self.spots[index], self.most(place));
            }
            let mut moved = false;
            for one in 0..places.len() {
                for other in 0..one {
                    let apart = self.most(&places[one]) + self.most(&places[other]) + CLEAR;
                    let (a, b) = (self.spots[one], self.spots[other]);
                    let (x, y) = (a.x - b.x, a.y - b.y);
                    let distance = x.hypot(y);
                    if distance < apart {
                        moved = true;
                        let (x, y) = if distance < 1.0 { (0.0, 1.0) } else { (x / distance, y / distance) };
                        let half = (apart - distance) / 2.0 + 0.5;
                        self.spots[one] = Point { x: a.x + x * half, y: a.y + y * half };
                        self.spots[other] = Point { x: b.x - x * half, y: b.y - y * half };
                    }
                }
            }
            if !moved {
                return;
            }
        }
    }

    fn kept_clear(&self, at: Point, most: f32) -> Point {
        let (free, side) = (self.free, most + CLEAR);
        let below = side + NAME / 2.0;
        let x = at.x.min(free.right() - side).max(side);
        let y = at.y.min(free.bottom() - below).max(free.y + side);
        let ring = Rect::new(x - side, y - side, side * 2.0, side + below);
        if ring.overlap(self.pane).is_empty() {
            return Point { x, y };
        }
        // The shorter way out, unless there is no room above.
        let (up, left) = (self.pane.y - below, self.pane.x - side);
        if (y - up < x - left || left < side) && up >= free.y + side { Point { x, y: up } } else { Point { x: left, y } }
    }

    /// Radius of the ring at full volume.
    pub fn most(&self, place: &Place) -> f32 {
        place.most * self.size
    }

    pub fn radius(&self, place: &Place, volume: u8) -> f32 {
        place.radius(volume) * self.size
    }

    pub fn volume(&self, place: &Place, radius: f32) -> u8 {
        place.volume_at(radius / self.size)
    }

    /// How many times its radius a ring may grow before it meets the bar or the end of the screen.
    pub fn reach(&self, index: usize, radius: f32) -> f32 {
        let y = self.spots[index].y;
        ((y - self.free.y - 2.0).min(self.free.bottom() - 4.0 - y) / radius).max(1.0)
    }

    /// Left end of the title and lower end of the line below it, and the width it can have.
    pub fn title(&self, places: &[Place]) -> (Point, f32) {
        let at = Point { x: LEFT * self.size.min(1.0), y: self.free.bottom() - BELOW * self.size.min(1.0) };
        (at, (self.end_beside(places, at, 120.0 * self.size) - BESIDE - at.x).max(160.0))
    }

    /// The width for a line of this height below the title.
    pub fn line_width(&self, places: &[Place], height: f32) -> f32 {
        let (at, _) = self.title(places);
        (self.end_beside(places, at, height) - 24.0 - at.x).max(160.0)
    }

    /// Where the first ring begins to the right of this place, or the pane.
    fn end_beside(&self, places: &[Place], at: Point, height: f32) -> f32 {
        let sounds = places.iter().zip(&self.spots).filter_map(|(place, spot)| {
            let most = self.most(place);
            let beside = spot.y + most + NAME / 2.0 > at.y - height && spot.x > at.x + most;
            beside.then_some(spot.x - most)
        });
        sounds.fold(self.pane.x, f32::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_ui::desk::BAR_HEIGHT;

    fn room(width: f32, height: f32, at_bottom: bool) -> Room {
        let screen = Rect::new(0.0, 0.0, width, height);
        let bar = Rect::new(0.0, if at_bottom { height - BAR_HEIGHT } else { 0.0 }, width, BAR_HEIGHT);
        Room { screen, work: screen, bar, at_bottom, ..Room::default() }
    }

    fn map(room: &Room, scene: Scene) -> Map {
        let window = window(room);
        Map::new(room, Rect::new(0.0, 0.0, window.w, window.h), scene)
    }

    #[test]
    fn on_the_screen_of_the_pictures_nothing_is_moved() {
        for scene in Scene::ALL {
            let map = map(&room(1600.0, 900.0, false), scene);
            assert_eq!((map.pane.right(), map.pane.bottom()), (1600.0 - MARGIN, 900.0 - MARGIN));
            for (place, spot) in scene.places().iter().zip(&map.spots) {
                assert_eq!((place.x, place.y), (spot.x, spot.y), "{scene:?}");
            }
        }
    }

    #[test]
    fn sounds_stay_clear_on_every_screen() {
        let sizes = [(1280.0, 720.0), (1366.0, 768.0), (1707.0, 1067.0), (2560.0, 1080.0), (3840.0, 2160.0), (1080.0, 1920.0)];
        for (width, height) in sizes {
            for (scene, at_bottom) in Scene::ALL.into_iter().flat_map(|scene| [(scene, false), (scene, true)]) {
                let map = map(&room(width, height, at_bottom), scene);
                let places = scene.places();
                for (index, (place, spot)) in places.iter().zip(&map.spots).enumerate() {
                    let most = map.most(place);
                    let ring = Rect::new(spot.x - most, spot.y - most, most * 2.0, most * 2.0 + NAME / 2.0);
                    let inside = ring.x >= 0.0 && ring.right() <= width && ring.y >= map.free.y;
                    assert!(inside && ring.bottom() <= map.free.bottom(), "{scene:?} {width} {spot:?}");
                    assert!(ring.overlap(map.pane).is_empty(), "{scene:?} {width} {spot:?}");
                    for (other, at) in places.iter().zip(&map.spots).skip(index + 1) {
                        let apart = (spot.x - at.x).hypot(spot.y - at.y);
                        assert!(apart >= most + map.most(other), "{scene:?} {width} {spot:?} {at:?}");
                    }
                }
            }
        }
    }
}
