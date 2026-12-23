//! Where an action took files and folders, also those below what it names.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use trellis_actions::api::ActionStatus;

/// Paths that differ only in case lead to the same place.
pub fn key(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

#[derive(Default)]
pub struct Ways {
    /// By the path something was at, where it is now and whether everything below it went along. Undo can take
    /// several things away from one place, one after the other.
    ends: HashMap<String, Vec<(PathBuf, bool)>>,
    /// Where something arrived.
    reached: HashSet<String>,
    /// What stayed although a folder around it went.
    stayed: HashSet<String>,
    /// The folders around that.
    holding: HashSet<String>,
}

impl Ways {
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn of(status: &ActionStatus, real: impl Fn(&Path) -> PathBuf) -> Ways {
        let mut ways = Ways::default();
        for arrival in &status.arrivals {
            ways.add(&real(&arrival.from), real(&arrival.to), arrival.whole);
        }
        status.stayed.iter().for_each(|path| ways.leave(&real(path)));
        ways
    }

    pub fn add(&mut self, from: &Path, to: PathBuf, whole: bool) {
        self.reached.insert(key(&to));
        self.ends.entry(key(from)).or_default().push((to, whole));
    }

    pub fn leave(&mut self, path: &Path) {
        self.stayed.insert(key(path));
        for folder in path.ancestors().skip(1) {
            if !self.holding.insert(key(folder)) {
                // Everything further out is noted already.
                break;
            }
        }
    }

    /// Everything that left a place, each with whether it went as a whole.
    pub fn own_ends(&self, path: &Path) -> &[(PathBuf, bool)] {
        self.ends.get(&key(path)).map_or(&[], Vec::as_slice)
    }

    /// Where something went because the folder around it did.
    pub fn ends_inside(&self, path: &Path) -> Vec<PathBuf> {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Vec::new();
        };
        if self.stayed.contains(&key(path)) {
            return Vec::new();
        }
        let whole = self.own_ends(folder).iter().filter(|(_, whole)| *whole).map(|(to, _)| to.clone());
        let around = whole.chain(self.ends_inside(folder));
        // What got another name there is among its own ends.
        let renamed = |around: &PathBuf| self.own_ends(path).iter().any(|(to, _)| to.parent() == Some(around));
        around.filter(|around| !renamed(around)).map(|around| around.join(name)).collect()
    }

    /// Everywhere something is now, or nothing when it stayed. There are several copies when a folder was copied
    /// together with something in it.
    pub fn ends(&self, path: &Path) -> Vec<PathBuf> {
        let own = self.own_ends(path).iter().map(|(to, _)| to.clone());
        own.chain(self.ends_inside(path)).collect()
    }

    /// Whether a folder is still at its old place too, because something in it stayed.
    pub fn is_split(&self, path: &Path) -> bool {
        self.holding.contains(&key(path))
    }

    /// Whether something arrived at this path or around it.
    pub fn reach(&self, path: &Path) -> bool {
        path.ancestors().any(|step| self.reached.contains(&key(step)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_inside_goes_along_unless_it_is_named() {
        let mut ways = Ways::default();
        ways.add(Path::new("C:\\가\\사진"), "D:\\나\\사진".into(), true);
        ways.add(Path::new("C:\\가\\사진\\1.jpg"), "D:\\나\\사진\\1 (2).jpg".into(), true);
        ways.leave(Path::new("C:\\가\\사진\\안쪽\\2.jpg"));
        let ends =
            |ways: &Ways, path: &str| ways.ends(Path::new(path)).iter().map(|end| end.display().to_string()).collect::<Vec<_>>();
        assert_eq!(ends(&ways, "c:\\가\\사진"), ["D:\\나\\사진"]);
        assert_eq!(ends(&ways, "C:\\가\\사진\\1.JPG"), ["D:\\나\\사진\\1 (2).jpg"]);
        assert_eq!(ends(&ways, "C:\\가\\사진\\안쪽\\3.jpg"), ["D:\\나\\사진\\안쪽\\3.jpg"]);
        for path in ["C:\\가\\사진\\안쪽\\2.jpg", "C:\\가\\사진 2", "C:\\가"] {
            assert!(ends(&ways, path).is_empty());
        }
        let split = ["C:\\가\\사진", "C:\\가\\사진\\안쪽", "C:\\가\\사진\\다른 곳"].map(|path| ways.is_split(Path::new(path)));
        assert_eq!(split, [true, true, false]);
        let reached = ["D:\\나\\사진\\옛것.jpg", "D:\\나", "D:\\나\\사진 2"].map(|path| ways.reach(Path::new(path)));
        assert_eq!(reached, [true, false, false]);
        // A folder that did not go as a whole takes nothing along.
        let mut parts = Ways::default();
        parts.add(Path::new("D:\\나\\사진"), "C:\\가\\사진".into(), false);
        assert_eq!((ends(&parts, "D:\\나\\사진").len(), ends(&parts, "D:\\나\\사진\\옛것.jpg").len()), (1, 0));
        // A folder and something in it were copied to the same place.
        let mut both = Ways::default();
        both.add(Path::new("C:\\가"), "D:\\가".into(), true);
        both.add(Path::new("C:\\가\\사진"), "D:\\사진".into(), true);
        assert_eq!(ends(&both, "C:\\가\\사진\\1.jpg"), ["D:\\사진\\1.jpg", "D:\\가\\사진\\1.jpg"]);
    }
}
