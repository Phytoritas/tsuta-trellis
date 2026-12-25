//! Every size, distance and radius of the screen. A tighter or wider look is a matter of these numbers, everything
//! else follows them. Lengths are in units of 1/96 inch.

/// The landscape and where things may lie on it.
pub mod view {
    /// The size the places of the sounds are counted in.
    pub const DESIGN: (f32, f32) = (1600.0, 900.0);
    /// Rings and the title grow with the screen between these.
    pub const SIZES: (f32, f32) = (0.72, 1.4);
    /// Between a sound and what it keeps clear of.
    pub const CLEAR: f32 = 8.0;
    /// Around what the keyboard has chosen.
    pub const OUTLINE: f32 = 7.0;
}

/// The panel with the landscapes. [WIDE], [SIDE], [TOP], [COVER], [BUTTON] and [ROW] carry its size, its height is
/// the sum of its parts. Glass, rim and corners are those of every pane.
pub mod panel {
    use tsuta_ui::desk;

    pub const WIDE: f32 = 356.0;
    pub const HIGH: f32 = ROWS + ROW * 2.0 + LAST;
    /// Between the panel and the edges of the screen.
    pub const MARGIN: f32 = 28.0;
    /// Between the edge of the panel and what is in it, at the sides, above and below.
    pub const SIDE: f32 = 14.0;
    pub const TOP: f32 = 13.0;
    pub const LAST: f32 = 7.0;

    /// A small landscape with its name below it.
    pub const COVER: f32 = 42.0;
    pub const COVER_RADIUS: f32 = 6.0;
    pub const COVER_NAME: (f32, f32) = (4.0, 18.0);
    pub const COVER_TEXT: f32 = 12.5;
    pub const GAP: f32 = 10.0;
    /// Line around the chosen one, and the space between them.
    pub const CHOSEN: (f32, f32) = (2.0, 2.0);

    /// The round button, below the names of the landscapes.
    pub const PLAY: f32 = TOP + COVER + COVER_NAME.0 + COVER_NAME.1 + 8.0;
    pub const BUTTON: f32 = 38.0;
    pub const SIGN: f32 = 18.0;
    pub const BESIDE: f32 = 13.0;

    /// The slider takes the pointer in this height. Its name lies above it.
    pub const SLIDER: f32 = 18.0;
    pub const TRACK: f32 = 4.0;
    pub const KNOB: f32 = 7.0;
    pub const NUMBER: f32 = 60.0;

    /// The rows with a switch.
    pub const ROWS: f32 = PLAY + BUTTON + 5.0;
    pub const ROW: f32 = desk::ROW_HEIGHT;
    pub const ROW_RADIUS: f32 = desk::ROW_RADIUS;
    pub const SWITCH: (f32, f32) = (32.0, 18.0);
    /// Between the edge of a switch and its knob.
    pub const SWITCH_EDGE: f32 = 3.0;
    pub const BEFORE: f32 = 10.0;
}

/// The sounds in the picture.
pub mod rings {
    pub const LINE: f32 = 3.0;
    pub const RIPPLE: f32 = 1.8;
    pub const KNOB: f32 = 8.0;
    pub const KNOB_DOT: f32 = 3.5;
    /// So far beside its ring a sound still takes the pointer, and so far from the line it is dragged.
    pub const NEAR: f32 = 14.0;

    /// The name on the lower end of a ring.
    pub const NAME: f32 = 44.0;
    pub const NAME_RADIUS: f32 = 12.0;
    pub const NAME_TEXT: f32 = 18.0;
    pub const ICON: f32 = 20.0;
    /// Before the icon, between the parts and after the volume.
    pub const NAME_SPACES: (f32, f32, f32) = (13.0, 9.0, 17.0);
}

/// The name of the landscape.
pub mod title {
    pub const LETTERS: f32 = 72.0;
    /// Longer titles become smaller down to this size, and are cut off then.
    pub const SMALLEST: f32 = 34.0;
    pub const LEFT: f32 = 64.0;
    /// Between the line below the title and the end of the screen.
    pub const BELOW: f32 = 56.0;
    pub const LINE_TEXT: f32 = 18.0;
    pub const LINE: f32 = 26.0;
    pub const GAP: f32 = 12.0;
    /// Between the title and the next thing beside it.
    pub const BESIDE: f32 = 16.0;
}
