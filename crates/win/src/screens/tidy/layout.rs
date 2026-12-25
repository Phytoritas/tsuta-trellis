//! Every size, space, radius and rim of the board and of the places over the screen, in units of the drawing. The rest
//! of the screen follows from these numbers.

use tsuta_ui::desk::{ROW_HEIGHT, ROW_RADIUS};
use tsuta_ui::geometry::Rect;

/// The pane, the least room beside it, and from the bar to it.
pub const WIDTH: f32 = 860.0;
pub const HEIGHT: f32 = 156.0;
pub const BESIDE: f32 = 16.0;
pub const BAR_SPACE: f32 = tsuta_ui::desk::BELOW_BAR;
/// From the edge of the pane to the layouts and to the switches.
pub const PADDING: f32 = 14.0;
/// The ring around what was chosen with the keys.
pub const FOCUS: f32 = 1.5;

/// One layout with its name, the least width on narrow screens, and the space to the next one.
pub const TILE: (f32, f32) = (148.0, 104.0);
pub const NARROW: f32 = 90.0;
pub const TILE_SPACE: f32 = 10.0;
pub const TILE_RADIUS: f32 = ROW_RADIUS;
/// The small picture in it. The width is what it leaves free at both sides together.
pub const SMALL: Rect = Rect::new(7.0, 7.0, 14.0, 70.0);
pub const SMALL_RADIUS: f32 = 6.0;
/// The line around it, and around the one in use.
pub const SMALL_RIM: (f32, f32) = (1.0, 2.0);
/// The line with the name, below the picture.
pub const NAME_SPACE: f32 = 4.0;
pub const NAME_HEIGHT: f32 = 20.0;
/// The small buttons at its ends.
pub const CHIP: f32 = 18.0;
pub const CHIP_RADIUS: f32 = 5.0;
pub const CHIP_SIGN: f32 = 12.5;

/// Room between the edge of a small picture and the screen in it.
pub const EDGE: (f32, f32) = (5.0, 4.0);
/// The windows in it, and the line around one that stays on top.
pub const MINI_RADIUS: f32 = 2.3;
pub const MINI_RIM: f32 = 0.9;
pub const MINI_PINNED: f32 = 1.4;
pub const MINI_ICON: f32 = 22.0;

/// The part with the switches, and the space at both sides of the line in front of it.
pub const TOOLS: f32 = 182.0;
pub const RULE_SPACE: f32 = 14.0;
/// The height of a row, and from one to the next.
pub const ROW: (f32, f32) = (ROW_HEIGHT, 39.0);
/// What lights up under the pointer goes so far beyond the row.
pub const ROW_TOUCH: f32 = 7.0;
/// The sign of a row, from it to the words, and from these to the switch.
pub const SIGN: f32 = 16.0;
pub const SIGN_SPACE: f32 = 9.0;
pub const WORDS_SPACE: f32 = 8.0;
pub const MORE_SIGN: f32 = 11.0;
pub const SWITCH: (f32, f32) = (32.0, 18.0);
pub const KNOB_SPACE: f32 = 3.0;

/// The line with the keys at the lower end, from the top of the pane, and its height.
pub const HINT: (f32, f32) = (126.0, 22.0);

/// The places over the screen. Their line, corners, how much they cover, and the same for a window that stays.
pub const PLACE_RIM: f32 = 2.0;
pub const PLACE_RADIUS: f32 = 8.0;
pub const PLACE_COVERS: f32 = 0.88;
pub const PLACE_HELD: f32 = 0.5;
/// How much the rest of the screen steps back.
pub const VEIL: f32 = 0.3;
pub const PLACE_ICON: f32 = 36.0;
/// The icon with its words, the space between them, and the height of a line.
pub const PLACE_WORDS: (f32, f32) = (240.0, 82.0);
pub const PLACE_SPACE: f32 = 7.0;
pub const PLACE_LINE: f32 = 20.0;
pub const PLACE_NAME: f32 = 14.0;
pub const PLACE_MORE: f32 = 12.5;
