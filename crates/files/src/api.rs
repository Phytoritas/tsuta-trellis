//! Types shared by the read engine and the screens.
//!
//! Contract
//! - Every method on [`crate::Files`] returns at once. Disk, network and COM work runs on engine threads.
//! - A volume that does not answer never delays another volume.
//! - Results arrive through the event sink, called from engine threads. The sink is cheap and never blocks.
//! - This crate never writes to the user's files. Cloud placeholders are never downloaded to draw a
//!   list, a thumbnail or a preview.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Windows file time, 100 ns ticks since 1601-01-01 UTC. Zero means unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileTime(pub u64);

/// Wall clock time in the user's time zone, or the unzoned time a camera recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FolderId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PreviewId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SearchId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DriveKind {
    System,
    Fixed,
    Removable,
    Network,
    /// A sync client such as Google Drive.
    Cloud,
    Optical,
    /// A letter that SUBST points at another folder.
    Linked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub letter: char,
    /// `D:\`
    pub root: PathBuf,
    /// Volume label, or a readable name when the volume has none.
    pub label: String,
    pub kind: DriveKind,
    /// False until the volume has answered. The drive is listed anyway.
    pub ready: bool,
    pub capacity: u64,
    pub free: u64,
    /// UNC path of a network drive or target folder of a SUBST letter.
    pub target: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: OsString,
    pub folder: bool,
    pub size: u64,
    pub modified: FileTime,
    pub created: FileTime,
    /// Raw `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
    pub hidden: bool,
    /// Symbolic link or junction.
    pub link: bool,
    /// Reading the content would download it.
    pub online_only: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SortBy {
    #[default]
    Name,
    Modified,
    Size,
    Kind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GroupBy {
    #[default]
    None,
    Extension,
    Modified,
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SectionKind {
    Folders,
    Extension(String),
    Today,
    Yesterday,
    Week,
    Month { year: u16, month: u16 },
    Year(u16),
    Other,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub kind: SectionKind,
    pub start: usize,
    pub count: usize,
    pub bytes: u64,
}

/// Folders always come before files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FolderView {
    pub group: GroupBy,
    pub sort: SortBy,
    pub descending: bool,
    pub show_hidden: bool,
}

/// One immutable, sorted state of a folder.
#[derive(Clone, Debug)]
pub struct Listing {
    pub sections: Vec<Section>,
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    pub folders: usize,
    pub files: usize,
    /// Sum of the file sizes directly in this folder.
    pub bytes: u64,
    /// False while more entries are still being read.
    pub complete: bool,
    /// Grows with every new state of the same folder.
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub enum FolderState {
    Listing(Arc<Listing>),
    /// The folder could not be read, or disappeared while it was open.
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    NotFound,
    AccessDenied,
    NotReady,
    NetworkUnavailable,
    Other,
}

impl Reason {
    /// The language can change while the folder stays on screen.
    pub fn message(self) -> &'static str {
        let words = trellis_words::words();
        match self {
            Self::NotFound => words.folder_missing,
            Self::AccessDenied => words.folder_denied,
            Self::NotReady => words.not_ready,
            Self::NetworkUnavailable => words.offline,
            Self::Other => words.folder_read,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// Win32 error code or HRESULT.
    pub code: u32,
    pub reason: Reason,
    /// Short sentence that can be shown as it is.
    pub message: String,
}

pub use trellis_documents::api::{Ink, Picture, Table};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WeighId(pub u64);
/// A paged document. The pictures arrive on demand.
#[derive(Clone, Debug, PartialEq)]
pub struct Pages {
    /// Page dimensions in points, for the pages known so far.
    pub sizes: Arc<[(f32, f32)]>,
    pub complete: bool,
    /// True for sheets with their own background. Others use the current ink.
    pub paper: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageKey {
    /// Zero-based page number.
    pub page: u32,
    /// Width in physical pixels.
    pub width: u32,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub words: String,
    /// UTF-8 byte range in words, exclusive end.
    pub mark: (usize, usize),
    /// Zero-based page and line numbers, when known.
    pub page: Option<u32>,
    pub line: Option<u32>,
}

/// A changed file gets a new key, so old pictures are never shown for new content.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbnailKey {
    pub path: PathBuf,
    pub modified: FileTime,
    pub size: u64,
    /// Longest side in physical pixels.
    pub edge: u32,
}

#[derive(Clone, Debug)]
pub enum Thumbnail {
    /// The content itself, for example a photo, a video frame or a page.
    Picture(Arc<Picture>),
    /// An icon that belongs to this very file, for example of a program or a shortcut.
    Icon(Arc<Picture>),
    /// Nothing specific. The screen draws its own icon for the file type.
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderTotals {
    pub folders: u64,
    pub files: u64,
    pub bytes: u64,
    pub complete: bool,
}

#[derive(Clone, Debug)]
pub enum PreviewBody {
    /// The facts are known, the content is still being read.
    Loading,
    Pages(Pages),
    Tables(Arc<[Table]>),
    Message(String),
    Picture(Arc<Picture>),
    Text {
        text: String,
        truncated: bool,
    },
    /// Totals of the whole tree below a folder, sent repeatedly until complete.
    Folder(FolderTotals),
    /// No preview exists. Large Windows icon of the file.
    Icon(Arc<Picture>),
    None,
}

/// What is worth telling about a file. Unknown facts stay empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Windows type name in the user's language, for example `JPG file`.
    pub type_name: String,
    /// Width and height of a picture or video.
    pub pixels: Option<(u32, u32)>,
    pub taken: Option<LocalTime>,
    pub camera: Option<String>,
    pub duration: Option<Duration>,
    pub pages: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub path: PathBuf,
    pub facts: Facts,
    pub body: PreviewBody,
}

#[derive(Clone, Debug)]
pub struct Found {
    /// Folder that holds the entry.
    pub folder: PathBuf,
    pub entry: Entry,
    pub place: Option<Place>,
}

#[derive(Clone, Debug)]
pub enum FilesEvent {
    /// The complete list of drives. Sent at once, then again whenever a drive answers or changes.
    Drives(Arc<[Drive]>),
    Folder {
        id: FolderId,
        state: FolderState,
    },
    Thumbnail {
        key: ThumbnailKey,
        result: Thumbnail,
    },
    Preview {
        id: PreviewId,
        preview: Preview,
    },
    Page {
        id: PreviewId,
        key: PageKey,
        picture: Option<Arc<Picture>>,
    },
    Weights {
        id: WeighId,
        folder: PathBuf,
        /// Rows changed since the last event. A later total replaces an earlier one.
        weights: Vec<(OsString, FolderTotals)>,
        complete: bool,
    },
    Search {
        id: SearchId,
        /// Only what was found since the previous event.
        found: Vec<Found>,
        folders_read: u64,
        complete: bool,
    },
}
