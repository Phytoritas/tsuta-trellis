//! Names with a colour that files and folders carry. Trellis keeps them in a list of its own and never
//! writes to the files.

use crate::app::*;
use crate::geometry::{Color, Point};
use crate::icons::Icon;
use crate::model::{Column, Selection};
use crate::store::Store;
use crate::text_field::TextField;
use crate::ways::{Ways, key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use trellis_actions::api::{ActionId, ActionKind, ActionState, ActionStatus};
use trellis_files::api::DriveKind;
use trellis_words::words;

pub const FILE: &str = "tags.json";
/// So many actions can be taken back at most.
const ACTIONS: usize = 64;

/// Red, orange, yellow, green, blue, violet and grey.
pub const COLORS: [Color; 7] = [
    Color::rgb(0xE5534B),
    Color::rgb(0xF08A24),
    Color::rgb(0xF2B90F),
    Color::rgb(0x35A765),
    Color::rgb(0x3B8EEA),
    Color::rgb(0x9A6BE0),
    Color::rgb(0x8A9791),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: u32,
    pub name: String,
    /// Place in the row of colours.
    pub color: usize,
}

impl Tag {
    pub fn shade(&self) -> Color {
        COLORS[self.color % COLORS.len()]
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    tags: Vec<Tag>,
    files: BTreeMap<String, Vec<u32>>,
}

/// Something that carries tags.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tagged {
    path: String,
    tags: Vec<u32>,
}

/// The tags of a place before an action, and those that arrived there with it.
#[derive(Clone, Default)]
struct Met {
    path: PathBuf,
    before: Vec<u32>,
    /// Where from, and which.
    brought: Vec<(PathBuf, Vec<u32>)>,
}

impl Met {
    fn brought_by(&self, from: &Path) -> Option<&Vec<u32>> {
        self.brought.iter().find(|(path, _)| key(path) == key(from)).map(|(_, tags)| tags)
    }
}

/// A tag that was deleted, with its place among the others and everything that carried it.
pub struct Removed {
    tag: Tag,
    place: usize,
    paths: Vec<PathBuf>,
}

#[derive(Clone, Default)]
pub struct Tags {
    pub(crate) revision: u64,
    /// In the order they were made.
    pub known: Vec<Tag>,
    /// Numbers are not used twice before the next start.
    last_id: u32,
    /// Found by the path in lower case.
    files: HashMap<String, Tagged>,
    /// What taking back an action needs, for the places where something arrived.
    met: BTreeMap<u64, HashMap<String, Met>>,
    changed: bool,
}

impl Tags {
    pub fn load(store: &mut Store) -> Tags {
        Tags::from(store.read(FILE).unwrap_or_default())
    }

    fn from(saved: Saved) -> Tags {
        // Whatever numbers the file has, they are counted anew, and those of no tag are left out.
        let mut numbers = HashMap::new();
        let mut known = Vec::new();
        for (id, tag) in (1..).zip(saved.tags) {
            numbers.entry(tag.id).or_insert(id);
            known.push(Tag { id, ..tag });
        }
        let files = saved.files.into_iter().filter_map(|(path, tags)| {
            let tags: Vec<u32> = tags.iter().filter_map(|id| numbers.get(id).copied()).collect();
            (!tags.is_empty()).then(|| (key(Path::new(&path)), Tagged { path, tags }))
        });
        Tags { last_id: known.len() as u32, files: files.collect(), known, ..Tags::default() }
    }

    fn saved(&self) -> Saved {
        let files = self.files.values().map(|tagged| (tagged.path.clone(), tagged.tags.clone()));
        Saved { tags: self.known.clone(), files: files.collect() }
    }

    /// Writes the list when it is no longer the one from the start. This also makes up for an attempt that
    /// failed.
    pub fn keep(&self, store: &Store) {
        if self.changed {
            store.write(FILE, self.saved());
        }
    }

    pub fn get(&self, id: u32) -> Option<&Tag> {
        self.known.iter().find(|tag| tag.id == id)
    }

    pub fn named(&self, name: &str) -> Option<u32> {
        self.known.iter().find(|tag| tag.name.to_lowercase() == name.to_lowercase()).map(|tag| tag.id)
    }

    /// The tags of a file, in the order they were made.
    fn of(&self, path: &Path) -> Vec<Tag> {
        if self.files.is_empty() {
            return Vec::new();
        }
        let carried = self.files.get(&key(path)).map_or(&[][..], |tagged| &tagged.tags);
        self.known.iter().filter(|tag| carried.contains(&tag.id)).cloned().collect()
    }

    fn carries(&self, path: &Path, id: u32) -> bool {
        self.files.get(&key(path)).is_some_and(|tagged| tagged.tags.contains(&id))
    }

    /// Everything that carries a tag, ordered by path.
    fn with(&self, id: u32) -> Vec<PathBuf> {
        let mut found: Vec<_> = self.files.iter().filter(|(_, tagged)| tagged.tags.contains(&id)).collect();
        found.sort_by_key(|(key, _)| *key);
        found.into_iter().map(|(_, tagged)| PathBuf::from(&tagged.path)).collect()
    }

    /// The largest number of tags on anything directly in the folder.
    fn most_in(&self, folder: &Path) -> usize {
        let folder = key(folder) + "\\";
        let inside = |path: &String| path.strip_prefix(&folder).is_some_and(|name| !name.contains('\\'));
        self.files.iter().filter(|(path, _)| inside(path)).map(|(_, tagged)| tagged.tags.len()).max().unwrap_or(0)
    }

    /// The first colour no tag has yet, beginning with yellow.
    fn free_color(&self) -> usize {
        let mut colors = (0..COLORS.len()).map(|step| (step + 2) % COLORS.len());
        let free = colors.find(|color| self.known.iter().all(|tag| tag.color != *color));
        free.unwrap_or((self.known.len() + 2) % COLORS.len())
    }

    /// Makes a tag, or finds the one that has this name already.
    fn add(&mut self, name: &str, color: usize) -> u32 {
        if let Some(id) = self.named(name) {
            return id;
        }
        self.last_id += 1;
        self.known.push(Tag { id: self.last_id, name: name.to_owned(), color });
        self.last_id
    }

    fn put(&mut self, id: u32, path: &Path, on: bool) {
        let key = key(path);
        if on {
            let empty = || Tagged { path: path.to_string_lossy().into_owned(), tags: Vec::new() };
            let tagged = self.files.entry(key).or_insert_with(empty);
            if !tagged.tags.contains(&id) {
                tagged.tags.push(id);
            }
        } else if let Some(tagged) = self.files.get_mut(&key) {
            tagged.tags.retain(|tag| *tag != id);
            if tagged.tags.is_empty() {
                self.files.remove(&key);
            }
        }
    }

    /// Takes a tag away from everything and forgets it.
    fn remove(&mut self, id: u32) -> Option<Removed> {
        let place = self.known.iter().position(|tag| tag.id == id)?;
        let paths = self.with(id);
        paths.iter().for_each(|path| self.put(id, path, false));
        Some(Removed { tag: self.known.remove(place), place, paths })
    }

    /// Brings a deleted tag back to its place. One that got the same name since then takes over its files.
    fn restore(&mut self, removed: Removed) {
        let Removed { tag, place, paths } = removed;
        let id = self.named(&tag.name).unwrap_or(tag.id);
        if id == tag.id {
            self.known.insert(place.min(self.known.len()), tag);
        }
        paths.iter().for_each(|path| self.put(id, path, true));
    }

    /// Keeps up with what moved or was copied, together with everything below it. A place keeps its tags
    /// when something else arrives there. Returns whether a tag was concerned.
    fn follow(&mut self, action: ActionId, ways: &Ways, copied: bool) -> bool {
        if self.files.is_empty() || ways.is_empty() {
            return false;
        }
        let mut arrived = Vec::new();
        self.files.retain(|_, tagged| {
            let from = PathBuf::from(&tagged.path);
            let ends = ways.ends(&from);
            let stays = copied || ends.is_empty() || ways.is_split(&from);
            arrived.extend(ends.into_iter().map(|to| (from.clone(), to, tagged.tags.clone())));
            stays
        });
        let there = self.files.iter().filter(|(_, tagged)| ways.reach(Path::new(&tagged.path)));
        let before = |tagged: &Tagged| Met { path: (&tagged.path).into(), before: tagged.tags.clone(), ..Met::default() };
        let mut met: HashMap<String, Met> = there.map(|(place, tagged)| (place.clone(), before(tagged))).collect();
        let concerned = !arrived.is_empty();
        for (from, to, tags) in arrived {
            tags.iter().for_each(|id| self.put(*id, &to, true));
            met.entry(key(&to)).or_insert_with(|| Met { path: to, ..Met::default() }).brought.push((from, tags));
        }
        if !met.is_empty() {
            self.met.insert(action.0, met);
            if self.met.len() > ACTIONS {
                self.met.pop_first();
            }
        }
        concerned
    }

    /// Follows an action that was taken back, or a part of it. Whatever went back takes its own tags along, and
    /// the places it leaves have those from before. Copies that were taken away again leave none.
    fn follow_back(&mut self, action: ActionId, ways: &Ways, removed: &HashSet<String>, complete: bool) -> bool {
        let known = self.files.clone();
        let mut met = self.met.remove(&action.0).unwrap_or_default();
        let mut places: HashMap<String, PathBuf> = met.iter().map(|(place, met)| (place.clone(), met.path.clone())).collect();
        places.extend(self.files.iter().map(|(place, tagged)| (place.clone(), PathBuf::from(&tagged.path))));
        let mut returned = Vec::new();
        for (place, path) in places {
            let (own, inside) = (ways.own_ends(&path), ways.ends_inside(&path));
            let gone = removed.contains(&place);
            if own.is_empty() && inside.is_empty() && !gone {
                continue;
            }
            let mut here = met.remove(&place).unwrap_or_default();
            let tags = self.files.remove(&place).map(|tagged| tagged.tags).unwrap_or_default();
            let mut ends: Vec<PathBuf> = own.iter().map(|(to, _)| to.clone()).collect();
            // Something that had been replaced here can have gone back with the folder around it.
            ends.extend(inside.into_iter().filter(|end| own.is_empty() || here.brought_by(end).is_some()));
            let foreign = |id: &u32| here.before.contains(id) || here.brought.iter().any(|(_, tags)| tags.contains(id));
            for end in &ends {
                let its_own = here.brought_by(end);
                let takes = |id: &u32| its_own.is_some_and(|own| own.contains(id)) || !foreign(id);
                returned.push((end.clone(), tags.iter().copied().filter(takes).collect::<Vec<u32>>()));
            }
            // A folder that others were merged into was there all the time, so tags taken off stay off.
            let was_there = !gone && !own.is_empty() && own.iter().all(|(_, whole)| !whole);
            here.brought.retain(|(from, _)| !gone && ends.iter().all(|end| key(end) != key(from)));
            for id in here.before.iter().filter(|id| !was_there || tags.contains(id)) {
                self.put(*id, &path, true);
            }
            for id in here.brought.iter().flat_map(|(_, left)| left).filter(|id| tags.contains(id)) {
                self.put(*id, &path, true);
            }
            if !here.brought.is_empty() {
                met.insert(place, here);
            }
        }
        for (path, tags) in returned {
            tags.iter().for_each(|id| self.put(*id, &path, true));
        }
        if !complete {
            self.met.insert(action.0, met);
            return self.files != known;
        }
        // What is still here went into folders that had been there before.
        for Met { path, before, brought } in met.values() {
            for id in brought.iter().flat_map(|(_, tags)| tags).filter(|id| !before.contains(id)) {
                self.put(*id, path, false);
            }
        }
        self.files != known
    }

    /// Forgets what was deleted for good, together with everything below it.
    fn forget(&mut self, gone: &HashSet<String>) -> bool {
        let before = self.files.len();
        self.files.retain(|_, tagged| !Path::new(&tagged.path).ancestors().any(|step| gone.contains(&key(step))));
        self.files.len() < before
    }
}

/// What the window does with them.
impl App {
    /// A file has the same tags on every way to it, also through a SUBST letter.
    fn real(&self, path: &Path) -> PathBuf {
        let linked = self.drive_of(path).filter(|drive| drive.kind == DriveKind::Linked);
        match linked.and_then(|drive| drive.target.as_ref()) {
            Some(target) => target.join(path.components().skip(2).collect::<PathBuf>()),
            None => path.to_owned(),
        }
    }

    pub fn tags_of(&self, path: &Path) -> Vec<Tag> {
        if self.tags.files.is_empty() { Vec::new() } else { self.tags.of(&self.real(path)) }
    }

    /// The largest number of tags on anything directly in the folder.
    pub fn most_tags_in(&self, folder: &Path) -> usize {
        if self.tags.files.is_empty() { 0 } else { self.tags.most_in(&self.real(folder)) }
    }

    fn tags_changed(&mut self) {
        self.tags.changed = true;
        self.tags.revision += 1;
        self.tags.keep(&self.engine.store);
        self.tags_arrived();
    }

    pub(crate) fn tags_arrived(&mut self) {
        // Names need room for the dots beside them.
        let columns = self.tabs.iter_mut().flat_map(|tab| &mut tab.panes).flat_map(|pane| &mut pane.columns);
        columns.for_each(|column: &mut Column| column.measured = None);
        self.dirty = true;
    }

    /// All tags, with a mark at those the files carry.
    pub fn open_tag_menu(&mut self, at: Point, context: Context) {
        let paths: Vec<_> = context.items.iter().map(|item| self.real(&item.path)).collect();
        let entry = |tag: &Tag| MenuEntry {
            dot: Some(tag.shade()),
            checked: paths.iter().all(|path| self.tags.carries(path, tag.id)),
            ..self.entry(Command::Tag(tag.id), &tag.name, Icon::Check, "")
        };
        let mut entries: Vec<_> = self.tags.known.iter().map(entry).collect();
        entries
            .push(MenuEntry { line_before: !entries.is_empty(), ..self.entry(Command::NewTag, words().new_tag, Icon::Plus, "") });
        self.show_menu(at, entries, Some(context));
    }

    /// Menu of a tag in the sidebar.
    pub fn open_known_tag_menu(&mut self, at: Point, id: u32) {
        let entries = vec![
            self.entry(Command::ShowTag(id), words().tagged, Icon::Search, ""),
            self.entry(Command::EditTag(id), words().edit_tag, Icon::Pencil, ""),
            MenuEntry { line_before: true, ..self.entry(Command::RemoveTag(id), words().delete_tag, Icon::Close, "") },
        ];
        self.show_menu(at, entries, None);
    }

    /// Takes the tag away when every file has it, and puts it on all of them otherwise.
    pub fn toggle_tag(&mut self, id: u32, paths: &[PathBuf]) {
        let paths: Vec<_> = paths.iter().map(|path| self.real(path)).collect();
        let on = !paths.iter().all(|path| self.tags.carries(path, id));
        paths.iter().for_each(|path| self.tags.put(id, path, on));
        self.tags_changed();
        if !on && self.find.as_ref().is_some_and(|find| find.tag == Some(id)) {
            self.leave_found(|path| paths.iter().any(|gone| key(gone) == key(path)));
        }
    }

    /// Asks for the name and the colour of a tag. A new one goes to the files.
    pub fn name_tag(&mut self, id: Option<u32>, paths: Vec<PathBuf>, at: Point) {
        let tag = id.and_then(|id| self.tags.get(id)).cloned();
        let color = tag.as_ref().map_or_else(|| self.tags.free_color(), |tag| tag.color);
        let mut field = TextField::new(tag.as_ref().map_or("", |tag| &tag.name));
        field.select_all();
        self.edit(Purpose::Tag { id, color, paths, at }, field);
    }

    pub fn tag_named(&mut self, id: Option<u32>, name: &str, color: usize, paths: &[PathBuf]) {
        match id {
            Some(id) => {
                if let Some(tag) = self.tags.known.iter_mut().find(|tag| tag.id == id) {
                    (tag.name, tag.color) = (name.to_owned(), color);
                }
            }
            None => {
                let id = self.tags.add(name, color);
                let paths: Vec<_> = paths.iter().map(|path| self.real(path)).collect();
                paths.iter().for_each(|path| self.tags.put(id, path, true));
            }
        }
        self.tags_changed();
    }

    pub fn remove_tag(&mut self, id: u32) {
        if let Some(removed) = self.tags.remove(id) {
            if self.find.as_ref().is_some_and(|find| find.tag == Some(id)) {
                self.close_find();
            }
            self.say((words().tag_deleted)(&removed.tag.name), Some((words().undo, Command::RestoreTag)), false);
            self.removed_tag = Some(removed);
            self.tags_changed();
        }
    }

    pub fn restore_tag(&mut self) {
        if let Some(removed) = self.removed_tag.take() {
            self.tags.restore(removed);
            self.drop_notice();
            self.tags_changed();
        }
    }

    /// Lists everything that carries a tag, wherever it lies.
    pub fn show_tag(&mut self, id: u32) {
        let pane = self.tab().active;
        let Some(root) = self.pane().folder().map(Path::to_owned) else {
            return;
        };
        self.leave_view();
        let search = self.engine.files.gather(self.tags.with(id));
        self.find = Some(Find { id: Some(search), tag: Some(id), complete: false, ..Find::below(pane, root, self.now) });
        self.choice_changed(false);
    }

    /// The list follows what this window did, or took back.
    pub fn tags_follow(&mut self, status: &ActionStatus, deleted: &[PathBuf]) {
        if self.tags.files.is_empty() && self.tags.met.is_empty() {
            return;
        }
        let ways = Ways::of(status, |path| self.real(path));
        let keys = |paths: &[PathBuf]| paths.iter().map(|path| key(&self.real(path))).collect::<HashSet<_>>();
        let concerned = match (status.kind, status.undoes) {
            (_, Some(action)) => {
                let removed = keys(&status.removed);
                let complete = status.state == ActionState::Finished && status.failures.is_empty();
                self.tags.follow_back(action, &ways, &removed, complete)
            }
            (ActionKind::DeleteForever, _) => {
                let deleted = keys(deleted);
                self.tags.forget(&deleted)
            }
            (kind, _) => self.tags.follow(status.id, &ways, kind == ActionKind::Copy),
        };
        if concerned {
            self.tags_changed();
        }
    }

    /// Takes rows out of the found files.
    pub fn leave_found(&mut self, gone: impl Fn(&Path) -> bool) {
        let Some(find) = &mut self.find else { return };
        let before = find.found.len();
        find.found.retain(|found| !gone(&found.folder.join(&found.entry.name)));
        if find.found.len() < before {
            let last = find.found.len().checked_sub(1);
            let lead = find.selection.lead.zip(last).map(|(lead, last)| lead.min(last));
            find.selection = Selection { lead, anchor: lead, ..Selection::default() };
            // The rows under a pressed mouse button are other files now.
            self.press.take_if(|press| matches!(press.target, Target::Found(_) | Target::FoundSpace));
            self.band.take_if(|band| band.place.is_none());
            self.choice_changed(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each with where it came from, where it is now and whether everything below went along.
    fn ways(arrivals: &[(&str, &str, bool)]) -> Ways {
        let mut ways = Ways::default();
        arrivals.iter().for_each(|(from, to, whole)| ways.add(Path::new(from), to.into(), *whole));
        ways
    }

    fn paths(texts: &[&str]) -> Vec<PathBuf> {
        texts.iter().map(PathBuf::from).collect()
    }

    fn keys(texts: &[&str]) -> HashSet<String> {
        texts.iter().map(|text| key(Path::new(text))).collect()
    }

    fn names(tags: &Tags, path: &str) -> Vec<String> {
        tags.of(Path::new(path)).into_iter().map(|tag| tag.name).collect()
    }

    fn sample() -> (Tags, u32, u32) {
        let mut tags = Tags::default();
        let early = tags.add("수확 전", tags.free_color());
        let again = tags.add("다시 측정", tags.free_color());
        tags.put(early, Path::new("C:\\연구\\9월\\과실_03.jpg"), true);
        tags.put(again, Path::new("C:\\연구\\9월\\과실_03.jpg"), true);
        tags.put(again, Path::new("C:\\연구\\9월"), true);
        (tags, early, again)
    }

    #[test]
    fn files_carry_several_tags_and_case_does_not_matter() {
        let (mut tags, early, again) = sample();
        assert_eq!(names(&tags, "c:\\연구\\9월\\과실_03.JPG"), ["수확 전", "다시 측정"]);
        assert_eq!(tags.with(again).len(), 2);
        let most = ["C:\\연구\\9월", "C:\\연구\\", "C:\\"].map(|folder| tags.most_in(Path::new(folder)));
        assert_eq!(most, [2, 1, 0]);
        assert_eq!(tags.add("수확 전", 0), early);
        tags.put(early, Path::new("C:\\연구\\9월\\과실_03.jpg"), false);
        assert_eq!(names(&tags, "C:\\연구\\9월\\과실_03.jpg"), ["다시 측정"]);
        assert_ne!(tags.known[0].color, tags.known[1].color);
    }

    #[test]
    fn tags_follow_moved_folders_and_copies() {
        let (mut tags, ..) = sample();
        assert!(tags.follow(ActionId(1), &ways(&[("C:\\연구\\9월", "D:\\보관\\9월 (2)", true)]), false));
        assert!(names(&tags, "C:\\연구\\9월\\과실_03.jpg").is_empty());
        assert_eq!(names(&tags, "D:\\보관\\9월 (2)"), ["다시 측정"]);
        assert_eq!(names(&tags, "D:\\보관\\9월 (2)\\과실_03.jpg").len(), 2);
        assert!(tags.follow(ActionId(2), &ways(&[("D:\\보관\\9월 (2)\\과실_03.jpg", "D:\\사본.jpg", true)]), true));
        assert_eq!(names(&tags, "D:\\보관\\9월 (2)\\과실_03.jpg").len(), 2);
        assert_eq!(names(&tags, "D:\\사본.jpg").len(), 2);
        // Another name that only begins alike stays where it is.
        assert!(!tags.follow(ActionId(3), &ways(&[("D:\\보관\\9월", "E:\\9월", true)]), false));
        // Only the case of a letter changes.
        assert!(tags.follow(ActionId(4), &ways(&[("D:\\사본.jpg", "D:\\사본.JPG", true)]), false));
        assert_eq!(tags.with(1).len(), 2);
        // Everything goes back the same way.
        let back = ways(&[("D:\\사본.JPG", "D:\\사본.jpg", true)]);
        assert!(tags.follow_back(ActionId(4), &back, &keys(&[]), true));
        assert!(tags.follow_back(ActionId(2), &ways(&[]), &keys(&["D:\\사본.jpg"]), true));
        assert_eq!(tags.with(1), paths(&["D:\\보관\\9월 (2)\\과실_03.jpg"]));
        assert!(tags.follow_back(ActionId(1), &ways(&[("D:\\보관\\9월 (2)", "C:\\연구\\9월", true)]), &keys(&[]), true));
        assert_eq!(tags.files, sample().0.files);
        assert!(tags.met.is_empty());
    }

    #[test]
    fn a_file_that_replaces_another_takes_only_its_own_tags_back() {
        let place = "C:\\연구\\9월\\과실_03.jpg";
        for (action, own) in [(1, None), (2, Some("새로 찍음")), (3, Some("수확 전"))] {
            let (mut tags, early, _) = sample();
            if let Some(own) = own {
                let id = tags.add(own, 0);
                tags.put(id, Path::new("D:\\새 사진.jpg"), true);
            }
            let there = ways(&[("D:\\새 사진.jpg", place, true)]);
            assert_eq!(tags.follow(ActionId(action), &there, false), own.is_some());
            assert!(names(&tags, "D:\\새 사진.jpg").is_empty());
            assert_eq!(names(&tags, place).len(), if own == Some("새로 찍음") { 3 } else { 2 });
            // One more tag for the new file, and one less.
            let later = tags.add("나중에", 1);
            tags.put(later, Path::new(place), true);
            tags.put(early, Path::new(place), false);
            let back = ways(&[(place, "D:\\새 사진.jpg", true)]);
            assert!(tags.follow_back(ActionId(action), &back, &keys(&[]), true));
            assert_eq!(names(&tags, place), ["수확 전", "다시 측정"]);
            let expected: &[&str] = if own == Some("새로 찍음") { &["새로 찍음", "나중에"] } else { &["나중에"] };
            assert_eq!(names(&tags, "D:\\새 사진.jpg"), expected);
        }
    }

    #[test]
    fn a_merged_folder_goes_back_without_what_was_there_before() {
        let (mut tags, early, again) = sample();
        let (from, into) = ("D:\\사진\\9월", "C:\\연구\\9월");
        let put = |tags: &mut Tags, id: u32, folder: &str, name: &str| tags.put(id, &Path::new(folder).join(name), true);
        put(&mut tags, early, from, "과실_03.jpg");
        put(&mut tags, early, from, "잎\\01.jpg");
        put(&mut tags, again, into, "과실_04.jpg");
        let before = tags.files.clone();
        assert!(tags.follow(ActionId(7), &ways(&[(from, into, true)]), false));
        assert_eq!((tags.with(early).len(), tags.with(again).len()), (2, 3));
        // A file that was there all the time gets a tag.
        put(&mut tags, early, into, "과실_05.jpg");
        // First only a part goes back.
        let part = ways(&[("C:\\연구\\9월\\과실_03.jpg", "D:\\사진\\9월\\과실_03.jpg", true)]);
        assert!(tags.follow_back(ActionId(7), &part, &keys(&[]), false));
        assert_eq!(names(&tags, "D:\\사진\\9월\\과실_03.jpg"), ["수확 전"]);
        assert_eq!(names(&tags, "C:\\연구\\9월\\잎\\01.jpg"), ["수확 전"]);
        let rest = ways(&[("C:\\연구\\9월\\잎", "D:\\사진\\9월\\잎", true), (into, from, false)]);
        assert!(tags.follow_back(ActionId(7), &rest, &keys(&[]), true));
        assert_eq!(names(&tags, "C:\\연구\\9월\\과실_05.jpg"), ["수확 전"]);
        tags.put(early, Path::new("C:\\연구\\9월\\과실_05.jpg"), false);
        assert_eq!(tags.files, before);
    }

    #[test]
    fn an_undone_copy_leaves_nothing_behind() {
        let (mut tags, early, again) = sample();
        tags.put(again, Path::new("D:\\있던 것.jpg"), true);
        let before = tags.files.clone();
        let from = "C:\\연구\\9월\\과실_03.jpg";
        let copies = ways(&[(from, "D:\\있던 것.jpg", true), ("C:\\연구\\9월", "D:\\9월", true)]);
        assert!(tags.follow(ActionId(1), &copies, true));
        // The file was copied by itself and once more with its folder.
        assert_eq!((tags.with(early).len(), tags.with(again).len()), (3, 5));
        // Also not the tags that were put on the copies.
        tags.put(early, Path::new("D:\\9월\\과실_04.jpg"), true);
        let removed = keys(&["D:\\있던 것.jpg", "D:\\9월\\과실_03.jpg", "D:\\9월\\과실_04.jpg", "D:\\9월"]);
        assert!(tags.follow_back(ActionId(1), &ways(&[]), &removed, true));
        assert_eq!(tags.files, before);
        // Bringing a deleted file back changes nothing.
        assert!(!tags.follow_back(ActionId(2), &ways(&[]), &keys(&[]), true));
        assert_eq!(tags.files, before);
        assert!(tags.forget(&keys(&["c:\\연구"])));
        assert_eq!(tags.with(again), paths(&["D:\\있던 것.jpg"]));
    }

    #[test]
    fn a_folder_that_went_only_in_part_has_its_tags_in_both_places() {
        let (mut tags, early, again) = sample();
        tags.put(early, Path::new("C:\\연구\\9월\\잎.jpg"), true);
        let before = tags.files.clone();
        let mut there = ways(&[("C:\\연구\\9월", "D:\\9월", true)]);
        there.leave(Path::new("C:\\연구\\9월\\잎.jpg"));
        assert!(tags.follow(ActionId(1), &there, false));
        assert_eq!(tags.with(early), paths(&["C:\\연구\\9월\\잎.jpg", "D:\\9월\\과실_03.jpg"]));
        assert_eq!(tags.with(again), paths(&["C:\\연구\\9월", "D:\\9월", "D:\\9월\\과실_03.jpg"]));
        let back = ways(&[("D:\\9월\\과실_03.jpg", "C:\\연구\\9월\\과실_03.jpg", true)]);
        assert!(tags.follow_back(ActionId(1), &back, &keys(&["D:\\9월"]), true));
        assert_eq!(tags.files, before);
    }

    #[test]
    fn two_folders_that_became_one_get_their_own_tags_back() {
        let mut tags = Tags::default();
        let (first, second, third) = (tags.add("가", 0), tags.add("나", 1), tags.add("다", 2));
        let put = |tags: &mut Tags, id: u32, path: &str| tags.put(id, Path::new(path), true);
        put(&mut tags, first, "C:\\가\\사진");
        put(&mut tags, first, "C:\\가\\사진\\1.jpg");
        put(&mut tags, second, "C:\\나\\사진");
        put(&mut tags, second, "C:\\나\\사진\\1.jpg");
        let before = tags.files.clone();
        let there = ways(&[("C:\\가\\사진", "D:\\사진", true), ("C:\\나\\사진", "D:\\사진", true)]);
        assert!(tags.follow(ActionId(1), &there, false));
        assert_eq!((names(&tags, "D:\\사진").len(), names(&tags, "D:\\사진\\1.jpg").len()), (2, 2));
        put(&mut tags, third, "D:\\사진\\1.jpg");
        // The second folder goes back first, and something stops the work before the first one.
        let part = ways(&[("D:\\사진\\1.jpg", "C:\\나\\사진\\1.jpg", true), ("D:\\사진", "C:\\나\\사진", false)]);
        assert!(tags.follow_back(ActionId(1), &part, &keys(&[]), false));
        assert_eq!(names(&tags, "C:\\나\\사진"), ["나"]);
        assert_eq!(names(&tags, "C:\\나\\사진\\1.jpg"), ["나", "다"]);
        assert_eq!((names(&tags, "D:\\사진"), names(&tags, "D:\\사진\\1.jpg")), (vec!["가".to_owned()], vec!["가".to_owned()]));
        assert!(tags.follow_back(ActionId(1), &ways(&[("D:\\사진", "C:\\가\\사진", true)]), &keys(&[]), true));
        tags.put(third, Path::new("C:\\나\\사진\\1.jpg"), false);
        assert_eq!(tags.files, before);
    }

    #[test]
    fn a_removed_tag_can_come_back_and_the_list_survives_saving() {
        let place = "C:\\연구\\9월\\과실_03.jpg";
        let (mut tags, early, _) = sample();
        let removed = tags.remove(early).unwrap();
        assert_eq!((removed.tag.name.as_str(), removed.paths.len(), tags.known.len()), ("수확 전", 1, 1));
        assert_eq!(names(&tags, place), ["다시 측정"]);
        let next = tags.add("새 태그", 3);
        assert_ne!(next, early);
        tags.restore(removed);
        assert_eq!(names(&tags, place), ["수확 전", "다시 측정"]);
        assert_eq!(tags.known[0].id, early);
        let text = serde_json::to_string(&tags.saved()).unwrap();
        let read = Tags::from(serde_json::from_str(&text).unwrap());
        assert_eq!(names(&read, place), names(&tags, place));
        assert_eq!((read.known.len(), read.last_id), (3, 3));

        // Another tag took the name meanwhile.
        let removed = tags.remove(early).unwrap();
        let same = tags.add("수확 전", 5);
        tags.restore(removed);
        assert_eq!((tags.known.len(), tags.with(same).len()), (3, 1));
    }

    #[test]
    fn strange_numbers_in_the_file_do_no_harm() {
        let text = r#"{"tags":[{"id":4294967295,"name":"가","color":90},{"id":7,"name":"나","color":1},{"id":7,"name":"다","color":2}],
            "files":{"C:\\1.jpg":[4294967295,7],"C:\\2.jpg":[3],"C:\\3.jpg":[]}}"#;
        let mut tags = Tags::from(serde_json::from_str(text).unwrap());
        assert_eq!(names(&tags, "C:\\1.jpg"), ["가", "나"]);
        assert_eq!(tags.files.len(), 1);
        let _ = tags.known[0].shade();
        assert_eq!(tags.add("라", 0), 4);
    }
}
