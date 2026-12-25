//! Where everything on the sheet lies. Painting, pointer, keys and names all go by the same places.

use super::layout::*;
use tsuta_index::Date;
use tsuta_ui::geometry::Rect;
use tsuta_ui::wave::Wave;

/// Something that can be pressed or reached with the keys.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    City,
    /// Asks for the weather once more.
    Again,
    Hour(usize),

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
    ClearClips,

    Todo(u64),
    RemoveTodo(u64),
    NewTodo,

    /// The name of the month, which leads back to today.
    Today,
    Month(i8),
    Day(Date),
    Plan(u64),
    RemovePlan(u64),
    NewPlan,

    Handle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Weather,
    Music,
    Clips,
    Notes,
    Calendar,
}

impl Section {
    pub const ALL: [Section; 5] = [Section::Weather, Section::Music, Section::Clips, Section::Notes, Section::Calendar];
}

impl Spot {
    /// None for the handle, which belongs to the whole sheet.
    pub fn section(&self) -> Option<Section> {
        Some(match self {
            Spot::City | Spot::Again | Spot::Hour(_) => Section::Weather,
            Spot::Previous | Spot::Play | Spot::Next | Spot::Seek | Spot::Outputs => Section::Music,
            Spot::Mute | Spot::Volume | Spot::VoiceMute(_) | Spot::Voice(_) => Section::Music,
            Spot::Clip(_) | Spot::PinClip(_) | Spot::RemoveClip(_) | Spot::ClearClips => Section::Clips,
            Spot::Todo(_) | Spot::RemoveTodo(_) | Spot::NewTodo => Section::Notes,
            Spot::Today | Spot::Month(_) | Spot::Day(_) => Section::Calendar,
            Spot::Plan(_) | Spot::RemovePlan(_) | Spot::NewPlan => Section::Calendar,
            Spot::Handle => return None,
        })
    }

    /// The row a small button belongs to, or the spot itself.
    pub fn row(&self) -> Spot {
        match self {
            Spot::PinClip(id) | Spot::RemoveClip(id) => Spot::Clip(*id),
            Spot::RemoveTodo(id) => Spot::Todo(*id),
            Spot::RemovePlan(id) => Spot::Plan(*id),
            other => other.clone(),
        }
    }

    pub fn is_slider(&self) -> bool {
        matches!(self, Spot::Seek | Spot::Volume | Spot::Voice(_))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub spot: Spot,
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
pub fn next(places: &[Place], from: Rect, way: Way) -> Option<&Place> {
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
    let scored = places.iter().filter_map(|place| Some((score(place.area)?, place)));
    scored.min_by(|one, other| one.0.total_cmp(&other.0)).map(|(_, place)| place)
}

fn apart(from: f32, until: f32, other_from: f32, other_until: f32) -> f32 {
    (other_from - until).max(from - other_until).max(0.0)
}

/// The columns, each from its heading down to where the edge of the sheet comes too close.
pub fn columns(wave: &Wave) -> [Rect; 5] {
    let whole: f32 = WIDTHS.iter().sum();
    let wide = ((wave.width - 1280.0) / 320.0).clamp(0.0, 1.0);
    let between = |(narrow, usual): (f32, f32)| narrow + (usual - narrow) * wide;
    let (mut margin, mut gap) = (between(MARGIN), between(GAP));
    let grown = (wave.width - margin * 2.0 - gap * 4.0) / whole;
    let factor = grown.clamp(0.5, WIDEST);
    // On a very wide screen the rest goes between the columns.
    let rest = (grown - factor).max(0.0) * whole / 6.0;
    (margin, gap) = (margin + rest, gap + rest);
    let top = wave.bar + ABOVE;
    let mut x = margin;
    WIDTHS.map(|width| {
        let width = (width * factor).round();
        let (from, step) = (x - OUT, (width + OUT * 2.0) / 12.0);
        let edge = (0..=12).map(|index| wave.height_at((from + step * index as f32).clamp(0.0, wave.width), 1.0));
        let column = Rect::new(x.round(), top, width, edge.fold(f32::MAX, f32::min) - FOOT - top);
        x += width + gap;
        column
    })
}

/// A list that is longer than its room.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    pub at: f32,
    pub to: f32,
    pub most: f32,
    pub room: Rect,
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

    /// Brings a row into sight that lies there without scrolling.
    pub fn show(&mut self, top: f32, bottom: f32) -> bool {
        let to = self.to.max(bottom - self.room.bottom()).min(top - self.room.y).clamp(0.0, self.most);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(width: f32) -> Wave {
        Wave { width, bar: 44.0, lowest: LOWEST }
    }

    #[test]
    fn columns_fill_the_usual_screen() {
        let columns = columns(&wave(1600.0));
        assert!(columns[0].x >= MARGIN.1 && (columns[4].right() + columns[0].x - 1600.0).abs() < 3.0, "{columns:?}");
        // Everything of the weather lies above the edge.
        assert!(columns.iter().all(|column| column.y == 44.0 + ABOVE), "{columns:?}");
        assert!(columns[0].bottom() > columns[0].y + HOURS + HOUR_NAME, "{columns:?}");
    }

    #[test]
    fn columns_stay_on_every_screen() {
        for width in [1080.0, 1280.0, 1440.0, 1707.0, 1920.0, 2560.0, 3840.0] {
            let columns = columns(&wave(width));
            assert!(columns.windows(2).all(|pair| pair[0].right() + OUT * 2.0 < pair[1].x), "{width} {columns:?}");
            assert!(columns[0].x >= OUT && columns[4].right() <= width - OUT, "{width} {columns:?}");
        }
    }

    #[test]
    fn arrows_go_straight_ahead_first() {
        let place = |id, x, y| {
            let area = Rect::new(x, y, 100.0, 30.0);
            Place { spot: Spot::Clip(id), area, seen: area }
        };
        let places = [place(1, 0.0, 0.0), place(2, 0.0, 40.0), place(3, 160.0, 50.0), place(4, 110.0, 90.0)];
        let from = |index: usize, way| next(&places, places[index].area, way).map(|place| place.spot.clone());
        assert_eq!(from(0, Way::Down), Some(Spot::Clip(2)));
        assert_eq!(from(1, Way::Right), Some(Spot::Clip(3)));
        assert_eq!(from(2, Way::Left), Some(Spot::Clip(2)));
        assert_eq!(from(0, Way::Up), None);
    }

    #[test]
    fn a_list_scrolls_only_as_far_as_it_has_rows() {
        let mut list = Scroll::default();
        list.fit(Rect::new(0.0, 100.0, 50.0, 90.0), 150.0);
        assert!(list.by(500.0) && list.to == 60.0 && !list.by(10.0));
        while list.step(0.016) {}
        assert_eq!(list.at, 60.0);
        assert!(list.show(110.0, 140.0) && list.to == 10.0);
        list.fit(Rect::new(0.0, 100.0, 50.0, 90.0), 80.0);
        assert_eq!((list.at, list.to), (0.0, 0.0));
    }
}
