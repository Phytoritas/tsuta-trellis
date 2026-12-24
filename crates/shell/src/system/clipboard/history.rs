//! The list of copied things. It lives in memory, and only pinned things go to the disk.

use super::kinds::{Content, CopiedPicture};
use crate::store;
use crate::windows::Program;
use crate::{Picture, system::clipboard::SMALL};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MOST: usize = 60;
const MOST_BYTES: usize = 48 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: u64,
    pub content: Content,
    /// The program it was copied from, when it can be known.
    pub source: Option<Arc<Program>>,
    pub copied: SystemTime,
    pub pinned: bool,
}

/// Newest first.
#[derive(Debug)]
pub(super) struct History {
    clips: Vec<Clip>,
    next: u64,
    folder: PathBuf,
}

/// A pinned thing in the file.
#[derive(Serialize, Deserialize)]
struct Saved {
    id: u64,
    copied: u64,
    #[serde(default)]
    source: Option<PathBuf>,
    #[serde(flatten)]
    what: SavedContent,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SavedContent {
    Text(String),
    Link {
        address: String,
        title: Option<String>,
    },
    Files(Vec<PathBuf>),
    /// The picture lies beside the list, under the number of the clip.
    Picture {
        width: u32,
        height: u32,
    },
}

impl History {
    pub fn open(home: &Path) -> History {
        let folder = home.join("clipboard");
        let saved: Vec<Saved> = store::load(&folder.join("pinned.json")).unwrap_or_default();
        let clips: Vec<Clip> = saved
            .into_iter()
            .filter_map(|saved| saved.read(&folder))
            .collect();
        let next = clips.iter().map(|clip| clip.id + 1).max().unwrap_or(1);
        History {
            clips,
            next,
            folder,
        }
    }

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    pub fn get(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    /// Puts something new on top. What was there already comes up again and keeps its pin.
    pub fn add(&mut self, content: Content, source: Option<Arc<Program>>, now: SystemTime) {
        let known = self
            .clips
            .iter()
            .position(|clip| clip.content.is_same(&content));
        let clip = match known {
            Some(place) => Clip {
                copied: now,
                ..self.clips.remove(place)
            },
            None => {
                self.next += 1;
                Clip {
                    id: self.next - 1,
                    content,
                    source,
                    copied: now,
                    pinned: false,
                }
            }
        };
        self.clips.insert(0, clip);
        self.forget_old();
    }

    fn forget_old(&mut self) {
        let (mut count, mut bytes) = (0, 0);
        self.clips.retain(|clip| {
            if clip.pinned {
                return true;
            }
            count += 1;
            bytes += clip.content.size();
            // The newest one stays, however large it is.
            count == 1 || (count <= MOST && bytes <= MOST_BYTES)
        });
    }

    pub fn pin(&mut self, id: u64, pinned: bool) {
        let Some(clip) = self.clips.iter_mut().find(|clip| clip.id == id) else {
            return;
        };
        clip.pinned = pinned;
        self.save();
        self.forget_old();
    }

    pub fn remove(&mut self, id: u64) {
        let was_pinned = self.get(id).is_some_and(|clip| clip.pinned);
        self.clips.retain(|clip| clip.id != id);
        if was_pinned {
            self.save();
        }
    }

    /// Forgets everything that is not pinned.
    pub fn clear(&mut self) {
        self.clips.retain(|clip| clip.pinned);
    }

    fn picture_file(folder: &Path, id: u64) -> PathBuf {
        folder.join(format!("{id}.png"))
    }

    fn save(&self) {
        let pinned = || self.clips.iter().filter(|clip| clip.pinned);
        for clip in pinned() {
            let file = Self::picture_file(&self.folder, clip.id);
            if let Content::Picture(picture) = &clip.content
                && !file.exists()
            {
                let _ = store::replace(&file, &picture.file);
            }
        }
        let _ = store::save(
            &self.folder.join("pinned.json"),
            &pinned().map(Saved::of).collect::<Vec<_>>(),
        );
        // Pictures of clips that are not pinned any more must not stay on the disk.
        for file in std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
        {
            let is_png = file.extension().is_some_and(|ending| ending == "png");
            if is_png && !pinned().any(|clip| Self::picture_file(&self.folder, clip.id) == file) {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

impl Saved {
    fn of(clip: &Clip) -> Saved {
        let what = match &clip.content {
            Content::Text(text) | Content::Colour { text, .. } => {
                SavedContent::Text(text.to_string())
            }
            Content::Link { address, title } => SavedContent::Link {
                address: address.to_string(),
                title: title.as_deref().map(Into::into),
            },
            Content::Files(files) => SavedContent::Files(files.to_vec()),
            Content::Picture(picture) => SavedContent::Picture {
                width: picture.width,
                height: picture.height,
            },
        };
        Saved {
            id: clip.id,
            copied: clip
                .copied
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            source: clip
                .source
                .as_ref()
                .and_then(|program| program.path.clone()),
            what,
        }
    }

    fn read(self, folder: &Path) -> Option<Clip> {
        let content = match self.what {
            SavedContent::Text(text) => Content::of_text(&text, None),
            SavedContent::Link { address, title } => Content::Link {
                address: address.into(),
                title: title.map(Into::into),
            },
            SavedContent::Files(files) => Content::Files(files.into()),
            SavedContent::Picture { width, height } => {
                let file: Arc<[u8]> = std::fs::read(History::picture_file(folder, self.id))
                    .ok()?
                    .into();
                let small = Picture::decode(&file, SMALL).ok()?;
                Content::Picture(CopiedPicture {
                    width,
                    height,
                    file,
                    small,
                })
            }
        };
        Some(Clip {
            id: self.id,
            content,
            source: self
                .source
                .map(|path| Arc::new(Program::new(Some(path), None))),
            copied: UNIX_EPOCH + Duration::from_secs(self.copied),
            pinned: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pump::Apartment;
    use crate::store::TestFolder;

    fn text(text: &str) -> Content {
        Content::of_text(text, None)
    }

    #[test]
    fn a_second_copy_comes_up_again() {
        let folder = TestFolder::new("clips-again");
        let mut history = History::open(&folder.0);
        for word in ["a", "b", "a"] {
            history.add(text(word), None, SystemTime::now());
        }
        let words: Vec<_> = history
            .clips()
            .iter()
            .map(|clip| (clip.id, clip.content.clone()))
            .collect();
        assert_eq!(words, [(1, text("a")), (2, text("b"))]);
        assert!(!folder.0.join("clipboard").exists());
    }

    #[test]
    fn old_things_go_and_pinned_ones_stay() {
        let folder = TestFolder::new("clips-old");
        let mut history = History::open(&folder.0);
        history.add(text("first"), None, SystemTime::now());
        history.pin(1, true);
        for number in 0..2 * MOST {
            history.add(text(&number.to_string()), None, SystemTime::now());
        }
        assert_eq!(history.clips().len(), MOST + 1);
        history.add(text(&"x".repeat(MOST_BYTES + 1)), None, SystemTime::now());
        assert_eq!(history.clips().len(), 2);
        history.clear();
        assert_eq!(
            history
                .clips()
                .iter()
                .map(|clip| clip.id)
                .collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn pinned_things_survive_and_leave_no_trace_afterwards() {
        let _com = Apartment::many();
        let folder = TestFolder::new("clips-pinned");
        let small = Picture {
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 255, 4, 5, 6, 255].into(),
        };
        let file: Arc<[u8]> = small.to_png().unwrap().into();
        let picture = Content::Picture(CopiedPicture {
            width: 2,
            height: 1,
            file,
            small,
        });
        let link = Content::Link {
            address: "https://example.com".into(),
            title: Some("빛".into()),
        };
        let files = Content::Files([PathBuf::from(r"C:\a\사진.jpg")].into());
        let all = [text("#D8432B"), link, files, picture];
        let mut history = History::open(&folder.0);
        for content in all.clone() {
            history.add(content, None, SystemTime::now());
        }
        (1..=4).for_each(|id| history.pin(id, true));
        let again = History::open(&folder.0);
        let mut contents: Vec<_> = again
            .clips()
            .iter()
            .map(|clip| clip.content.clone())
            .collect();
        contents.reverse();
        assert_eq!(contents, all);
        history.pin(4, false);
        history.remove(1);
        let left = std::fs::read_dir(folder.0.join("clipboard"))
            .unwrap()
            .count();
        assert_eq!((left, History::open(&folder.0).clips().len()), (1, 2));
    }
}
