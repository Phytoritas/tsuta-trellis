//! What takes the room in a folder, as a list and as a map of tiles.

use crate::app::App;
use crate::app::Subject;
use crate::geometry::{Glide, Rect};
use crate::model::{Selection, same_path};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Instant;
use trellis_files::api::{Entry, FileTime, FolderTotals, Listing, WeighId};

/// So many folders and files get a tile of their own. The others share one.
const MOST: usize = 48;
/// Whatever takes less than this part of the whole would be no more than a line.
const LEAST: f64 = 0.0015;

/// The count of a folder. It grows while everything below is read.
pub struct Weighing {
    pub id: WeighId,
    pub since: Instant,
    pub complete: bool,
    /// For every folder in it. An empty name stands for what lies in the folder itself.
    totals: HashMap<OsString, FolderTotals>,
    /// What takes the room, the largest first.
    pub parts: Vec<Part>,
    /// Where the tiles were laid out last.
    area: Rect,
    changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// The files of the folder, when only their sum is known.
    Files,
    /// Everything too small for a tile of its own.
    Rest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: OsString,
    pub kind: Kind,
    pub bytes: u64,
    /// How many files are in a folder, or how many folders and files share this part.
    pub count: u64,
    /// Left, top, width and height of the tile.
    place: [Glide; 4],
}

impl Part {
    fn new(name: &OsStr, kind: Kind, bytes: u64, count: u64) -> Part {
        Part { name: name.to_owned(), kind, bytes, count, place: Default::default() }
    }

    fn file(entry: &Entry) -> Part {
        Part::new(&entry.name, Kind::File, entry.size, 1)
    }

    pub fn tile(&self) -> Rect {
        let [x, y, w, h] = self.place.map(|side| side.at as f32);
        Rect::new(x, y, w, h)
    }

    /// Whether a click leads to it.
    pub fn leads(&self) -> bool {
        matches!(self.kind, Kind::Folder | Kind::File)
    }
}

impl Weighing {
    pub fn new(id: WeighId, now: Instant) -> Weighing {
        Weighing {
            id,
            since: now,
            complete: false,
            totals: HashMap::new(),
            parts: Vec::new(),
            area: Rect::default(),
            changed: false,
        }
    }

    /// Everything together.
    pub fn total(&self) -> FolderTotals {
        let mut sum = FolderTotals { complete: self.complete, ..Default::default() };
        for part in self.totals.values() {
            sum.folders += part.folders;
            sum.files += part.files;
            sum.bytes = sum.bytes.saturating_add(part.bytes);
        }
        sum
    }

    /// Takes over new totals. The listing names the files of the folder.
    fn receive(&mut self, changed: Vec<(OsString, FolderTotals)>, complete: bool, listing: Option<&Listing>) {
        self.totals.extend(changed);
        self.complete = complete;
        let folders = self.totals.iter().filter(|(name, totals)| !name.is_empty() && totals.bytes > 0);
        let mut parts: Vec<Part> =
            folders.map(|(name, totals)| Part::new(name, Kind::Folder, totals.bytes, totals.files)).collect();
        let mut small: Vec<(u64, u64)> = Vec::new();
        let own = self.totals.get(OsStr::new("")).copied().unwrap_or_default();
        match listing {
            Some(listing) => {
                let files = listing.entries.iter().filter(|entry| !entry.folder && entry.size > 0);
                let mut files: Vec<&Entry> = files.collect();
                files.sort_unstable_by_key(|entry| Reverse(entry.size));
                parts.extend(files.iter().take(MOST).map(|entry| Part::file(entry)));
                small.extend(files.iter().skip(MOST).map(|entry| (entry.size, 1)));
                // Hidden files are counted, although the list leaves them out.
                let hidden = (own.bytes.saturating_sub(listing.bytes), own.files.saturating_sub(listing.files as u64));
                small.extend(Some(hidden).filter(|hidden| hidden.0 > 0));
            }
            None if own.bytes > 0 => parts.push(Part::new(OsStr::new(""), Kind::Files, own.bytes, own.files)),
            None => {}
        }
        parts.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        let least = (self.total().bytes as f64 * LEAST) as u64;
        let own = parts.iter().take(MOST).take_while(|part| part.bytes > least).count();
        small.extend(parts.drain(own..).map(|part| (part.bytes, 1)));
        if !small.is_empty() {
            let (bytes, count) = small.iter().fold((0u64, 0), |sum, part| (sum.0.saturating_add(part.0), sum.1 + part.1));
            let place = parts.partition_point(|part| part.bytes >= bytes);
            parts.insert(place, Part::new(OsStr::new(""), Kind::Rest, bytes, count));
        }
        for part in &mut parts {
            if let Some(before) = self.parts.iter().find(|before| before.kind == part.kind && before.name == part.name) {
                part.place = before.place;
            }
        }
        self.parts = parts;
        self.changed = true;
    }

    /// Gives every part its tile. Tiles glide to a new place, unless the whole map became larger or smaller.
    pub fn lay_out(&mut self, area: Rect) {
        let glides = self.area == area;
        if glides && !self.changed {
            return;
        }
        (self.area, self.changed) = (area, false);
        let sizes: Vec<f64> = self.parts.iter().map(|part| part.bytes as f64).collect();
        for (part, tile) in self.parts.iter_mut().zip(tiles(&sizes, area)) {
            let is_new = part.place[2].to == 0.0;
            let goal = [tile.x, tile.y, tile.w, tile.h].map(f64::from);
            for (side, to) in part.place.iter_mut().zip(goal) {
                *side = if glides && !is_new { Glide { to, ..*side } } else { Glide::still(to) };
            }
        }
    }

    pub fn step(&mut self, seconds: f64) -> bool {
        let mut moving = false;
        for side in self.parts.iter_mut().flat_map(|part| &mut part.place) {
            moving |= side.step(seconds, 13.0, 0.25);
        }
        moving
    }
}

/// Divides an area into one tile for each size, as close to squares as they get. The sizes fall and none is zero.
/// Rows of tiles fill the shorter side one after the other (Bruls, Huizing and van Wijk, 2000).
fn tiles(sizes: &[f64], area: Rect) -> Vec<Rect> {
    let sum: f64 = sizes.iter().sum();
    let scale = f64::from(area.w.max(0.0)) * f64::from(area.h.max(0.0)) / sum.max(f64::MIN_POSITIVE);
    let (mut x, mut y, mut w, mut h) = (f64::from(area.x), f64::from(area.y), f64::from(area.w), f64::from(area.h));
    let mut rest: Vec<f64> = sizes.iter().map(|size| size * scale).collect();
    let mut tiles = Vec::with_capacity(rest.len());
    while !rest.is_empty() {
        let side = w.min(h).max(1e-6);
        // How far the longest tile of a row is from a square.
        let worst = |row: f64, most: f64, least: f64| (side * side * most / (row * row)).max(row * row / (side * side * least));
        let (most, mut row, mut count) = (rest[0], rest[0], 1);
        while count < rest.len() && worst(row + rest[count], most, rest[count]) <= worst(row, most, rest[count - 1]) {
            row += rest[count];
            count += 1;
        }
        let depth = row / side;
        let mut along = 0.0;
        for size in rest.drain(..count) {
            let length = size / depth;
            let tile = if w >= h { (x, y + along, depth, length) } else { (x + along, y, length, depth) };
            tiles.push(Rect::new(tile.0 as f32, tile.1 as f32, tile.2 as f32, tile.3 as f32));
            along += length;
        }
        if w >= h {
            (x, w) = (x + depth, w - depth);
        } else {
            (y, h) = (y + depth, h - depth);
        }
    }
    tiles
}

impl App {
    /// Opens the map of what takes the room in a folder, whether the folder is in a list or not.
    pub fn show_map(&mut self, folder: &Path) {
        let since = self.large.unwrap_or(self.now);
        if self.subject.path != folder {
            let pane = self.tab().active;
            let shown = self.pane().columns.iter().position(|column| same_path(&column.path, folder));
            match shown.filter(|column| *column > 0 && self.found().is_none()) {
                Some(column) => self.choose_open_folder(pane, column - 1),
                None => self.go_to_path(folder),
            }
        }
        if !same_path(&self.subject.path, folder) {
            // The open folder stands for itself while nothing in it is chosen.
            let mut path = folder.to_owned();
            if let Some(column) = self.pane_mut().column_mut() {
                column.selection = Selection::default();
                path = column.path.clone();
            }
            let entry = Entry {
                name: self.label(folder, true).into(),
                folder: true,
                size: 0,
                modified: FileTime::default(),
                created: FileTime::default(),
                attributes: 0,
                hidden: false,
                link: false,
                online_only: false,
            };
            self.subject = Subject { path, entry: Some(entry), ..Subject::default() };
        }
        self.large = Some(since);
        self.ask_preview();
        self.dirty = true;
    }

    /// The folder on the map, as long as its content is in sight.
    pub fn mapped(&self) -> Option<(PathBuf, Entry)> {
        let subject = &self.subject;
        let entry = subject.entry.as_ref().filter(|entry| entry.folder && self.large.is_some())?;
        let shown = self.pane().columns.iter().any(|column| column.path == subject.path);
        (shown && self.found().is_none()).then(|| (subject.path.clone(), entry.clone()))
    }

    /// Counts what takes the room in the chosen folder.
    pub fn weigh(&mut self) {
        if self.subject.entry.as_ref().is_some_and(|entry| entry.folder) {
            let id = self.engine.files.weigh(&self.subject.path);
            self.subject.weighing = Some(Weighing::new(id, self.now));
            self.dirty = true;
        }
    }

    pub fn weighed(&mut self, id: WeighId, changed: Vec<(OsString, FolderTotals)>, complete: bool) {
        let columns = self.pane().columns.iter();
        let listing = columns.filter(|column| column.path == self.subject.path).find_map(|column| column.listing.clone());
        if let Some(weighing) = self.subject.weighing.as_mut().filter(|weighing| weighing.id == id) {
            weighing.receive(changed, complete, listing.as_deref());
        }
    }

    /// The list of a folder came or changed. It names the files for the map.
    pub fn listed(&mut self, folder: &Path) {
        let weighing = self.subject.weighing.as_ref().filter(|_| self.subject.path == folder);
        if let Some((id, complete)) = weighing.map(|weighing| (weighing.id, weighing.complete)) {
            self.weighed(id, Vec::new(), complete);
        }
    }

    /// Goes to a part of the folder that was weighed. When that is a folder, it is weighed as well.
    pub fn enter_part(&mut self, index: usize) {
        let parts = self.subject.weighing.as_ref().map(|weighing| &weighing.parts);
        let Some(part) = parts.and_then(|parts| parts.get(index)).filter(|part| part.leads()) else {
            return;
        };
        let (name, kind, folder) = (part.name.clone(), part.kind, self.subject.path.clone());
        let (pane, row_height) = (self.tab().active, self.row_height());
        let columns = &mut self.pane_mut().columns;
        let column = columns.iter().position(|column| column.path == folder);
        let row = column.and_then(|column| columns[column].row_named(&name));
        match (column, row) {
            (Some(column), Some(row)) => {
                columns[column].selection.only(row);
                columns[column].show_row(row, row_height);
                self.follow_choice(pane, column);
                self.weigh();
            }
            // No list shows it, because it is hidden.
            _ if kind == Kind::Folder => self.show_map(&folder.join(name)),
            _ => {
                self.go_to_path(&folder);
                self.reveal_in(pane, &[folder.join(name)], false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(bytes: u64, files: u64) -> FolderTotals {
        FolderTotals { bytes, files, folders: 0, complete: true }
    }

    #[test]
    fn tiles_fill_the_area_and_show_the_sizes() {
        let area = Rect::new(10.0, 20.0, 600.0, 400.0);
        let sizes = [600.0, 600.0, 400.0, 300.0, 200.0, 200.0, 100.0];
        let tiles = tiles(&sizes, area);
        let sum: f64 = sizes.iter().sum();
        for (tile, size) in tiles.iter().zip(sizes) {
            let part = f64::from(tile.w * tile.h) / (600.0 * 400.0);
            assert!((part - size / sum).abs() < 0.001, "{tile:?}");
            assert!(tile.x >= 9.99 && tile.y >= 19.99 && tile.right() <= 610.01 && tile.bottom() <= 420.01, "{tile:?}");
            assert!(tile.w.max(tile.h) / tile.w.min(tile.h) < 3.0, "{tile:?}");
        }
        for (index, tile) in tiles.iter().enumerate() {
            for other in &tiles[..index] {
                let shared = tile.overlap(*other);
                assert!(shared.w.min(shared.h) < 0.01, "{tile:?} {other:?}");
            }
        }
    }

    #[test]
    fn sizes_far_apart_still_get_tiles() {
        let sizes: Vec<f64> = (0..48).map(|step| 0.5f64.powi(step) * 1e15).collect();
        for tile in tiles(&sizes, Rect::new(0.0, 0.0, 300.0, 200.0)) {
            assert!([tile.x, tile.y, tile.w, tile.h].iter().all(|side| side.is_finite()), "{tile:?}");
        }
        assert!(tiles(&[], Rect::default()).is_empty());
    }

    #[test]
    fn small_parts_share_a_tile_and_nothing_is_lost() {
        let mut weighing = Weighing::new(WeighId(1), Instant::now());
        let mut all: Vec<(OsString, FolderTotals)> =
            (0..200).map(|index| (format!("folder {index}").into(), totals(1_000 + index, 2))).collect();
        all.push(("large".into(), totals(1_000_000, 9)));
        all.push(("tiny".into(), totals(1, 1)));
        all.push(("empty".into(), totals(0, 0)));
        all.push((OsString::new(), totals(500_000, 7)));
        let sum: u64 = all.iter().map(|(_, totals)| totals.bytes).sum();
        weighing.receive(all, true, None);
        assert_eq!(weighing.parts.iter().map(|part| part.bytes).sum::<u64>(), sum);
        assert_eq!((weighing.parts[0].name.to_str(), weighing.parts[0].count), (Some("large"), 9));
        assert_eq!((weighing.parts[1].kind, weighing.parts[1].count), (Kind::Files, 7));
        assert!(weighing.parts.len() <= MOST + 1);
        let rest = weighing.parts.iter().find(|part| part.kind == Kind::Rest).unwrap();
        assert_eq!(rest.count as usize, 203 - (weighing.parts.len() - 1));
        assert!(weighing.parts.is_sorted_by_key(|part| Reverse(part.bytes)));
        assert_eq!(weighing.total(), FolderTotals { bytes: sum, files: 417, folders: 0, complete: true });
    }
}
