//! Layout. Every size, distance and radius of this screen stands here and nowhere else. Lengths are those of a window that
//! has all the room it wants, and count from the upper left corner of the pane. In a smaller one everything shrinks. The
//! numbers of the first part can be changed freely. The second part follows from them.

use tsuta_ui::desk::{BUTTON_HEIGHT, ROW_HEIGHT, STEM_WIDTH};
use tsuta_ui::geometry::Rect;

/// The pane, and how much of the free screen stays around it at least.
pub const WINDOW: (f32, f32) = (1120.0, 620.0);
pub const FREE: (f32, f32) = (32.0, 24.0);
/// Texts shrink less than everything else on a small screen.
pub const TEXT_LEAST: f32 = 0.92;
pub const TEXT_MOST: f32 = 1.12;

/// The rim of the pane, which stays in sight while the picture of a desk grows in it.
pub const RIM: f32 = 4.0;
/// From the edge of the pane to what stands in it.
pub const SIDE_EDGE: f32 = 18.0;
/// What is under the pointer reaches so far beyond its words.
pub const ROW_OUT: f32 = 9.0;
/// Outline of what is chosen with the keyboard.
pub const FOCUS: f32 = 2.0;
pub const FOCUS_GAP: f32 = 2.0;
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

pub const USUAL: Build = Build { height: BUTTON_HEIGHT, side: 13.0, text: 13.0, radius: 8.0 };
/// The two parts in the upper left corner.
pub const TAB: Build = Build { height: 30.0, side: 11.0, text: 13.5, radius: 8.0 };
/// The message after a desk was removed, and the button in it.
pub const MESSAGE: Build = Build { height: 38.0, side: 14.0, text: 13.0, radius: 8.0 };
pub const MESSAGE_EDGE: f32 = 5.0;
pub const USUAL_GAP: f32 = 8.0;
/// Icons of buttons and tabs, from an icon to the words, and from the words to their key.
pub const ICON: f32 = 16.0;
pub const TAB_ICON: f32 = 17.0;
pub const ICON_GAP: f32 = 7.0;
pub const KEY_GAP: f32 = 9.0;
/// Middle of everything in the upper line.
pub const HEAD: f32 = 33.0;

/// Texts that are neither body, fact nor small.
pub const TITLE_TEXT: f32 = 22.0;
pub const HEADING_TEXT: f32 = 17.0;

/// The line around pictures.
pub const PICTURE_LINE: f32 = 1.0;
pub const PICTURE_RADIUS: f32 = 7.0;

// The desks.

/// The large picture, and the column beside it.
pub const TOP: f32 = 62.0;
pub const BIG_WIDTH: f32 = 620.0;
pub const COLUMN_GAP: f32 = 22.0;

pub const WHEN_HEIGHT: f32 = 18.0;
pub const TITLE_GAP: f32 = 1.0;
pub const TITLE_HEIGHT: f32 = 33.0;
/// What is said below the title when there is no desk, in one or two lines.
pub const EMPTY_LINE: f32 = 18.0;

/// The slip with the note. It is as high as NOTE_LINES and grows where the list leaves room.
pub const NOTE_GAP: f32 = 8.0;
pub const NOTE_SIDE: f32 = 12.0;
pub const NOTE_TOP: f32 = 7.5;
pub const NOTE_RADIUS: f32 = 6.0;
pub const NOTE_LINE: f32 = 1.36;
pub const NOTE_LINES: usize = 3;

/// The list of windows.
pub const LIST_GAP: f32 = 9.0;
pub const ROW: f32 = ROW_HEIGHT;
pub const ROW_ICON: f32 = 18.0;
pub const ROW_GAP: f32 = 10.0;
pub const TICK: f32 = 16.0;

/// The row of all desks. The place for a new one is as wide as a desk.
pub const COLUMNS: usize = 4;
pub const TILES_GAP: f32 = 27.0;
pub const TILE_GAP: f32 = 22.0;
/// The outline of the chosen desk.
pub const TILE_MARK: f32 = 2.0;
pub const TILE_NAME_GAP: f32 = 8.0;
pub const TILE_NAME_LINE: f32 = 19.0;
pub const TILE_TIME_LINE: f32 = 17.0;
pub const PLUS: f32 = 20.0;
pub const ARROW: f32 = 13.0;
pub const BIN: f32 = 24.0;

// The day.

pub const SWITCH: (f32, f32) = (32.0, 18.0);
/// The date between the arrows to other days is as wide as the longest one.
pub const DATE: f32 = 104.0;
pub const HEAD_GAP: f32 = 18.0;
/// Middle of the line that tells about the whole day.
pub const DAY_LINE: f32 = 77.0;

/// The first lane, the names in front of the lanes, and the room beside them.
pub const LANES_TOP: f32 = 140.0;
pub const NAMES: f32 = 156.0;
pub const TRACK_WIDTH: f32 = 912.0;
/// From the numbers of the hours to the first lane.
pub const HOURS_ABOVE: f32 = 34.0;
/// Height of a piece of work, and from lane to lane.
pub const WORK: f32 = 30.0;
pub const LANE: f32 = 89.0;
pub const WORK_RADIUS: f32 = 7.0;
pub const WORK_ICON: f32 = 17.0;
pub const WORK_SIDE: f32 = 8.0;
/// Words that have to be cut need so much room. Narrower pieces show their icon alone, and even narrower ones nothing.
pub const WORK_WORDS: f32 = 42.0;
pub const WORK_ICON_ALONE: f32 = 23.0;
/// The green stem between two pieces of work, and the room it has beside each.
pub const STEM: f32 = STEM_WIDTH;
pub const STEM_RADIUS: f32 = 8.0;
pub const STEM_GAP: f32 = 7.0;
/// The dotted one while nobody was there.
pub const DOTS: f32 = 2.4;
pub const DOTS_STEP: f32 = 6.5;
pub const DOTS_RADIUS: f32 = 9.0;
/// Photos below a piece of work.
pub const LEAF: f32 = 26.0;
pub const LEAF_ABOVE: f32 = 7.0;
pub const LEAF_GAP: f32 = 5.0;
pub const LEAF_RADIUS: f32 = 4.0;

/// The handle. Its line begins above the first lane and ends below the last one.
pub const HANDLE_ABOVE: f32 = 16.0;
pub const HANDLE_BELOW: f32 = 58.0;
pub const HANDLE_LINE: f32 = 2.0;
pub const HANDLE_GRIP: (f32, f32) = (26.0, 20.0);
pub const HANDLE_LABEL: f32 = 23.0;
pub const HANDLE_SIDE: f32 = 9.0;
pub const HANDLE_RADIUS: f32 = 6.0;
/// The label stays so far from the edge of the pane.
pub const HANDLE_EDGE: f32 = 10.0;
/// Numbers of hours that are nearer to the middle of the label go.
pub const HANDLE_ROOM: f32 = 64.0;

/// The strip below, with a picture, its title and what was used. A thin line parts it from the vine.
pub const THEN_LINE: f32 = 24.0;
pub const THEN_GAP: f32 = 20.0;
pub const SNAP_WIDTH: f32 = 240.0;
pub const THEN_WORDS: f32 = 338.0;
pub const FILE_TIME: f32 = 68.0;
pub const FILE_BAR: (f32, f32) = (64.0, 4.0);

/// The first look, as long as nothing is recorded.
pub const OFF_TOP: f32 = 148.0;
pub const OFF_LANE: f32 = 54.0;
pub const OFF_SIDE: f32 = 190.0;
pub const OFF_GAP: f32 = 40.0;
pub const OFF_LINE: f32 = 22.0;

// What follows from the numbers above.

/// All pictures of desks have the proportions of a usual screen.
pub const TALL: f32 = 9.0 / 16.0;
pub const RIGHT: f32 = WINDOW.0 - SIDE_EDGE;
pub const WIDTH: f32 = RIGHT - SIDE_EDGE;

pub const BIG: Rect = Rect::new(SIDE_EDGE, TOP, BIG_WIDTH, BIG_WIDTH * TALL);
const COLUMN_X: f32 = BIG.x + BIG.w + COLUMN_GAP;
/// The column beside the large picture.
pub const SIDE: Rect = Rect::new(COLUMN_X, BIG.y, RIGHT - COLUMN_X, BIG.h);
pub const TITLE: Rect = Rect::new(SIDE.x, SIDE.y + WHEN_HEIGHT + TITLE_GAP, SIDE.w, TITLE_HEIGHT);
pub const NOTE: f32 = TITLE.y + TITLE.h + NOTE_GAP;
pub const NOTE_WIDTH: f32 = SIDE.w - NOTE_SIDE * 2.0;
/// Upper edge of the buttons at the end of the column.
pub const BUTTONS: f32 = SIDE.y + SIDE.h - USUAL.height;
const TILE_WIDTH: f32 = (WIDTH - TILE_GAP * COLUMNS as f32) / (COLUMNS + 1) as f32;
pub const TILE: (f32, f32) = (TILE_WIDTH, TILE_WIDTH * TALL);
pub const TILE_STEP: f32 = TILE.0 + TILE_GAP;
pub const TILES: f32 = BIG.y + BIG.h + TILES_GAP;
pub const TILE_WORDS: f32 = TILE_NAME_GAP + TILE_NAME_LINE + TILE_TIME_LINE;

pub const TRACK: Rect = Rect::new(RIGHT - TRACK_WIDTH, LANES_TOP, TRACK_WIDTH, WORK);
pub const HOURS: Rect = Rect::new(TRACK.x, TRACK.y - HOURS_ABOVE, TRACK.w, 18.0);
/// More than three lanes stand closer in the same room.
pub const LANES_ROOM: f32 = LANE * 2.0 + WORK + HANDLE_BELOW;
/// Top and length of the line of the handle.
pub const HANDLE: (f32, f32) = (LANES_TOP - HANDLE_ABOVE, HANDLE_ABOVE + LANES_ROOM);
pub const LINE_Y: f32 = HANDLE.0 + HANDLE.1 + THEN_LINE;
pub const THEN: Rect = Rect::new(SIDE_EDGE, LINE_Y + THEN_GAP, WIDTH, SNAP_WIDTH * TALL);
/// The title and the buttons beside the picture.
pub const TEXTS: f32 = THEN.x + SNAP_WIDTH + COLUMN_GAP;
const FILES_X: f32 = TEXTS + THEN_WORDS + COLUMN_GAP;
pub const FILES: Rect = Rect::new(FILES_X, THEN.y, RIGHT - FILES_X, THEN.h);

/// The first look, a vine that has not grown yet and what is said about it.
pub const OFF_VINE: Rect = Rect::new(OFF_SIDE, OFF_TOP, WINDOW.0 - OFF_SIDE * 2.0, OFF_LANE * 2.0 + WORK);
pub const OFF_TITLE: Rect = Rect::new(SIDE_EDGE, OFF_VINE.y + OFF_VINE.h + OFF_GAP, WIDTH, TITLE_HEIGHT);
pub const OFF_WORDS: Rect = Rect::new(SIDE_EDGE, OFF_TITLE.y + OFF_TITLE.h + 6.0, WIDTH, OFF_LINE * 2.0);
pub const OFF_BUTTON: f32 = OFF_WORDS.y + OFF_WORDS.h + 20.0;
