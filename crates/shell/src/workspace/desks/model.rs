//! A desk that was put away, with everything needed to lay it out again.

use crate::windows::{Program, Target};
use crate::workspace::link::TrellisWindow;
use crate::{Monitor, Rect};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Desk {
    /// Milliseconds since 1970 when it was put away.
    pub id: u64,
    pub name: String,
    /// What the user wrote to himself.
    #[serde(default)]
    pub note: String,
    /// The window in front first.
    pub windows: Vec<DeskWindow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeskWindow {
    pub what: What,
    pub certainty: Certainty,
    pub title: String,
    pub path: Option<PathBuf>,
    pub app_id: Option<String>,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Trellis(TrellisWindow),
    /// A window of Explorer.
    Folder(PathBuf),
    Document(PathBuf),
    /// Only the program is known. What it showed cannot be brought back.
    Program,
}

/// How sure it is that the same thing comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    /// The program itself or Windows told it.
    Exact,
    /// The title fits a file that was used with the program lately.
    Likely,
    /// The program will start, perhaps empty.
    ProgramOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
    #[default]
    Usual,
    Maximized,
    Minimized,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The visible frame in pixels of the screen, for a maximized window the one it returns to.
    pub frame: Rect,
    pub stand: Stand,
    pub monitor: Monitor,
}

impl DeskWindow {
    pub fn program(&self) -> Program {
        Program::new(self.path.clone(), self.app_id.clone())
    }

    /// How to open it again. A document goes to its own program, which need not be the usual one for it.
    pub(super) fn opening(&self) -> Option<(Target, String)> {
        let program = Target::of(&self.program());
        match (&self.what, program) {
            (What::Trellis(_), _) => None,
            // It was a window of Explorer, also when folders usually open somewhere else.
            (What::Folder(folder), _) => Some((
                Target::File(explorer()),
                format!("\"{}\"", folder.display()),
            )),
            (What::Document(file), Some(Target::File(program)))
                if !file.to_string_lossy().contains('"') =>
            {
                Some((Target::File(program), format!("\"{}\"", file.display())))
            }
            (What::Document(file), _) => Some((Target::File(file.clone()), String::new())),
            (What::Program, program) => program.map(|program| (program, String::new())),
        }
    }

    /// Whether an open window can be the one that is looked for.
    pub(super) fn fits(&self, program: &Program, title: &str, folder: Option<&Path>) -> bool {
        match &self.what {
            What::Trellis(_) => false,
            What::Folder(wanted) => folder.is_some_and(|folder| same_path(folder, wanted)),
            What::Document(file) => self.is_same_program(program) && names(title, file),
            What::Program => self.is_same_program(program),
        }
    }

    fn is_same_program(&self, program: &Program) -> bool {
        // A program from the Store lies in a folder with its version in the name, and its name stays.
        self.program().key == program.key
    }
}

fn explorer() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join("explorer.exe")
}

pub(super) fn same_path(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().trim_end_matches('\\').to_lowercase();
    plain(one) == plain(other)
}

/// Whether a title names this file, with or without its ending.
pub(super) fn names(title: &str, file: &Path) -> bool {
    let title = title.to_lowercase();
    let part = |part: Option<&std::ffi::OsStr>| {
        part.map(|part| part.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let (name, stem) = (part(file.file_name()), part(file.file_stem()));
    // Without the ending the name has to stand alone, because a short one could be part of a longer word.
    let stands_alone = |name: &str| {
        let ends = |letter: Option<char>| letter.is_none_or(|letter| !letter.is_alphanumeric());
        title.match_indices(name).any(|(at, _)| {
            ends(title[..at].chars().next_back()) && ends(title[at + name.len()..].chars().next())
        })
    };
    !name.is_empty() && (stands_alone(&name) || stem.chars().count() > 2 && stands_alone(&stem))
}

/// The file a title is about. The whole name counts more than one without its ending.
pub(super) fn document_of<'a>(
    title: &str,
    files: impl Iterator<Item = &'a PathBuf>,
) -> Option<&'a PathBuf> {
    let lower = title.to_lowercase();
    let is_whole = |file: &PathBuf| {
        file.file_name()
            .is_some_and(|name| lower.contains(&name.to_string_lossy().to_lowercase()))
    };
    let length = |file: &PathBuf| file.file_name().map_or(0, |name| name.len());
    files
        .filter(|file| names(title, file))
        .max_by_key(|file| (is_whole(file), length(file)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(what: What, path: &str) -> DeskWindow {
        let area = Rect::new(0, 0, 1920, 1080);
        let monitor = Monitor {
            handle: 0,
            name: "a".into(),
            area,
            work: area,
            dpi: 96,
            primary: true,
        };
        DeskWindow {
            what,
            certainty: Certainty::Exact,
            title: String::new(),
            path: Some(path.into()),
            app_id: None,
            place: Place {
                frame: Rect::new(10, 10, 500, 400),
                stand: Stand::Usual,
                monitor,
            },
        }
    }

    #[test]
    fn a_title_leads_to_its_document() {
        let files = [
            r"C:\a\토마토 안내서.docx",
            r"C:\a\안내서.docx",
            r"C:\a\토마토 안내서.xlsx",
        ]
        .map(PathBuf::from);
        let found =
            |title: &str| document_of(title, files.iter()).map(|file| file.display().to_string());
        assert_eq!(
            found("토마토 안내서.docx - Word").as_deref(),
            Some(r"C:\a\토마토 안내서.docx")
        );
        assert_eq!(
            found("안내서.docx - Word").as_deref(),
            Some(r"C:\a\안내서.docx")
        );
        assert!(found("토마토 안내서 - Excel").is_some());
        assert_eq!(found("새 문서 - Word"), None);
        assert!(!names("category - Editor", Path::new(r"C:\cat.txt")));
        assert!(names("cat - Editor", Path::new(r"C:\cat.txt")));
        assert!(!names("a b - Editor", Path::new(r"C:\a.txt")));
    }

    #[test]
    fn everything_is_opened_the_way_it_can_be() {
        let word = r"C:\Office\WINWORD.EXE";
        let document = window(What::Document(r"C:\a b.docx".into()), word);
        assert_eq!(
            document.opening(),
            Some((Target::File(word.into()), "\"C:\\a b.docx\"".into()))
        );
        let stored = DeskWindow {
            app_id: Some("Maker.App!App".into()),
            ..document
        };
        assert_eq!(
            stored.opening(),
            Some((Target::File(r"C:\a b.docx".into()), String::new()))
        );
        let folder = window(What::Folder(r"C:\사진".into()), r"C:\Windows\explorer.exe");
        assert_eq!(
            folder.opening(),
            Some((Target::File(explorer()), "\"C:\\사진\"".into()))
        );
        assert_eq!(
            window(What::Trellis(TrellisWindow::default()), word).opening(),
            None
        );
        assert_eq!(
            window(What::Program, word).opening(),
            Some((Target::File(word.into()), String::new()))
        );
    }

    #[test]
    fn an_open_window_is_recognized() {
        let word = Program::new(Some(r"c:\office\winword.exe".into()), None);
        let document = window(
            What::Document(r"C:\차례.docx".into()),
            r"C:\Office\WINWORD.EXE",
        );
        assert!(document.fits(&word, "차례.docx - Word", None));
        assert!(!document.fits(&word, "그림.docx - Word", None));
        assert!(!document.fits(
            &Program::new(Some("c:\\b.exe".into()), None),
            "차례.docx",
            None
        ));
        let folder = window(What::Folder(r"C:\사진\".into()), r"C:\Windows\explorer.exe");
        assert!(folder.fits(&word, "", Some(Path::new(r"c:\사진"))));
        assert!(!folder.fits(&word, "", None));
    }

    #[test]
    fn a_desk_survives_the_disk() {
        let desk = Desk {
            id: 7,
            name: "토마토 안내서".into(),
            note: "표지".into(),
            windows: vec![window(What::Program, "a.exe")],
        };
        let text = serde_json::to_string(&desk).unwrap();
        assert_eq!(serde_json::from_str::<Desk>(&text).unwrap(), desk);
    }
}
