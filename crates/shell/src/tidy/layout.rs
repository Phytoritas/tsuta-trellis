//! Where windows go when they are put in order. Only numbers, no windows.

use crate::Rect;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layout {
    /// The main window takes one half, the others share the second one.
    Halves,
    /// The main window takes two thirds, the others share the rest.
    Wide,
    /// Columns of the same width.
    Columns,
    /// The main window stands in the middle and the others look out behind it.
    Middle,
    /// The main window takes everything and the others lie behind it.
    Front,
}

impl Layout {
    pub const ALL: [Layout; 5] = [
        Layout::Halves,
        Layout::Wide,
        Layout::Columns,
        Layout::Middle,
        Layout::Front,
    ];
}

/// The smallest size a window accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Smallest {
    pub width: i32,
    pub height: i32,
}

/// The most windows that get a place of their own beside each other. The rest lies behind the last one.
const MOST: usize = 4;

/// Which part of the width the main window takes in [Layout::Wide], when nobody chose another one.
pub const WIDE_SHARE: f32 = 960.0 / 1404.0;

/// The visible frame of every window, the main window first. The gap is also kept free around all of them.
/// With main_right the main window stands on the right side.
pub fn frames(
    layout: Layout,
    work: Rect,
    gap: i32,
    main_right: bool,
    windows: &[Smallest],
) -> Vec<Rect> {
    frames_with(layout, work, gap, main_right, None, windows)
}

/// The same with a chosen share for the main window in [Layout::Wide], from 0 to 1.
pub fn frames_with(
    layout: Layout,
    work: Rect,
    gap: i32,
    main_right: bool,
    share: Option<f32>,
    windows: &[Smallest],
) -> Vec<Rect> {
    // On a tall screen divide the long side first. Turn minimum sizes with the screen.
    if work.height() > work.width() && !matches!(layout, Layout::Middle | Layout::Front) {
        let turn = |r: Rect| Rect::new(r.top, r.left, r.height(), r.width());
        let sizes: Vec<_> = windows
            .iter()
            .map(|s| Smallest {
                width: s.height,
                height: s.width,
            })
            .collect();
        return frames_with(layout, turn(work), gap, main_right, share, &sizes)
            .into_iter()
            .map(turn)
            .collect();
    }
    let share = f64::from(share.unwrap_or(WIDE_SHARE).clamp(0.1, 0.9));
    let area = work.inset(gap);
    let areas = match layout {
        _ if windows.is_empty() => return Vec::new(),
        Layout::Front => front(area, windows.len()),
        Layout::Middle => middle(area, windows.len()),
        _ if windows.len() == 1 => vec![area],
        Layout::Columns => columns(area, gap, main_right, windows),
        Layout::Halves => split(area, gap, main_right, windows, [1.0, 1.0], [1.0, 1.0]),
        Layout::Wide => split(
            area,
            gap,
            main_right,
            windows,
            [share, 1.0 - share],
            [272.0, 312.0],
        ),
    };
    let grown = |(frame, smallest): (Rect, &Smallest)| {
        let (width, height) = (
            frame.width().max(smallest.width),
            frame.height().max(smallest.height),
        );
        let left = match frame.right > area.right - gap && frame.left > area.left {
            true => frame.right - width,
            false => frame.left,
        };
        Rect::new(left, frame.top, width, height).kept_in(&area)
    };
    areas.into_iter().zip(windows).map(grown).collect()
}

/// One main window and a column of the others.
fn split(
    area: Rect,
    gap: i32,
    main_right: bool,
    windows: &[Smallest],
    across: [f64; 2],
    down: [f64; 2],
) -> Vec<Rect> {
    let (main, others) = (windows[0], &windows[1..]);
    let shown = &others[..others.len().min(MOST - 1)];
    let widest = shown.iter().map(|window| window.width).max().unwrap_or(0);
    let widths = shares(area.width(), gap, &across, &[main.width, widest]);
    let weights: Vec<f64> = match shown.len() {
        2 => down.to_vec(),
        count => vec![1.0; count],
    };
    let smallest: Vec<i32> = shown.iter().map(|window| window.height).collect();
    let heights = shares(area.height(), gap, &weights, &smallest);
    let (main_left, side_left) = match main_right {
        true => (area.right - widths[0], area.left),
        false => (area.left, area.right - widths[1]),
    };
    let mut frames = vec![Rect::new(main_left, area.top, widths[0], area.height())];
    let mut top = area.top;
    for height in heights {
        frames.push(Rect::new(side_left, top, widths[1], height));
        top += height + gap;
    }
    behind_the_last(frames, windows.len())
}

fn columns(area: Rect, gap: i32, main_right: bool, windows: &[Smallest]) -> Vec<Rect> {
    let shown = &windows[..windows.len().min(MOST)];
    let mut smallest: Vec<i32> = shown.iter().map(|window| window.width).collect();
    if main_right {
        smallest.rotate_left(1);
    }
    let widths = shares(area.width(), gap, &vec![1.0; shown.len()], &smallest);
    let mut left = area.left;
    let mut frames = Vec::new();
    for width in widths {
        frames.push(Rect::new(left, area.top, width, area.height()));
        left += width + gap;
    }
    if main_right {
        frames.rotate_right(1);
    }
    behind_the_last(frames, windows.len())
}

/// The shares follow the approved drawing, where the main window is 640 wide in an area of 1424.
fn middle(area: Rect, count: usize) -> Vec<Rect> {
    let share = |of: i32, part: f64| (f64::from(of) * part).round() as i32;
    let main = share(area.width(), 640.0 / 1424.0);
    let side = share(area.width(), 560.0 / 1424.0);
    let out = share(area.width(), 200.0 / 1424.0);
    let down = share(area.height(), 50.0 / 604.0);
    let main_left = area.left + (area.width() - main) / 2;
    let mut frames = vec![Rect::new(main_left, area.top, main, area.height())];
    let height = area.height() - 2 * down;
    let sides = [main_left - out, main_left + main + out - side];
    frames.extend((1..count).map(|index| {
        // Two windows look out on each side, a little further with every pair.
        let further = ((index - 1) / 2) as i32 * down / 2;
        let left = sides[(index - 1) % 2] + if index % 2 == 1 { -further } else { further };
        Rect::new(left, area.top + down + further, side, height - 2 * further).kept_in(&area)
    }));
    frames
}

fn front(area: Rect, count: usize) -> Vec<Rect> {
    let (across, down) = (area.width() * 60 / 1424, area.height() * 40 / 604);
    let behind = Rect::new(
        area.left + across,
        area.top + down,
        area.width() - 2 * across,
        area.height() - 2 * down,
    );
    std::iter::once(area)
        .chain(std::iter::repeat_n(behind, count - 1))
        .collect()
}

fn behind_the_last(mut frames: Vec<Rect>, count: usize) -> Vec<Rect> {
    let last = frames[frames.len() - 1];
    frames.resize(count, last);
    frames
}

/// Shares a length by weight. A window that needs more gets it, and the others give way.
fn shares(length: i32, gap: i32, weights: &[f64], smallest: &[i32]) -> Vec<i32> {
    let room = length - gap * (weights.len() as i32 - 1);
    let mut fixed: Vec<Option<i32>> = vec![None; weights.len()];
    let sizes = loop {
        let free = room - fixed.iter().flatten().sum::<i32>();
        let weight: f64 = weights
            .iter()
            .zip(&fixed)
            .filter(|(_, fixed)| fixed.is_none())
            .map(|(weight, _)| weight)
            .sum();
        let share = |index: usize| match fixed[index] {
            Some(size) => f64::from(size),
            None => f64::from(free.max(0)) * weights[index] / weight,
        };
        let sizes: Vec<f64> = (0..weights.len()).map(share).collect();
        let short = (0..weights.len())
            .find(|&index| fixed[index].is_none() && sizes[index] < f64::from(smallest[index]));
        match short {
            Some(index) => fixed[index] = Some(smallest[index]),
            None => break sizes,
        }
    };
    if fixed.iter().flatten().sum::<i32>() > room {
        // They cannot stand side by side. Everyone keeps the share, and the windows will overlap.
        let weight: f64 = weights.iter().sum();
        return weights
            .iter()
            .map(|own| (f64::from(room) * own / weight).round() as i32)
            .collect();
    }
    // Rounded at the edges, so that no pixel is lost.
    let mut edge = 0.0;
    let ends = sizes.iter().map(|size| {
        let start = edge;
        edge += size;
        edge.round() as i32 - start.round() as i32
    });
    ends.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect::new(0, 40, 1600, 860);
    const GAP: i32 = 20;

    fn free(count: usize) -> Vec<Smallest> {
        vec![Smallest::default(); count]
    }

    fn apart(frames: &[Rect]) -> bool {
        frames.iter().enumerate().all(|(index, one)| {
            frames[..index]
                .iter()
                .all(|other| one.shared(other).is_empty())
        })
    }

    #[test]
    fn a_tall_screen_divides_its_height_and_keeps_minimum_sizes() {
        let work = Rect::new(-1080, -720, 1080, 1920);
        let mut windows = free(2);
        windows[1].height = 1100;
        let top = frames(Layout::Halves, work, 20, false, &windows);
        assert_eq!(
            top,
            [
                Rect::new(-1060, -700, 1040, 760),
                Rect::new(-1060, 80, 1040, 1100)
            ]
        );
        let bottom = frames(Layout::Wide, work, 20, true, &windows);
        assert_eq!(bottom[0].bottom, work.bottom - 20);
        assert_eq!(bottom[1].height(), 1100);
        assert_eq!(bottom[1].bottom + 20, bottom[0].top);
    }

    #[test]
    fn two_windows_share_the_screen_in_halves() {
        let left = frames(Layout::Halves, WORK, GAP, false, &free(2));
        assert_eq!(
            left,
            [Rect::new(20, 60, 770, 820), Rect::new(810, 60, 770, 820)]
        );
        let right = frames(Layout::Halves, WORK, GAP, true, &free(2));
        assert_eq!(right, [left[1], left[0]]);
    }

    #[test]
    fn three_windows_follow_the_drawing() {
        // The area of the drawing is 1424 x 604 at 88, 222.
        let work = Rect::new(68, 202, 1464, 644);
        let wide = frames(Layout::Wide, work, GAP, true, &free(3));
        assert_eq!(wide[0], Rect::new(552, 222, 960, 604));
        assert_eq!(wide[1], Rect::new(88, 222, 444, 272));
        assert_eq!(wide[2], Rect::new(88, 514, 444, 312));
        let middle = frames(Layout::Middle, work, GAP, true, &free(3));
        assert_eq!(
            middle,
            [
                Rect::new(480, 222, 640, 604),
                Rect::new(280, 272, 560, 504),
                Rect::new(760, 272, 560, 504),
            ]
        );
        let front = frames(Layout::Front, work, GAP, true, &free(3));
        assert_eq!(front[0], Rect::new(88, 222, 1424, 604));
        assert_eq!(front[1], Rect::new(148, 262, 1304, 524));
    }

    #[test]
    fn the_main_window_takes_the_chosen_share() {
        let wide = |share| frames_with(Layout::Wide, WORK, GAP, false, share, &free(3));
        assert_eq!(wide(None), frames(Layout::Wide, WORK, GAP, false, &free(3)));
        let half = wide(Some(0.5));
        assert_eq!((half[0].width(), half[1].left), (770, 810));
        assert_eq!(wide(Some(0.75))[0].width(), 1155);
    }

    #[test]
    fn every_layout_stays_inside_for_any_number() {
        for layout in Layout::ALL {
            for count in 0..9 {
                let frames = frames(layout, WORK, GAP, count % 2 == 0, &free(count));
                assert_eq!(frames.len(), count);
                assert!(
                    frames
                        .iter()
                        .all(|frame| WORK.inset(GAP).contains(frame) && !frame.is_empty())
                );
                if matches!(layout, Layout::Halves | Layout::Wide | Layout::Columns) {
                    assert!(
                        apart(&frames[..count.min(MOST)]),
                        "{layout:?} {count} {frames:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn columns_lose_no_pixel() {
        let work = Rect::new(0, 0, 1001, 500);
        let columns = frames(Layout::Columns, work, 0, false, &free(3));
        assert_eq!(columns.iter().map(Rect::width).sum::<i32>(), 1001);
        assert_eq!(columns[2].right, 1001);
    }

    #[test]
    fn a_window_that_needs_more_pushes_the_others() {
        let mut windows = free(2);
        windows[1].width = 1000;
        let halves = frames(Layout::Halves, WORK, GAP, false, &windows);
        assert_eq!((halves[0].width(), halves[1].width()), (540, 1000));
        assert!(apart(&halves));
        let mut windows = free(3);
        windows[2].height = 600;
        let halves = frames(Layout::Halves, WORK, GAP, false, &windows);
        assert_eq!((halves[1].height(), halves[2].height()), (200, 600));
    }

    #[test]
    fn windows_that_do_not_fit_overlap_but_stay_on_the_screen() {
        let windows = vec![
            Smallest {
                width: 900,
                height: 300
            };
            3
        ];
        for layout in Layout::ALL {
            for frame in frames(layout, WORK, GAP, false, &windows) {
                assert!(
                    frame.width() >= 900 && WORK.contains(&frame),
                    "{layout:?} {frame:?}"
                );
            }
        }
    }
}
