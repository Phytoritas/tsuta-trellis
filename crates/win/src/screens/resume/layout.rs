//! Layout. Every size, distance, radius, rim and glass of this screen stands here and nowhere else. Lengths count in a
//! window of 1600 by 856, which is a screen of 1600 by 900 below the bar, and other windows show the same in their own
//! size. The numbers of the first part can be changed freely. The second part follows from them.

use tsuta_ui::geometry::Rect;

/// The window all other numbers count in. Smaller numbers make everything larger.
pub const WINDOW: (f32, f32) = (1600.0, 856.0);
/// Texts shrink less than everything else in small windows, and grow less in large ones.
pub const TEXT_PARTS: (f32, f32) = (0.86, 1.3);
pub const TEXT_MOST: f32 = 1.2;

// Glass and rims of both parts.

/// The line around panes and pictures.
pub const LINE: f32 = 1.0;
/// Strength of the ground of lists, tracks and quiet buttons. At 0 there is no box, only what stands in it.
pub const LIST_GROUND: f32 = 1.0;
pub const TRACK_GROUND: f32 = 1.0;
pub const BUTTON_GROUND: f32 = 1.0;
/// How much of the blurred desktop is covered behind the desks, in the dark at the upper and the lower end.
pub const GLASS_DARK: (f32, f32) = (0.64, 0.8);
pub const GLASS_LIGHT: f32 = 0.8;
/// Outlines of what is chosen with the keyboard or written in.
pub const FOCUS: f32 = 2.0;
pub const FOCUS_GAP: f32 = 4.0;
/// Between the words of a list and its soft upper and lower end.
pub const SOFT_END: f32 = 14.0;

/// How a kind of button is built.
#[derive(Clone, Copy)]
pub struct Build {
    pub height: f32,
    /// Beside the words.
    pub side: f32,
    pub text: f32,
    pub radius: f32,
}

pub const LARGE: Build = Build { height: 46.0, side: 24.0, text: 16.0, radius: 9.0 };
pub const USUAL: Build = Build { height: 40.0, side: 18.0, text: 14.0, radius: 9.0 };
pub const SMALL: Build = Build { height: 32.0, side: 13.0, text: 13.0, radius: 8.0 };
/// 오늘 하루 보기, which has no ground at rest.
pub const BARE: Build = Build { height: 30.0, side: 10.0, text: 14.0, radius: 7.0 };
pub const LARGE_GAP: f32 = 12.0;
pub const USUAL_GAP: f32 = 10.0;
/// Icons of small buttons, the arrows to other days, and from an icon to the words.
pub const SMALL_ICON: f32 = 15.0;
pub const ARROW_ICON: f32 = 13.0;
pub const ICON_GAP: f32 = 8.0;

// The desks.

pub const DESKS_SIDE: f32 = 64.0;
pub const DESKS_TOP: f32 = 48.0;
/// The large picture, its rim and its corners.
pub const BIG_WIDTH: f32 = 928.0;
pub const BIG_RIM: f32 = 7.0;
pub const BIG_RADIUS: f32 = 7.0;
/// From the large picture to the column beside it, which reaches a little further up and down.
pub const COLUMN_GAP: f32 = 52.0;
pub const COLUMN_ABOVE: f32 = 6.0;
pub const COLUMN_BELOW: f32 = 7.0;

pub const WHEN_TEXT: f32 = 15.0;
pub const WHEN_ICON: f32 = 16.0;
pub const TITLE_GAP: f32 = 5.0;
pub const TITLE_HEIGHT: f32 = 54.0;
pub const TITLE_TEXT: f32 = 47.0;
/// The name of a new desk, and the words when there is none.
pub const TITLE_NEW_TEXT: f32 = 34.0;
pub const EMPTY_TEXT: f32 = 30.0;
pub const EMPTY_MORE_TEXT: f32 = 16.5;
pub const EMPTY_HEIGHT: f32 = 96.0;

/// The slip with the note.
pub const NOTE_GAP: f32 = 19.6;
pub const NOTE_SIDE: f32 = 22.0;
/// Above the small line, above the first line of the note, and below the last one.
pub const NOTE_TOP: f32 = 15.4;
pub const NOTE_FIRST: f32 = 38.8;
pub const NOTE_BELOW: f32 = 19.0;
pub const NOTE_RADIUS: f32 = 3.0;
pub const NOTE_SMALL_TEXT: f32 = 13.5;
pub const NOTE_TEXT: f32 = 22.0;
pub const NOTE_LINE: f32 = 1.46;

/// The list of windows.
pub const LIST_GAP: f32 = 16.0;
pub const LIST_END: f32 = 5.0;
pub const LIST_SIDE: f32 = 16.0;
pub const LIST_RADIUS: f32 = 10.0;
pub const ROW: f32 = 42.0;
pub const ROW_RADIUS: f32 = 7.0;
pub const ROW_TEXT: f32 = 15.5;
pub const ROW_HINT_TEXT: f32 = 13.0;
pub const ROW_ICON: f32 = 24.0;
pub const ROW_GAP: f32 = 12.5;
pub const TICK: f32 = 20.0;

/// The row of all desks. The place for a new one is as wide as a desk.
pub const COLUMNS: usize = 4;
pub const TILES_GAP: f32 = 54.0;
pub const TILE_GAP: f32 = 26.0;
pub const TILE_RIM: f32 = 4.0;
/// The outline of the chosen desk, which covers the rim.
pub const TILE_MARK: f32 = 4.5;
pub const TILE_RADIUS: f32 = 6.0;
pub const TILE_NAME_GAP: f32 = 13.0;
pub const TILE_NAME_TEXT: f32 = 16.0;
pub const TILE_TIME_TEXT: f32 = 13.5;
pub const PLUS: f32 = 30.0;
pub const PLUS_RIM: f32 = 1.6;
pub const ARROW: f32 = 36.0;
pub const BIN: f32 = 28.0;

/// The message after a desk was removed.
pub const MESSAGE: Build = Build { height: 42.0, side: 18.0, text: 14.5, radius: 9.0 };
pub const MESSAGE_EDGE: f32 = 7.0;

// The day.

/// Around the pane, and within it.
pub const DAY_SIDE: f32 = 56.0;
pub const DAY_TOP: f32 = 32.0;
pub const DAY_EDGE: f32 = 40.0;
pub const DAY_HEAD: f32 = 30.0;
pub const DAY_TITLE_TEXT: f32 = 34.0;
pub const DAY_TITLE_HEIGHT: f32 = 41.0;
pub const DAY_LENGTH_TEXT: f32 = 15.5;
pub const DAY_KEEPS_TEXT: f32 = 14.0;
pub const SWITCH: (f32, f32) = (34.0, 20.0);
pub const HEAD_GAP: f32 = 12.0;

/// From the upper edge of the pane to the first lane, and room for the names of lanes.
pub const LANES_TOP: f32 = 172.0;
pub const NAMES: f32 = 192.0;
pub const NAMES_GAP: f32 = 16.0;
pub const LANE_TEXT: f32 = 17.0;
pub const LANE_LENGTH_TEXT: f32 = 14.5;
pub const HOUR_TEXT: f32 = 13.5;
/// From the numbers of the hours to the first lane.
pub const HOURS_ABOVE: f32 = 40.0;
/// Height of a piece of work, and from lane to lane.
pub const WORK: f32 = 40.0;
pub const LANE: f32 = 98.0;
pub const WORK_RADIUS: f32 = 9.0;
pub const WORK_TEXT: f32 = 14.5;
pub const WORK_ICON: f32 = 20.0;
pub const WORK_SIDE: f32 = 9.0;
/// Narrower pieces show their icon alone, and even narrower ones nothing.
pub const WORK_WORDS: f32 = 70.0;
pub const WORK_ICON_ALONE: f32 = 26.0;
/// The green stem between two pieces of work, and the room it has beside each.
pub const STEM: f32 = 10.0;
pub const STEM_RADIUS: f32 = 10.0;
pub const STEM_GAP: f32 = 10.0;
/// The dotted one while nobody was there.
pub const DOTS: f32 = 3.0;
pub const DOTS_STEP: f32 = 8.0;
pub const DOTS_RADIUS: f32 = 12.0;
pub const AWAY_TEXT: f32 = 13.5;
/// Photos below a piece of work.
pub const LEAF: f32 = 26.0;
pub const LEAF_ABOVE: f32 = 8.0;
pub const LEAF_GAP: f32 = 5.0;
pub const LEAF_RADIUS: f32 = 4.0;

/// The handle. Its line begins above the first lane and ends below the last one.
pub const HANDLE_ABOVE: f32 = 44.0;
pub const HANDLE_BELOW: f32 = 68.0;
pub const HANDLE_LINE: f32 = 2.0;
pub const HANDLE_GRIP: (f32, f32) = (30.0, 24.0);
pub const HANDLE_LABEL: f32 = 29.0;
pub const HANDLE_SIDE: f32 = 12.0;
pub const HANDLE_TEXT: f32 = 14.5;
pub const HANDLE_RADIUS: f32 = 7.0;

/// The block below, with a picture, the time and what was used.
pub const THEN_GAP: f32 = 56.0;
pub const SNAP_WIDTH: f32 = 384.0;
pub const SNAP_RADIUS: f32 = 9.0;
pub const THEN_COLUMN_GAP: f32 = 36.0;
pub const THEN_WORDS: f32 = 400.0;
pub const THEN_TIME_TEXT: f32 = 40.0;
pub const THEN_TIME_HEIGHT: f32 = 46.0;
pub const THEN_TIME_GAP: f32 = 8.0;
pub const THEN_TEXT: f32 = 18.0;
pub const FILE: f32 = 50.0;
pub const FILE_TEXT: f32 = 15.0;
pub const FILE_TIME_TEXT: f32 = 14.0;
pub const FILE_TIME: f32 = 74.0;
pub const FILE_ICON: f32 = 24.0;
pub const FILE_GAP: f32 = 13.0;
pub const FILE_BAR: (f32, f32) = (92.0, 6.0);

/// The first look, as long as nothing is recorded.
pub const OFF_TOP: f32 = 130.0;
pub const OFF_LANE: f32 = 78.0;
pub const OFF_SIDE: f32 = 136.0;
pub const OFF_GAP: f32 = 76.0;
pub const OFF_TITLE_TEXT: f32 = 36.0;
pub const OFF_TEXT: f32 = 17.0;

// What follows from the numbers above.

/// All pictures of desks have the proportions of a usual screen.
pub const TALL: f32 = 9.0 / 16.0;

pub const BIG: Rect = Rect::new(DESKS_SIDE, DESKS_TOP, BIG_WIDTH, BIG_WIDTH * TALL);
const COLUMN_X: f32 = BIG.x + BIG.w + COLUMN_GAP;
/// The column beside the large picture.
pub const SIDE: Rect =
    Rect::new(COLUMN_X, BIG.y - COLUMN_ABOVE, WINDOW.0 - DESKS_SIDE - COLUMN_X, BIG.h + COLUMN_ABOVE + COLUMN_BELOW);
pub const TITLE: Rect = Rect::new(SIDE.x, SIDE.y + BARE.height + TITLE_GAP, SIDE.w, TITLE_HEIGHT);
pub const NOTE: f32 = TITLE.y + TITLE.h + NOTE_GAP;
pub const NOTE_WIDTH: f32 = SIDE.w - NOTE_SIDE * 2.0;
/// Upper edge of the buttons at the end of the column.
pub const BUTTONS: f32 = SIDE.y + SIDE.h - LARGE.height;
const TILE_WIDTH: f32 = (WINDOW.0 - DESKS_SIDE * 2.0 - TILE_GAP * COLUMNS as f32) / (COLUMNS + 1) as f32;
pub const TILE: (f32, f32) = (TILE_WIDTH, TILE_WIDTH * TALL);
pub const TILE_STEP: f32 = TILE.0 + TILE_GAP;
pub const TILES: f32 = BIG.y + BIG.h + TILES_GAP;
/// The name and the time below a tile.
pub const TILE_NAME_LINE: f32 = TILE_NAME_TEXT * 1.45;
pub const TILE_TIME_LINE: f32 = TILE_TIME_TEXT * 1.48;
pub const TILE_WORDS: f32 = TILE_NAME_GAP + TILE_NAME_LINE + TILE_TIME_LINE;

const SNAP_HEIGHT: f32 = SNAP_WIDTH * TALL;
const PANE_WIDTH: f32 = WINDOW.0 - DAY_SIDE * 2.0;
/// The pane of the day is as high as what stands in it, also as long as nothing is recorded.
pub const PANE: Rect = Rect::new(DAY_SIDE, DAY_TOP, PANE_WIDTH, if FULL > FIRST { FULL } else { FIRST });
const FULL: f32 = HANDLE.0 + HANDLE.1 + THEN_GAP + SNAP_HEIGHT + DAY_EDGE;
const FIRST: f32 = OFF_BUTTON + LARGE.height + DAY_EDGE;
pub const RIGHT: f32 = PANE_WIDTH - DAY_EDGE;
/// From here on places count from the corner of the pane.
pub const TRACK: Rect = Rect::new(DAY_EDGE + NAMES, LANES_TOP, RIGHT - DAY_EDGE - NAMES, WORK);
pub const HOURS: f32 = TRACK.y - HOURS_ABOVE;
/// More than three lanes stand closer in the same room.
pub const LANES_ROOM: f32 = LANE * 2.0 + WORK + HANDLE_BELOW;
/// Top and length of the line of the handle.
pub const HANDLE: (f32, f32) = (LANES_TOP - HANDLE_ABOVE, HANDLE_ABOVE + LANES_ROOM);
pub const THEN: Rect = Rect::new(DAY_EDGE, HANDLE.0 + HANDLE.1 + THEN_GAP, RIGHT - DAY_EDGE, SNAP_HEIGHT);
/// The time and the buttons beside the picture.
pub const TEXTS: f32 = THEN.x + SNAP_WIDTH + THEN_COLUMN_GAP;
pub const SENTENCE: f32 = THEN.y + 3.0 + THEN_TIME_HEIGHT + THEN_TIME_GAP;
const FILES_X: f32 = TEXTS + THEN_WORDS + THEN_COLUMN_GAP;
pub const FILES: Rect = Rect::new(FILES_X, THEN.y + 4.0, RIGHT - FILES_X, THEN.h - 4.0);

/// The first look, a vine that has not grown yet and what is said about it.
pub const OFF_VINE: Rect = Rect::new(OFF_SIDE, OFF_TOP - 4.0, PANE_WIDTH - OFF_SIDE * 2.0, OFF_LANE * 2.0 + WORK + 8.0);
pub const OFF_TITLE: Rect = Rect::new(DAY_EDGE, OFF_VINE.y + OFF_VINE.h + OFF_GAP - 4.0, RIGHT - DAY_EDGE, OFF_TITLE_TEXT * 1.4);
pub const OFF_LINE: f32 = OFF_TEXT * 1.76;
pub const OFF_WORDS: Rect = Rect::new(DAY_EDGE, OFF_TITLE.y + OFF_TITLE_TEXT * 1.83, RIGHT - DAY_EDGE, OFF_LINE * 2.0);
pub const OFF_BUTTON: f32 = OFF_WORDS.y + OFF_WORDS.h + 34.0;
