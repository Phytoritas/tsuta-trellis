//! The wavy lower edge of a sheet that unfolds from the bar. It is the pocket of the folders, drawn across the screen.

use crate::geometry::Point;
use crate::motion::Curve;

/// Places along the edge for a screen of 1600, from the right to the left. The first and every third one lie on the
/// edge, the others pull it.
const ACROSS: [f32; 10] = [1600.0, 1360.0, 1240.0, 980.0, 700.0, 620.0, 360.0, 200.0, 90.0, 0.0];
/// How far down they lie, as a part of the way from the bar to the lowest place.
const DOWN: [f32; 10] = [0.881, 0.812, 1.0, 1.0, 1.0, 0.858, 0.858, 0.858, 0.912, 0.962];
/// The handle sits where the edge is lowest.
const HANDLE: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    pub width: f32,
    /// The bar the sheet hangs from.
    pub bar: f32,
    /// The lowest place of the edge when it is open.
    pub lowest: f32,
}

impl Wave {
    /// The edge, open from 0 to 1. While it moves it also sways by so many units.
    pub fn edge(&self, open: f32, sway: f32) -> [Point; 10] {
        std::array::from_fn(|index| Point {
            x: ACROSS[index] * self.width / 1600.0,
            y: self.bar + DOWN[index] * (self.lowest - self.bar) * open + sway * (index as f32 * 1.05 + 0.6).sin(),
        })
    }

    /// Where the middle of the handle belongs.
    pub fn handle(&self, open: f32, sway: f32) -> Point {
        self.edge(open, sway)[HANDLE]
    }

    /// The height of the edge at a place, for contents that must stay above it.
    pub fn height_at(&self, x: f32, open: f32) -> f32 {
        let edge = self.edge(open, 0.0);
        let piece = (0..3).find(|piece| x >= edge[piece * 3 + 3].x).unwrap_or(2) * 3;
        let at = |part: f32, pick: fn(Point) -> f32| {
            let [a, b, c, d] = std::array::from_fn(|index| pick(edge[piece + index]));
            let rest = 1.0 - part;
            a * rest.powi(3) + 3.0 * b * rest * rest * part + 3.0 * c * rest * part * part + d * part.powi(3)
        };
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if at(middle, |point| point.x) > x { low = middle } else { high = middle }
        }
        at(low, |point| point.y)
    }
}

/// Where a sheet is on its way, for a time from 0 to 1. Gives how far it is open and how much the edge sways.
pub fn unfolding(opens: bool, time: f32) -> (f32, f32) {
    let time = time.clamp(0.0, 1.0);
    let rest = 1.0 - time;
    if opens {
        (1.0 - rest.powf(3.6), (time * std::f32::consts::PI * 2.4).sin() * 22.0 * rest * rest)
    } else {
        (1.0 - Curve::LEAVE.at(time), (time * std::f32::consts::PI).sin() * 12.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAVE: Wave = Wave { width: 1600.0, bar: 44.0, lowest: 566.0 };

    #[test]
    fn the_edge_is_the_approved_one() {
        let expected = [504.0, 468.0, 566.0, 566.0, 566.0, 492.0, 492.0, 492.0, 520.0, 546.0];
        for (point, y) in WAVE.edge(1.0, 0.0).iter().zip(expected) {
            assert!((point.y - y).abs() < 0.6, "{} {y}", point.y);
        }
        assert!(WAVE.edge(0.0, 0.0).iter().all(|point| point.y == 44.0));
    }

    #[test]
    fn heights_lie_on_the_edge() {
        for point in WAVE.edge(1.0, 0.0).iter().step_by(3) {
            assert!((WAVE.height_at(point.x, 1.0) - point.y).abs() < 0.1);
        }
        let between = WAVE.height_at(500.0, 1.0);
        assert!(between > 492.0 && between < 566.0, "{between}");
    }

    #[test]
    fn a_sheet_comes_to_rest() {
        for opens in [true, false] {
            let ((first, _), (last, sway)) = (unfolding(opens, 0.0), unfolding(opens, 1.0));
            assert!((first - f32::from(!opens)).abs() < 0.001 && (last - f32::from(opens)).abs() < 0.001);
            assert!(sway.abs() < 0.001);
        }
    }
}
