//! The drawn pictures of desks and what they need. One job at a time looks at the disk or draws, and what changes in the
//! meantime is drawn by the next one.

use super::faces::{self, Board, Face, Kind, SMALL, Seen};
use super::mini::{self, Bar, Order, Piece};
use crate::panel::Cx;
use crate::scenery::Scene;
use crate::state::{Command, State};
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellis_files::api::{Picture, ThumbnailKey};
use tsuta_index::Moment;

/// Photos usually come at once. A picture waits so long for them before it is drawn with empty places.
const PATIENCE: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Desk(u64),
    /// The desk of this moment.
    Present,
    /// A piece of work, counted in its day.
    Work(usize),
    /// The photos below the vine. They are only looked for.
    Leaves,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Large,
    /// Beside the time in the day.
    Snap,
    Tile,
}

/// How large a picture is drawn, in units of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: f32,
    pub radius: f32,
    /// Windows by themselves.
    pub apart: bool,
}

/// Everything known about a subject.
pub struct Sight {
    pub faces: Vec<Face>,
    /// Numbers of those that are drawn, the one in front first.
    pub drawn: Vec<usize>,
    /// For a picture that is 1600 wide.
    pub boards: Vec<Board>,
    pub scene: Scene,
    pub then: Moment,
    looked: bool,
    seen: Vec<Seen>,
    /// Small pictures for rows.
    icons: Vec<Option<ThumbnailKey>>,
    /// Grows with every photo and icon.
    version: usize,
}

impl Sight {
    pub fn new(faces: Vec<Face>, drawn: Vec<usize>, boards: Vec<Board>, scene: Scene, then: Moment) -> Sight {
        Sight { faces, drawn, boards, scene, then, looked: false, seen: Vec::new(), icons: Vec::new(), version: 0 }
    }

    /// Present is inspected again on a worker, even if there was no window event.
    /// Windows can move or change stacking order while this pane is hidden.
    fn still_shows(&self, look: &Look, scene: Scene, then: Moment) -> bool {
        let same_face = |(index, (before, after)): (usize, (&Face, &Face))| {
            // Only a file-backed icon with the same key can stand in for an absent app icon.
            let same_icon =
                before.icon == after.icon || (after.icon.is_none() && self.icons.get(index).is_some_and(Option::is_some));
            same_icon
                && before.window == after.window
                && before.app == after.app
                && before.name == after.name
                && before.kind == after.kind
                && before.path == after.path
                && before.program == after.program
                && before.frame == after.frame
                && before.board == after.board
                && before.minimized == after.minimized
        };
        self.looked
            && self.scene == scene
            && self.then == then
            && self.boards == look.boards
            && self.drawn == look.drawn
            && self.icons == look.icons
            && self.seen == look.seen
            && self.faces.len() == look.faces.len()
            && self.faces.iter().zip(&look.faces).enumerate().all(same_face)
    }

    pub fn is_missing(&self, face: usize) -> bool {
        self.seen.get(face).is_some_and(|seen| seen.missing)
    }

    pub fn icon<'a>(&self, face: usize, state: &'a State) -> Option<&'a Arc<Picture>> {
        let key = self.icons.get(face)?.as_ref()?;
        state.thumbnails.get(key)?.as_ref()
    }
}

/// A picture that is ready, with the version of the sight it shows.
pub struct Drawn {
    pub pieces: Vec<Piece>,
    pub version: usize,
}

#[derive(Default)]
pub struct Pictures {
    sights: HashMap<Subject, Sight>,
    shapes: HashMap<Size, Shape>,
    wanted: Vec<(Subject, Size)>,
    ready: HashMap<(Subject, Size), Drawn>,
    bar: Bar,
    scale: f32,
    busy: bool,
    /// A newer request replaces one that has not started yet.
    check: Option<Sight>,
    /// Pictures are not drawn before.
    patient: Option<Instant>,
    asked: HashSet<ThumbnailKey>,
    /// Results of older jobs are thrown away.
    round: u64,
}

enum Outcome {
    Looked(u64, Vec<(Subject, Look)>, Option<(Scene, Moment)>),
    Drawn(u64, Vec<(Subject, Size, Drawn)>),
}

struct Look {
    faces: Vec<Face>,
    drawn: Vec<usize>,
    boards: Vec<Board>,
    seen: Vec<Seen>,
    icons: Vec<Option<ThumbnailKey>>,
}

impl Pictures {
    /// Forgets everything that was drawn, for another size or theme.
    pub fn begin(&mut self, cx: &Cx) {
        (self.scale, self.bar) = (cx.scale, Bar::of(cx.state));
        self.sights.clear();
        self.shapes.clear();
        self.wanted.clear();
        self.ready.clear();
        self.busy = false;
        self.check = None;
        self.round += 1;
    }

    pub fn shape(&mut self, size: Size, shape: Shape) {
        self.shapes.insert(size, shape);
    }

    /// Asks for a picture. What it shows is only made when it is not known yet.
    pub fn want(&mut self, subject: Subject, size: Size, make: impl FnOnce() -> Sight) {
        self.know(subject, make);
        if !self.wanted.contains(&(subject, size)) {
            self.wanted.push((subject, size));
        }
    }

    pub fn know(&mut self, subject: Subject, make: impl FnOnce() -> Sight) {
        self.sights.entry(subject).or_insert_with(make);
    }

    /// A new pane has already queued its first look. Recheck a retained pane on every opening.
    pub fn revisit(&mut self, make: impl FnOnce() -> Sight) {
        if self.sights.get(&Subject::Present).is_some_and(|sight| sight.looked || self.busy) {
            self.check = Some(make());
        }
    }

    /// These are not needed any more.
    pub fn forget(&mut self, gone: impl Fn(Subject) -> bool) {
        self.sights.retain(|subject, _| !gone(*subject));
        self.wanted.retain(|(subject, _)| !gone(*subject));
        self.ready.retain(|(subject, _), _| !gone(*subject));
    }

    /// Keeps the memory small. Large pictures are quickly drawn again.
    pub fn keep_large(&mut self, kept: Subject) {
        self.wanted.retain(|(subject, size)| *size == Size::Tile || *subject == kept);
        self.ready.retain(|(subject, size), _| *size == Size::Tile || *subject == kept);
    }

    pub fn sight(&self, subject: Subject) -> Option<&Sight> {
        self.sights.get(&subject)
    }

    pub fn ready(&self, subject: Subject, size: Size) -> Option<&Drawn> {
        self.ready.get(&(subject, size))
    }

    /// The desk on screen is the one just saved. Keep its tile visible until
    /// the worker finishes the drawing with the saved positions and time.
    pub fn saved(&mut self, id: u64) {
        if let Some(mut tile) = self.ready.remove(&(Subject::Present, Size::Tile)) {
            tile.version = usize::MAX; // Always replaced by the saved sight, even at version zero.
            self.ready.insert((Subject::Desk(id), Size::Tile), tile);
        }
        self.wanted.retain(|entry| *entry != (Subject::Present, Size::Tile));
    }

    /// Starts the next job when there is something to do.
    pub fn go(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let round = self.round;
        let mut new: Vec<Unseen> = self
            .sights
            .iter()
            .filter(|(_, sight)| !sight.looked)
            .map(|(subject, sight)| (*subject, sight.faces.clone(), sight.drawn.clone(), sight.boards.clone()))
            .collect();
        let current = self.check.take().map(|sight| {
            new.retain(|(subject, ..)| *subject != Subject::Present);
            new.push((Subject::Present, sight.faces, sight.drawn, sight.boards));
            (sight.scene, sight.then)
        });
        if !new.is_empty() {
            self.busy = true;
            cx.orders.work(move || Outcome::Looked(round, new.into_iter().map(look).collect(), current));
            return;
        }
        let is_old = |(subject, size): &&(Subject, Size)| {
            let version = self.sights.get(subject).map(|sight| sight.version);
            version.is_some() && self.ready.get(&(*subject, *size)).map(|drawn| drawn.version) != version
        };
        let old: Vec<(Subject, Size)> = self.wanted.iter().filter(is_old).copied().collect();
        if old.is_empty() {
            return;
        }
        if let Some(until) = self.patient {
            if cx.now < until && self.asked.iter().any(|key| !cx.state.thumbnails.contains_key(key)) {
                cx.orders.wake_at(until);
                return;
            }
            self.patient = None;
        }
        // Deliver the chosen desk and its tile together, ahead of the rest.
        let chosen = next_batch(old);
        let order = |(subject, size): (Subject, Size)| {
            let (sight, shape) = (self.sights.get(&subject)?, self.shapes.get(&size)?);
            let part = shape.width / 1600.0;
            let grown = |board: &Board| {
                let area = board.area;
                let area = tsuta_ui::geometry::Rect::new(area.x * part, area.y * part, area.w * part, area.h * part);
                Board { area, ..*board }
            };
            let order = Order {
                boards: sight.boards.iter().map(grown).collect(),
                faces: sight.drawn.iter().filter_map(|index| sight.faces.get(*index)).cloned().collect(),
                scene: sight.scene,
                bar: self.bar.clone(),
                then: sight.then,
                scale: self.scale,
                radius: shape.radius,
                apart: shape.apart,
            };
            Some(((subject, size, sight.version, sight.drawn.clone()), order))
        };
        let (names, orders): (Vec<_>, Vec<Order>) = chosen.into_iter().filter_map(order).unzip();
        self.busy = true;
        cx.orders.work(move || {
            let painted = mini::paint(&orders).unwrap_or_default();
            // Without a picture there is nothing to show, and trying again would not help.
            let painted = painted.into_iter().map(Some).chain(std::iter::repeat_with(|| None));
            let drawn = |((subject, size, version, numbers), pieces): ((_, _, _, Vec<usize>), Option<Vec<Piece>>)| {
                let mut pieces = pieces.unwrap_or_default();
                pieces.iter_mut().for_each(|piece| piece.face = piece.face.and_then(|face| numbers.get(face).copied()));
                (subject, size, Drawn { pieces, version })
            };
            Outcome::Drawn(round, names.into_iter().zip(painted).map(drawn).collect())
        });
    }

    /// Takes the result of a job. Returns true when there is something new to show.
    pub fn take(&mut self, result: Box<dyn Any + Send>, cx: &mut Cx) -> bool {
        let Ok(outcome) = result.downcast::<Outcome>() else { return false };
        match *outcome {
            Outcome::Looked(round, looks, current) if round == self.round => {
                self.busy = false;
                let mut changed = false;
                for (subject, look) in looks {
                    let Some(sight) = self.sights.get_mut(&subject) else { continue };
                    if subject == Subject::Present
                        && let Some((scene, then)) = current
                    {
                        if self.check.is_some() || sight.still_shows(&look, scene, then) {
                            continue;
                        }
                        (sight.scene, sight.then) = (scene, then);
                        sight.version += 1;
                    }
                    changed = true;
                    (sight.faces, sight.drawn, sight.boards) = (look.faces, look.drawn, look.boards);
                    (sight.seen, sight.icons, sight.looked) = (look.seen, look.icons, true);
                    for (face, seen) in sight.faces.iter_mut().zip(&sight.seen) {
                        face.inside = seen.inside.clone();
                    }
                }
                if !changed {
                    return false;
                }
                self.ask(cx);
                self.fill(cx.state);
                cx.orders.repaint();
                true
            }
            Outcome::Drawn(round, pictures) if round == self.round => {
                self.busy = false;
                for (subject, size, drawn) in pictures {
                    if self.wanted.contains(&(subject, size)) {
                        self.ready.insert((subject, size), drawn);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The list of a screen takes the place of its earlier one, so it always is the whole one.
    fn ask(&mut self, cx: &mut Cx) {
        let of_sight = |sight: &Sight| -> Vec<ThumbnailKey> {
            sight.icons.iter().flatten().cloned().chain(sight.seen.iter().flat_map(|seen| seen.keys.iter().cloned())).collect()
        };
        let keys: HashSet<ThumbnailKey> = self.sights.values().flat_map(of_sight).collect();
        if keys == self.asked {
            return;
        }
        if keys.iter().any(|key| !self.asked.contains(key)) {
            self.patient = Some(cx.now + PATIENCE);
        }
        self.asked.clone_from(&keys);
        cx.send(Command::Thumbnails(keys.into_iter().collect()));
    }

    /// Hands out what arrived. Returns whether anything did.
    fn fill(&mut self, state: &State) -> bool {
        let mut some = false;
        for sight in self.sights.values_mut() {
            let mut grown = false;
            for ((face, seen), icon) in sight.faces.iter_mut().zip(&sight.seen).zip(&sight.icons) {
                for key in &seen.keys {
                    if let Some(Some(photo)) = state.thumbnails.get(key)
                        && face.photo(&key.path).is_none()
                    {
                        face.photos.push((key.path.clone(), photo.clone()));
                        grown = true;
                    }
                }
                let program = icon.as_ref().filter(|icon| Some(&icon.path) == face.program.as_ref());
                if face.icon.is_none()
                    && let Some(Some(picture)) = program.and_then(|key| state.thumbnails.get(key))
                {
                    face.icon = Some(picture.clone());
                    grown = true;
                }
            }
            sight.version += usize::from(grown);
            some |= grown;
        }
        some
    }

    pub fn photos_came(&mut self, cx: &mut Cx) -> bool {
        // Small pictures of rows are not part of a drawn one, so the rows are always painted again.
        self.fill(cx.state);
        !self.asked.is_empty()
    }

    pub fn icons_came(&mut self, cx: &mut Cx) {
        for sight in self.sights.values_mut() {
            for face in sight.faces.iter_mut().filter(|face| face.icon.is_none()) {
                face.icon = cx.state.icon(&face.app).cloned();
                sight.version += usize::from(face.icon.is_some());
            }
        }
    }
}

fn next_batch(mut old: Vec<(Subject, Size)>) -> Vec<(Subject, Size)> {
    if let Some(&(first, size)) = old.iter().find(|(_, size)| *size != Size::Tile) {
        old.retain(|&(subject, wanted)| subject == first && (wanted == size || wanted == Size::Tile));
    }
    old
}

type Unseen = (Subject, Vec<Face>, Vec<usize>, Vec<Board>);

/// Runs on a worker, because a disk may have to wake up.
fn look((subject, mut faces, mut drawn, mut boards): Unseen) -> (Subject, Look) {
    if subject == Subject::Present
        && let Some(standing) = faces::stand(&mut faces)
    {
        (boards, drawn) = standing;
    }
    let is_drawn = |index: usize| drawn.contains(&index);
    let seen = |(index, face): (usize, &Face)| {
        if is_drawn(index) {
            return face.look();
        }
        let missing =
            face.path.as_deref().is_some_and(|path| faces::is_near(path) && !path.exists() && !super::sample::holds(path));
        Seen { missing, ..Seen::default() }
    };
    let icon = |face: &Face| {
        let photo = face.path.as_ref().filter(|_| face.kind == Kind::Photo);
        let program: Option<&PathBuf> = face.program.as_ref().filter(|path| face.icon.is_none() && path.is_absolute());
        let path = photo.or(program).filter(|path| super::sample::holds(path) || faces::is_near(path))?;
        faces::key_of(path, SMALL)
    };
    let (seen, icons) = (faces.iter().enumerate().map(seen).collect(), faces.iter().map(icon).collect());
    (subject, Look { faces, drawn, boards, seen, icons })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_desk_has_its_tile_before_the_saved_drawing_arrives() {
        let mut pictures = Pictures::default();
        let current = (Subject::Present, Size::Tile);
        let tile = (Subject::Desk(3), Size::Tile);
        let other = (Subject::Desk(1), Size::Tile);
        let large = (Subject::Present, Size::Large);
        pictures.wanted = vec![other, large, current];
        assert_eq!(next_batch(pictures.wanted.clone()), [large, current]);
        let picture = Arc::new(Picture { width: 1, height: 1, pixels: vec![255; 4] });
        let piece = Piece { picture: picture.clone(), face: None, area: tsuta_ui::geometry::Rect::new(0.0, 0.0, 1.0, 1.0) };
        pictures.ready.insert(current, Drawn { pieces: vec![piece], version: 0 });
        pictures.keep_large(Subject::Desk(1));
        pictures.saved(3);
        pictures.keep_large(tile.0);
        assert!(!pictures.wanted.contains(&current));
        let preview = pictures.ready(tile.0, tile.1).unwrap();
        assert!(Arc::ptr_eq(&preview.pieces[0].picture, &picture));
        assert_ne!(preview.version, 0, "the first saved picture must replace the preview");
        let large = (tile.0, Size::Large);
        assert_eq!(next_batch(vec![other, large, tile]), [large, tile]);
    }

    #[test]
    fn a_picture_matches_only_the_same_view_of_the_same_windows() {
        let when = Moment { date: tsuta_index::Date::new(2026, 4, 2).unwrap(), minute: 500 };
        let windows = vec![Face { window: 1, ..Face::default() }, Face { window: 2, ..Face::default() }];
        let mut sight = Sight::new(windows, vec![0, 1], vec![Board::default()], Scene::Hill, when);
        sight.seen = vec![Seen::default(); 2];
        sight.icons = vec![None; 2];
        sight.looked = true;
        let mut current = Look {
            faces: sight.faces.clone(),
            boards: sight.boards.clone(),
            drawn: sight.drawn.clone(),
            seen: sight.seen.clone(),
            icons: sight.icons.clone(),
        };
        let same = |look: &Look| sight.still_shows(look, Scene::Hill, when);
        assert!(same(&current));
        assert!(!sight.still_shows(&current, Scene::Crossing, when));
        assert!(!sight.still_shows(&current, Scene::Hill, Moment { minute: 501, ..when }));
        current.boards[0].area.x = 10.0;
        assert!(!same(&current));
        current.boards[0].area.x = 0.0;
        current.drawn.swap(0, 1);
        assert!(!same(&current));
        current.drawn.swap(0, 1);
        current.faces[0].frame.w = 10.0;
        assert!(!same(&current));
        current.faces[0].frame.w = 0.0;
        current.faces[0].window = 3;
        assert!(!same(&current));
        current.faces[0].window = 1;
        current.faces[0].minimized = true;
        assert!(!same(&current));
        current.faces[0].minimized = false;
        assert!(same(&current));
        current.faces[0].icon = Some(Arc::new(Picture { width: 1, height: 1, pixels: vec![0; 4] }));
        assert!(!same(&current));
        current.faces[0].icon = None;
        current.faces[0].name.push('x');
        assert!(!same(&current));
    }
}
