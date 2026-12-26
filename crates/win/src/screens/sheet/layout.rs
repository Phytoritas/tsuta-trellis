//! Every size of the screen, and how the pane is shared out. A tighter screen needs changes only here. Lengths count
//! from the corner of the pane unless they say something else.

use tsuta_ui::geometry::Rect;

/// Above the three columns at a glance.
pub const SEARCH: f32 = 44.0;
pub const PANE: (f32, f32) = (1080.0, 450.0 + SEARCH);
/// Free space the pane leaves at the sides and at the other end of the screen.
pub const BESIDE: f32 = 32.0;
pub const BELOW: f32 = 16.0;

/// The rail at the left, and what it is in a pane narrower than NARROW.
pub const RAIL: f32 = 180.0;
pub const RAIL_SMALL: f32 = 152.0;
pub const NARROW: f32 = 1020.0;
/// In a pane narrower than this the details lie under the list.
pub const FLAT: f32 = 860.0;
/// A pane lower than this has no weather in the rail.
pub const LOW: f32 = 410.0;
pub const RAIL_SIDE: f32 = 10.0;
pub const RAIL_TOP: f32 = 36.0;
pub const RAIL_ROW: f32 = 29.0;
pub const RAIL_PITCH: f32 = 30.0;
/// The line with the large degrees, counted from its heading.
pub const RAIL_SKY: f32 = 30.0;

/// The boxes of the two lines of headings.
pub const HEAD: f32 = 26.0;
pub const FIRST: f32 = 10.0;
pub const SECOND: f32 = 228.0;
/// From the second headings to their rows.
pub const UNDER: f32 = 27.0;
/// The middle of the last line and the hairline above it, from below.
pub const FOOT: f32 = 22.0;
pub const FOOT_LINE: f32 = 45.0;
/// Free space right of the texts at a glance, and right of the details.
pub const MARGIN: f32 = 24.0;
pub const SIDE: f32 = 14.0;

/// The three columns at a glance and the space between them. The band of the next appointment stands out by BAND.
pub const GLANCE: [f32; 3] = [282.0, 282.0, 238.0];
pub const GLANCE_GAP: (f32, f32) = (24.0, 14.0);
pub const BAND: f32 = 10.0;

/// The joined columns, usual and in a narrow pane, with the space for the stems between them.
pub const GAP: f32 = 16.0;
pub const BRANCHES: (f32, f32) = (156.0, 148.0);
pub const DETAILS: (f32, f32) = (290.0, 236.0);
/// Where they begin, and their ends from below.
pub const TOP: f32 = 14.0;
pub const LIST_END: f32 = 52.0;
pub const DETAILS_END: f32 = 59.0;
/// The details under a list in a very narrow pane.
pub const STRIP: f32 = 92.0;

pub const BRANCH: f32 = 32.0;
/// Rows of sounds.
pub const SOUND: f32 = 36.0;
/// The line in which something new is written.
pub const FIELD: f32 = 32.0;
pub const FIELD_BELOW: f32 = 4.0;
/// Between the rows and their bands.
pub const INSET: f32 = 1.0;

/// The cover, and its largest part of a narrow column.
pub const COVER: f32 = 104.0;
pub const COVER_PART: f32 = 0.42;
pub const COVER_TOP: f32 = 42.0;
pub const SEEK: f32 = 161.0;
/// A slider stands out at its ends when its knob is there.
pub const ROOM_OF_KNOB: f32 = 9.0;
pub const PLAY: f32 = 32.0;
pub const PLAY_APART: f32 = 36.0;
pub const FOOT_COVER: f32 = 30.0;
pub const FOOT_PLAY: f32 = 28.0;
pub const FOOT_APART: f32 = 34.0;

pub const WEEK: f32 = 26.0;
pub const WEEK_SMALL: f32 = 22.0;
/// The preview at the top of the details and the title below it.
pub const PREVIEW: f32 = 150.0;
pub const TITLE: f32 = 161.0;
pub const FACT: f32 = 27.0;
pub const FACT_NAME: f32 = 68.0;

/// The line around what the keys are at.
pub const RING: f32 = 1.6;

/// Where everything lies in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub pane: Rect,
    /// The width of the rail.
    pub rail: f32,
    pub glance: [Rect; 3],
    pub branches: Rect,
    pub list: Rect,
    pub details: Rect,
    /// The details are a strip under the list.
    pub flat: bool,
    /// The last line right of the rail.
    pub foot: Rect,
}

impl Frame {
    /// The space to the right of the rail, shared by the glance and its results.
    pub fn body(&self) -> Rect {
        Rect { x: self.pane.x + self.rail, w: self.pane.w - self.rail, ..self.pane }
    }

    /// Edges that touch lie on whole pixels, otherwise a line shows between them.
    pub fn of(pane: Rect, scale: f32) -> Frame {
        let snap = |length: f32| (length * scale).round() / scale;
        let narrow = pane.w < NARROW;
        let choose = |(usual, small): (f32, f32)| if narrow { small } else { usual };
        let rail = snap(if narrow { RAIL_SMALL } else { RAIL });
        let left = snap(pane.x + rail + GAP);

        let gap = choose(GLANCE_GAP);
        let share = (pane.right() - MARGIN - left - gap * 2.0 - BAND) / GLANCE.iter().sum::<f32>();
        let glance = [left, left + GLANCE[0] * share + gap, left + (GLANCE[0] + GLANCE[1]) * share + gap * 2.0 + BAND];
        let glance =
            [0, 1, 2].map(|index| Rect::new(snap(glance[index]), pane.y + SEARCH, snap(GLANCE[index] * share), pane.h - SEARCH));

        let flat = pane.w < FLAT;
        let end = pane.right() - SIDE;
        let (top, bottom) = (snap(pane.y + TOP), snap(pane.bottom() - LIST_END));
        let branches = Rect::new(left, top, snap(choose(BRANCHES)), bottom - top);
        let from = snap(branches.right() + GAP);
        let mut details = Rect::new(end - choose(DETAILS), pane.y + TOP + 1.0, choose(DETAILS), 0.0);
        details.h = pane.bottom() - DETAILS_END - details.y;
        let mut list = Rect::new(from, top, snap(details.x - GAP) - from, bottom - top);
        if flat {
            (list.w, list.h) = (snap(end) - from, list.h - STRIP - 8.0);
            details = Rect::new(from, bottom - STRIP, list.w, STRIP);
        }
        let foot = Rect::new(left, pane.bottom() - FOOT - 15.0, end - left, 30.0);
        Frame { pane, rail, glance, branches, list, details, flat, foot }
    }

    /// The headings of the second line. A low pane has less room under them.
    pub fn second(&self) -> f32 {
        self.glance[0].y + SECOND
    }

    pub fn rail_row(&self, index: usize) -> Rect {
        let y = self.pane.y + RAIL_TOP + RAIL_PITCH * index as f32;
        Rect::new(self.pane.x + RAIL_SIDE, y, self.rail - RAIL_SIDE * 2.0, RAIL_ROW)
    }

    /// The weather in the rail. Its first line is a row like the others.
    pub fn rail_sky(&self) -> Rect {
        if !self.has_sky() {
            return self.rail_row(6);
        }
        Rect::new(self.pane.x + RAIL_SIDE, self.second() + RAIL_SKY - 3.0, self.rail - RAIL_SIDE * 2.0, 42.0)
    }

    /// The rows, and the weather with what stands below it.
    pub fn rail_halves(&self) -> [Rect; 2] {
        let rail = Rect { w: self.rail, ..self.pane };
        let high = if self.has_sky() { self.second() - rail.y - 4.0 } else { rail.h - 40.0 };
        [Rect { h: high, ..rail }, Rect { y: rail.y + high, h: rail.h - high, ..rail }]
    }

    pub fn has_sky(&self) -> bool {
        self.glance[0].h >= LOW
    }

    /// Rows of the second line that fit above the last line.
    pub fn rows_below(&self, high: f32) -> usize {
        ((self.pane.bottom() - 36.0 - self.second() - UNDER) / high).round().max(0.0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_pane_is_shared_as_in_the_picture() {
        let frame = Frame::of(Rect::new(48.0, 24.0, PANE.0, PANE.1), 2.0);
        let x = |area: Rect| (area.x - 48.0, area.w);
        assert_eq!(frame.glance.map(x), [(196.0, 282.0), (502.0, 282.0), (818.0, 238.0)]);
        assert_eq!((x(frame.branches), x(frame.list), x(frame.details)), ((196.0, 156.0), (368.0, 392.0), (776.0, 290.0)));
        assert_eq!((frame.details.bottom() - 24.0, frame.foot.center().y - 24.0, frame.rows_below(31.0)), (435.0, 472.0, 5));
    }

    #[test]
    fn everything_stays_in_a_small_pane() {
        for (width, scale) in [(720.0, 1.0), (859.0, 1.25), (900.0, 1.5), (1019.0, 1.75)] {
            let frame = Frame::of(Rect::new(48.0, 24.0, width, 400.0), scale);
            assert!(frame.glance.windows(2).all(|pair| pair[0].right() < pair[1].x), "{width} {frame:?}");
            assert!(
                frame.list.w > 200.0 && frame.list.h > 200.0 && frame.list.right() <= frame.pane.right(),
                "{width} {frame:?}"
            );
            assert_eq!(frame.flat, frame.details.y > frame.list.bottom(), "{width}");
            assert!(frame.list.overlap(frame.details).is_empty(), "{width} {frame:?}");
            assert_eq!((frame.branches.right() * scale).fract(), 0.0);
        }
    }
}
