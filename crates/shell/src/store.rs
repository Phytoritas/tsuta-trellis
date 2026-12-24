//! Small files with settings and lists. A file is replaced in one step, so it is never half written.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io;
use std::path::Path;

/// The content of the file, or None when it is missing or cannot be understood.
pub(crate) fn load<T: DeserializeOwned>(file: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

pub(crate) fn save<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    replace(file, &serde_json::to_vec_pretty(value)?)
}

pub(crate) fn replace(file: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let fresh = file.with_file_name(name);
    std::fs::write(&fresh, content)?;
    std::fs::rename(&fresh, file)
}

/// A folder for one test, removed at its end.
#[cfg(test)]
pub(crate) struct TestFolder(pub std::path::PathBuf);

#[cfg(test)]
impl TestFolder {
    pub fn new(name: &str) -> TestFolder {
        let folder =
            std::env::temp_dir().join(format!("tsuta-shell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        TestFolder(folder)
    }
}

#[cfg(test)]
impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_replaced_as_a_whole() {
        let folder = TestFolder::new("store");
        let file = folder.0.join("deeper").join("list.json");
        assert_eq!(load::<Vec<u32>>(&file), None);
        save(&file, &[1, 2]).unwrap();
        save(&file, &[3]).unwrap();
        assert_eq!(load::<Vec<u32>>(&file), Some(vec![3]));
        assert_eq!(
            std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
            1
        );
        std::fs::write(&file, "broken").unwrap();
        assert_eq!(load::<Vec<u32>>(&file), None);
    }
}
