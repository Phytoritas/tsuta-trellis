//! Shapes made of straight edges with rounded corners, above all the stem that joins an open entry with what
//! belongs to it.

use crate::geometry::{Point, Rect};

/// A corner of a shape. The radius shrinks where its edges are too short for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub at: Point,
    pub radius: f32,
}

/// Where the edges stop in front of a corner and go on behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub before: Point,
    pub corner: Point,
    pub behind: Point,
}

/// The look of a stem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stem {
    /// Thickness of the part between the ends.
    pub width: f32,
    pub radius: f32,
    /// How far a thin stem widens where it meets an end. The bands between columns need none.
    pub flare: f32,
    /// Where the middle of the part between the ends runs. In the middle of the gap when not given.
    pub lane: Option<f32>,
    /// Leaves upwards or downwards instead of sideways.
    pub upright: bool,
}

impl Stem {
    /// The band between the columns of Trellis.
    pub const BAND: Stem = Stem { width: 9.0, radius: 8.0, flare: 0.0, lane: None, upright: false };
    /// A thin stem from a word or a row to its place.
    pub const THIN: Stem = Stem { width: 10.0, radius: 9.0, flare: 6.0, lane: None, upright: false };

    pub const fn along(self, lane: f32) -> Stem {
        Stem { lane: Some(lane), ..self }
    }

    pub const fn upright(self) -> Stem {
        Stem { upright: true, ..self }
    }
}

/// The way from the end where a stem starts.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Right,
    Left,
    Down,
    Up,
}

impl Way {
    fn towards(from: Rect, to: Rect, upright: bool) -> Way {
        match upright {
            false if to.center().x >= from.center().x => Way::Right,
            false => Way::Left,
            true if to.center().y >= from.center().y => Way::Down,
            true => Way::Up,
        }
    }

    /// Turns a point so that the stem runs to the right. Doing it twice gives the point back.
    fn turned(self, point: Point) -> Point {
        match self {
            Way::Right => point,
            Way::Left => Point { x: -point.x, y: point.y },
            Way::Down => Point { x: point.y, y: point.x },
            Way::Up => Point { x: -point.y, y: -point.x },
        }
    }

    fn turned_area(self, area: Rect) -> Rect {
        let a = self.turned(Point { x: area.x, y: area.y });
        let b = self.turned(Point { x: area.right(), y: area.bottom() });
        Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }
}

/// The outline of a stem from one area to one or several others on the same side of it. It leaves the whole edge
/// that faces them and branches off to each. Give the areas a little smaller than drawn, so that the
/// stem reaches below their round corners.
pub fn stem(from: Rect, to: &[Rect], look: Stem) -> Vec<Corner> {
    let Some(first) = to.first() else {
        return Vec::new();
    };
    let way = Way::towards(from, *first, look.upright);
    let from = way.turned_area(from);
    let mut ends: Vec<Rect> = to.iter().map(|end| way.turned_area(*end)).collect();
    ends.sort_by(|a, b| a.y.total_cmp(&b.y));
    // Ends that touch make one longer end.
    ends.dedup_by(|next, last| {
        let touches = next.y <= last.bottom() + 0.01;
        if touches {
            let x = last.x.min(next.x);
            *last = Rect::new(x, last.y, last.w, last.bottom().max(next.bottom()) - last.y);
        }
        touches
    });
    let near = from.right();
    let gap = ends.iter().map(|end| end.x).fold(f32::INFINITY, f32::min) - near;
    if gap <= 0.0 {
        return Vec::new();
    }
    let half = look.width.min(gap) / 2.0;
    let lane = match (look.lane, way) {
        (None, _) => near + gap / 2.0,
        (Some(lane), Way::Right | Way::Down) => lane,
        (Some(lane), Way::Left | Way::Up) => -lane,
    };
    let lane = lane.clamp(near + half, near + gap - half);
    let (left, right) = (lane - half, lane + half);
    let top = ends.iter().map(|end| end.y).fold(from.y, f32::min);
    let bottom = ends.iter().map(Rect::bottom).fold(from.bottom(), f32::max);

    let mut corners = Vec::with_capacity(8 + ends.len() * 6);
    let mut add = |x: f32, y: f32, radius: f32| {
        let at = Point { x, y };
        // Ends in one line with each other leave no corner between them.
        if corners.last().is_none_or(|last: &Corner| (last.at.x - x).abs() + (last.at.y - y).abs() > 0.01) {
            corners.push(Corner { at, radius });
        } else if let Some(last) = corners.last_mut() {
            last.radius = last.radius.min(radius);
        }
    };
    // Down the far side, from end to end.
    add(left, top, look.radius);
    add(right, top, look.radius);
    let mut reached = top;
    for end in &ends {
        if end.y > reached {
            add(right, reached, look.radius);
            add(right, end.y, look.radius);
        }
        if end.bottom() > reached {
            let start = end.y.max(reached);
            add(end.x, start, look.flare);
            add(end.x, start - look.flare, 0.0);
            add(end.x, end.bottom() + look.flare, 0.0);
            add(end.x, end.bottom(), look.flare);
            add(right, end.bottom(), look.radius);
            reached = end.bottom();
        }
    }
    add(right, bottom, look.radius);
    // Back along the near side.
    add(left, bottom, look.radius);
    add(left, from.bottom(), look.radius);
    add(near, from.bottom(), look.flare);
    add(near, from.bottom() + look.flare, 0.0);
    add(near, from.y - look.flare, 0.0);
    add(near, from.y, look.flare);
    add(left, from.y, look.radius);
    tidied(corners).into_iter().map(|corner| Corner { at: way.turned(corner.at), ..corner }).collect()
}

/// Leaves out corners where the outline goes straight on or stands still.
fn tidied(mut corners: Vec<Corner>) -> Vec<Corner> {
    loop {
        let count = corners.len();
        let straight = (0..count).find(|index| {
            let (a, b, c) = (corners[(index + count - 1) % count].at, corners[*index].at, corners[(index + 1) % count].at);
            let (into, on) = ((b.x - a.x, b.y - a.y), (c.x - b.x, c.y - b.y));
            let aside = (into.0 * on.1 - into.1 * on.0).abs();
            // A flare runs back on its own way, which is a corner like any other.
            distance(a, b) < 0.01 || (aside < 0.01 && into.0 * on.0 + into.1 * on.1 > 0.0)
        });
        match straight {
            Some(index) if count > 3 => corners.remove(index),
            _ => return corners,
        };
    }
}

/// The line in the middle of a stem that runs sideways from one point to another, for a dotted one.
pub fn stem_line(from: Point, to: Point, radius: f32) -> Vec<Corner> {
    let end = |at| Corner { at, radius: 0.0 };
    let turn = |x, y| Corner { at: Point { x, y }, radius };
    if (from.y - to.y).abs() < 0.5 {
        return vec![end(from), end(to)];
    }
    let middle = (from.x + to.x) / 2.0;
    vec![end(from), turn(middle, from.y), turn(middle, to.y), end(to)]
}

/// Finds the bends of all corners. An open line keeps its first and last point sharp.
pub fn bends(corners: &[Corner], closed: bool) -> Vec<Bend> {
    let count = corners.len();
    let ends = |index: usize| !closed && (index == 0 || index + 1 == count);
    (0..count)
        .map(|index| {
            let own = corners[index];
            if ends(index) || own.radius <= 0.0 {
                return Bend { before: own.at, corner: own.at, behind: own.at };
            }
            let (last, next) = ((index + count - 1) % count, (index + 1) % count);
            // A neighbour that is round as well takes its share of the edge between them.
            let room = |other: usize| {
                let length = distance(own.at, corners[other].at);
                let share = if ends(other) { 0.0 } else { corners[other].radius.max(0.0) };
                if share + own.radius <= length { own.radius } else { length * own.radius / (share + own.radius) }
            };
            let radius = room(last).min(room(next));
            let towards = |other: usize| {
                let other = corners[other].at;
                let part = radius / distance(own.at, other).max(f32::EPSILON);
                Point { x: own.at.x + (other.x - own.at.x) * part, y: own.at.y + (other.y - own.at.y) * part }
            };
            Bend { before: towards(last), corner: own.at, behind: towards(next) }
        })
        .collect()
}

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Rect = Rect::new(0.0, 100.0, 50.0, 30.0);

    fn row(y: f32) -> Rect {
        Rect::new(80.0, y, 50.0, 30.0)
    }

    /// The area by the shoelace formula, which needs an outline that never crosses itself.
    fn area(corners: &[Corner]) -> f32 {
        let next = corners.iter().cycle().skip(1);
        corners.iter().zip(next).map(|(a, b)| a.at.x * b.at.y - b.at.x * a.at.y).sum::<f32>().abs() / 2.0
    }

    #[test]
    fn a_neighbour_in_the_same_line_is_joined_by_a_plain_band() {
        let band = stem(ROW, &[row(100.0)], Stem::BAND);
        assert_eq!(band.len(), 4);
        assert_eq!(area(&band), 30.0 * 30.0);
    }

    #[test]
    fn one_stem_reaches_every_end_and_covers_nothing_else() {
        let look = Stem { width: 10.0, ..Stem::BAND };
        let ends = [row(200.0), row(20.0), row(100.0)];
        let found = stem(ROW, &ends, look);
        // Three arms and the row itself are 10 wide on each side of a trunk of 10 times 210.
        assert_eq!(area(&found), 4.0 * 10.0 * 30.0 + 10.0 * 210.0);
        for end in ends {
            assert!([end.y, end.bottom()].iter().all(|y| { found.iter().any(|corner| corner.at == Point { x: 80.0, y: *y }) }));
        }
    }

    #[test]
    fn ends_that_touch_share_one_arm() {
        let found = stem(ROW, &[row(130.0), row(160.0)], Stem { width: 10.0, ..Stem::BAND });
        assert_eq!(area(&found), 10.0 * 30.0 + 10.0 * 90.0 + 10.0 * 60.0);
        assert_eq!(found.len(), 8);
    }

    #[test]
    fn a_stem_grows_to_every_side() {
        let look = Stem { width: 10.0, ..Stem::BAND };
        let right = area(&stem(ROW, &[row(200.0)], look));
        let left = Rect::new(-80.0, 200.0, 50.0, 30.0);
        assert_eq!(area(&stem(ROW, &[left], look)), right);
        let look = look.upright();
        let (top, below) = (Rect::new(100.0, 0.0, 30.0, 50.0), Rect::new(200.0, 80.0, 30.0, 50.0));
        assert_eq!(area(&stem(top, &[below], look)), right);
        assert_eq!(area(&stem(below, &[top], look)), right);
        assert!(stem(below, &[top], look).iter().all(|corner| (50.0..=80.0).contains(&corner.at.y)));
    }

    #[test]
    fn a_flare_adds_to_the_ends_and_leaves_the_way_between_alone() {
        let thin = |flare| stem(ROW, &[row(200.0)], Stem { flare, ..Stem::BAND });
        assert_eq!(area(&thin(0.0)), area(&thin(5.0)));
        assert_eq!(thin(5.0).len(), thin(0.0).len() + 4);
    }

    #[test]
    fn no_gap_and_no_end_give_no_stem() {
        assert!(stem(ROW, &[], Stem::BAND).is_empty());
        assert!(stem(ROW, &[Rect::new(40.0, 100.0, 50.0, 30.0)], Stem::BAND).is_empty());
    }

    #[test]
    fn round_corners_share_a_short_edge() {
        let corner = |x, y| Corner { at: Point { x, y }, radius: 8.0 };
        let found = bends(&[corner(0.0, 0.0), corner(100.0, 0.0), corner(100.0, 10.0), corner(0.0, 10.0)], true);
        assert!((found[1].behind.y - 5.0).abs() < 0.001 && (found[2].before.y - 5.0).abs() < 0.001);
        assert!((found[1].before.x - 95.0).abs() < 0.001);
    }
}
