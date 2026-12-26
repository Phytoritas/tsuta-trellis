//! Everything on the sheet that can be pressed or reached with the keys. Painting, pointer, keys and names all go by
//! the same places.

use tsuta_index::Date;
use tsuta_ui::geometry::Rect;

/// The parts of the rail, in its order. The weather stands below the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Glance,
    Clips,
    Notes,
    Plans,
    Desks,
    Scenery,
    Sky,
}

impl Section {
    pub const ALL: [Section; 7] =
        [Section::Glance, Section::Clips, Section::Notes, Section::Plans, Section::Desks, Section::Scenery, Section::Sky];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// The lines that are written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    NewTodo,
    NewPlan,
    /// The words of the chosen task.
    Todo,
    Date,
    Minute,
    Memo,
    /// Title and time of the chosen appointment.
    Title,
    When,
}

/// What the buttons beside the details do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Paste,
    Copy,
    Pin,
    Remove,
    Save,
    Done,
    Edit,
    Cancel,
    /// Asks for the weather once more.
    Again,
    LayOut,
    /// Opens the screen that has more of the same.
    Enlarge,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    Rail(Section),
    Gear,
    Power,

    /// A heading at a glance, which leads to its section.
    Head(Section),
    Previous,
    Play,
    Next,
    Seek,
    Outputs,
    Mute,
    Volume,
    /// Programs by the id of their voice.
    VoiceMute(String),
    Voice(String),
    Clip(u64),
    PinClip(u64),
    RemoveClip(u64),
    Todo(u64),
    RemoveTodo(u64),
    /// Leads to the line for a new task.
    WriteTodo,
    WriteMemo,
    Month(i8),
    Day(Date),
    Plan(u64),
    Calendars,
    Destination,

    /// A row of the first column.
    Branch(usize),
    /// A row of the list.
    Entry(u64),
    Tick(u64),
    Line(Line),
    Deed(Deed),
    ClearClips,
    PutAway,
    Record,
    PlayScenery,
    SceneryVolume,
    /// By its place in the scene.
    SoundOn(usize),
    Sound(usize),
    Sleep,
    Duck,
}

/// A part of the sheet that is painted as one and that Tab stops at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Rail,
    Song,
    Voices,
    Clips,
    Notes,
    Month,
    Plans,
    Branches,
    List,
    Details,
    Foot,
}

impl Spot {
    /// The row a small button belongs to, or the spot itself.
    pub fn row(&self) -> Spot {
        match self {
            Spot::PinClip(id) | Spot::RemoveClip(id) => Spot::Clip(*id),
            Spot::RemoveTodo(id) => Spot::Todo(*id),
            other => other.clone(),
        }
    }

    pub fn is_slider(&self) -> bool {
        matches!(self, Spot::Seek | Spot::Volume | Spot::Voice(_) | Spot::SceneryVolume | Spot::Sound(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub spot: Spot,
    pub zone: Zone,
    /// All of it, also what is scrolled out of sight.
    pub area: Rect,
    pub seen: Rect,
}

/// A direction of the arrow keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// The next place from here in a direction. What lies straight ahead comes before what is nearer but beside it.
pub fn next<'a>(places: impl Iterator<Item = &'a Place>, from: Rect, way: Way) -> Option<&'a Place> {
    let score = |to: Rect| -> Option<f32> {
        let (ahead, aside, off) = match way {
            Way::Right => (to.x - from.right(), apart(from.y, from.bottom(), to.y, to.bottom()), to.y - from.y),
            Way::Left => (from.x - to.right(), apart(from.y, from.bottom(), to.y, to.bottom()), to.y - from.y),
            Way::Down => (to.y - from.bottom(), apart(from.x, from.right(), to.x, to.right()), to.x - from.x),
            Way::Up => (from.y - to.bottom(), apart(from.x, from.right(), to.x, to.right()), to.x - from.x),
        };
        // Neighbours may touch or overlap a little.
        (ahead > -6.0).then_some(ahead.max(0.0) + aside * 4.0 + off.abs() * 0.05)
    };
    let scored = places.filter_map(|place| Some((score(place.area)?, place)));
    scored.min_by(|one, other| one.0.total_cmp(&other.0)).map(|(_, place)| place)
}

fn apart(from: f32, until: f32, other_from: f32, other_until: f32) -> f32 {
    (other_from - until).max(from - other_until).max(0.0)
}

/// A list that is longer than its room.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub at: f32,
    pub to: f32,
    pub most: f32,
    pub room: Rect,
    /// Fractions of a row from a precision wheel.
    remainder: f32,
}

impl Scroll {
    /// Tells the room for the rows and how high all of them are.
    pub fn fit(&mut self, room: Rect, whole: f32) {
        (self.room, self.most) = (room, (whole - room.h).max(0.0));
        (self.at, self.to) = (self.at.min(self.most), self.to.min(self.most));
    }

    /// Returns whether there is anything to move.
    pub fn by(&mut self, length: f32) -> bool {
        let to = (self.to + length).clamp(0.0, self.most);
        std::mem::replace(&mut self.to, to) != to
    }

    /// Rest with a whole row at either edge, keeping small touchpad movements between events.
    pub fn by_rows(&mut self, length: f32, pitch: f32) -> bool {
        let distance = length + self.remainder;
        let rows = (distance / pitch).round() * pitch;
        self.remainder = distance - rows;
        self.by(rows)
    }

    /// The first and last visible rows fade, so leave a whole row beside the choice when possible.
    pub fn show_row(&mut self, y: f32, pitch: f32) -> bool {
        let margin = if self.room.h >= 3.0 * pitch { pitch } else { 0.0 };
        let to = self.to.max(y + pitch + margin - self.room.h).min(y - margin).clamp(0.0, self.most);
        self.remainder = 0.0;
        std::mem::replace(&mut self.to, to) != to
    }

    /// Brings a row into sight that lies there without scrolling. The ends of a list fade, so a little more of it.
    pub fn show(&mut self, top: f32, bottom: f32) -> bool {
        const SOFT: f32 = 16.0;
        let to = self.to.max(bottom + SOFT - self.room.bottom()).min(top - SOFT - self.room.y).clamp(0.0, self.most);
        std::mem::replace(&mut self.to, to) != to
    }

    /// Glides on. Returns whether it is still on its way.
    pub fn step(&mut self, seconds: f32) -> bool {
        self.at += (self.to - self.at) * (1.0 - (-seconds * 22.0).exp());
        if (self.to - self.at).abs() < 0.4 {
            self.at = self.to;
        }
        self.at != self.to
    }

    pub fn is_moving(&self) -> bool {
        self.at != self.to
    }

    /// The rows of one height that can be seen.
    pub fn rows(&self, high: f32, count: usize) -> std::ops::Range<usize> {
        let first = (self.at / high).floor().max(0.0) as usize;
        let last = ((self.at + self.room.h) / high).ceil().max(0.0) as usize;
        first.min(count)..last.min(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_straight_ahead_first() {
        let place = |id, x, y| {
            let area = Rect::new(x, y, 100.0, 30.0);
            Place { spot: Spot::Clip(id), zone: Zone::Clips, area, seen: area }
        };
        let places = [place(1, 0.0, 0.0), place(2, 0.0, 40.0), place(3, 160.0, 50.0), place(4, 110.0, 90.0)];
        let from = |index: usize, way| next(places.iter(), places[index].area, way).map(|place| place.spot.clone());
        assert_eq!(from(0, Way::Down), Some(Spot::Clip(2)));
        assert_eq!(from(1, Way::Right), Some(Spot::Clip(3)));
        assert_eq!(from(2, Way::Left), Some(Spot::Clip(2)));
        assert_eq!(from(0, Way::Up), None);
    }

    #[test]
    fn a_list_stops_at_a_row_after_page_and_precision_wheel_moves() {
        let mut list = Scroll::default();
        list.fit(Rect::new(0.0, 64.0, 400.0, 360.0), 72.0 * 40.0);
        assert!(list.show_row(360.0, 40.0));
        assert_eq!(list.to, 80.0);
        for _ in 0..4 {
            list.by_rows(10.0, 40.0);
        }
        while list.step(0.016) {}
        assert_eq!((list.at, list.rows(40.0, 72)), (120.0, 3..12));
        list.show_row(71.0 * 40.0, 40.0);
        assert_eq!(list.to, list.most);
    }

    #[test]
    fn a_list_scrolls_only_as_far_as_it_has_rows() {
        let mut list = Scroll::default();
        list.fit(Rect::new(0.0, 100.0, 50.0, 90.0), 150.0);
        assert!(list.by(500.0) && list.to == 60.0 && !list.by(10.0));
        while list.step(0.016) {}
        assert_eq!((list.at, list.rows(30.0, 5)), (60.0, 2..5));
        assert!(list.show(130.0, 160.0) && list.to == 14.0);
        list.fit(Rect::new(0.0, 100.0, 50.0, 90.0), 80.0);
        assert_eq!((list.at, list.to), (0.0, 0.0));
    }
}
