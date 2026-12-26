//! Where everything on the board lies, in the window, which has some room around the pane for its shadow.

use super::layout::*;
use crate::panel::Room;
use crate::parts;
use tsuta_ui::geometry::{Point, Rect};

/// How many layouts there are to choose from.
pub const COUNT: usize = 4;

/// Something that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Desktop(usize),
    NewDesktop,
    MoreDesktops,
    Monitor(usize),
    All,
    /// One of the layouts.
    Layout(usize),
    /// The main window goes to the other side.
    Swap(usize),
    /// The space beside the main window in the wide layout, which can be dragged.
    Share,
    Undo,
    /// Keeps the named window on top.
    Pin,
    /// Every window that can be kept on top.
    Pins,
    Hide,
}

impl Part {
    pub fn desktop(self) -> bool {
        matches!(self, Self::Desktop(_) | Self::NewDesktop | Self::MoreDesktops)
    }

    /// The layout this part belongs to.
    pub fn layout(self) -> Option<usize> {
        match self {
            Part::Layout(index) | Part::Swap(index) => Some(index),
            Part::Share => Some(1),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub pane: Rect,
}

/// The place of the pane on the monitor.
pub fn pane(room: &Room, monitors: &[tsuta_shell::Monitor], desktops: usize) -> Rect {
    let height = HEIGHT + super::monitors::height(monitors) + if desktops > 1 { super::desktops::HEIGHT } else { 0.0 };
    let free = room.free();
    let width = WIDTH.min(free.w - BESIDE * 2.0);
    let y = if room.at_bottom { free.bottom() - BAR_SPACE - height } else { free.y + BAR_SPACE };
    Rect::new(free.center().x - width / 2.0, y, width, height)
}

impl Plan {
    /// For a window made with [parts::around].
    pub fn new(window: Rect) -> Plan {
        Plan { pane: parts::inner(window) }
    }

    fn put(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(self.pane.x + x, self.pane.bottom() - HEIGHT + y, w, h)
    }

    pub fn tile(&self) -> (f32, f32) {
        let spaces = TILE_SPACE * (COUNT - 1) as f32;
        let free = self.tools() - RULE_SPACE * 2.0 - PADDING - spaces;
        ((free / COUNT as f32).clamp(NARROW, TILE.0), TILE.1)
    }

    pub fn entry(&self, index: usize) -> Rect {
        let (w, h) = self.tile();
        self.put(PADDING + index as f32 * (w + TILE_SPACE), PADDING, w, h)
    }

    /// The small picture of the screen, within its entry.
    pub fn small(&self) -> Rect {
        Rect::new(SMALL.x, SMALL.y, self.tile().0 - SMALL.w, SMALL.h)
    }

    /// The line with the name, within its entry.
    pub fn name(&self) -> Rect {
        Rect::new(SMALL.x, SMALL.bottom() + NAME_SPACE, self.tile().0 - SMALL.w, NAME_HEIGHT)
    }

    /// The small buttons at both ends of the line with the name, within its entry.
    pub fn chip(&self, right: bool) -> Rect {
        let name = self.name();
        let x = if right { name.right() - CHIP } else { name.x };
        Rect::new(x, name.center().y - CHIP / 2.0, CHIP, CHIP)
    }

    /// From the left edge of the pane to the switches.
    fn tools(&self) -> f32 {
        self.pane.w - PADDING - TOOLS
    }

    /// The line between the layouts and the switches.
    pub fn rule(&self) -> Rect {
        self.put(self.tools() - RULE_SPACE, PADDING + SMALL.y, 1.0, TILE.1 - SMALL.y * 2.0)
    }

    /// Both rows together stand in the middle beside the layouts.
    pub fn row(&self, index: usize) -> Rect {
        let first = PADDING + (TILE.1 - ROW.0 - ROW.1) / 2.0;
        self.put(self.tools(), first + index as f32 * ROW.1, TOOLS, ROW.0)
    }

    /// What lights up when a row is pointed at.
    pub fn touch(&self, index: usize) -> Rect {
        self.row(index).inset(-ROW_TOUCH, 0.0)
    }

    pub fn switch(&self, row: usize) -> Rect {
        let row = self.row(row);
        Rect::new(row.right() - SWITCH.0, row.center().y - SWITCH.1 / 2.0, SWITCH.0, SWITCH.1)
    }

    pub fn hint(&self) -> Rect {
        let x = PADDING + SMALL.x;
        self.put(x, HINT.0, self.pane.w - x * 2.0, HINT.1)
    }

    pub fn holds(&self, at: Point) -> bool {
        self.pane.contains(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_ui::desk::BAR_HEIGHT;

    fn room(width: f32, at_bottom: bool) -> Room {
        let screen = Rect::new(0.0, 0.0, width, 900.0);
        let y = if at_bottom { 900.0 - BAR_HEIGHT } else { 0.0 };
        Room { screen, work: screen, bar: Rect::new(0.0, y, width, BAR_HEIGHT), at_bottom, ..Room::default() }
    }

    fn plan(width: f32) -> Plan {
        let window = parts::around(pane(&room(width, false), &[], 1));
        Plan::new(Rect::new(0.0, 0.0, window.w, window.h))
    }

    #[test]
    fn everything_has_its_own_place_on_the_board() {
        assert_eq!(pane(&room(1600.0, false), &[], 1), Rect::new(370.0, BAR_HEIGHT + BAR_SPACE, WIDTH, HEIGHT));
        assert_eq!(pane(&room(1600.0, true), &[], 1).bottom(), 900.0 - BAR_HEIGHT - BAR_SPACE);
        let plan = plan(1600.0);
        assert_eq!(plan.tile(), TILE);
        assert!(plan.small().bottom() <= plan.name().y && plan.name().bottom() <= plan.tile().1);
        assert!(plan.touch(0).bottom() <= plan.row(1).y);
        assert!(plan.row(0).contains(plan.switch(0).center()) && plan.switch(0).h <= plan.row(0).h);
        assert!(plan.entry(0).bottom() <= plan.hint().y && plan.hint().bottom() <= plan.pane.bottom());
    }

    #[test]
    fn everything_stays_on_the_pane_of_a_narrow_screen() {
        for width in [720.0, 864.0, 1024.0, 1280.0, 2560.0] {
            let (place, plan) = (pane(&room(width, false), &[], 1), plan(width));
            assert!(place.x >= BESIDE && place.right() <= width - BESIDE, "{width}");
            assert!((1..COUNT).all(|index| plan.entry(index - 1).right() < plan.entry(index).x), "{width}");
            assert!(plan.entry(COUNT - 1).right() < plan.rule().x && plan.rule().right() < plan.touch(1).x, "{width}");
            assert!(plan.touch(1).right() < plan.pane.right(), "{width}");
        }
    }
}
