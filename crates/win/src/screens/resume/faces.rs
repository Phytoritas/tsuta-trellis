//! Windows as they are drawn in the small picture of a desk. Nothing of the screen is ever stored, so the picture is
//! made anew from what is known about every window, its place, its name and the file it showed.

use super::{sample, view};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use trellis_files::api::{FileTime, Picture, ThumbnailKey};
use tsuta_shell::Monitor;
use tsuta_shell::workspace::desks::{Desk, DeskWindow, Stand, What};
use tsuta_ui::geometry::Rect;

/// Longest side of the pictures of files in the drawn windows, and of those in rows.
pub const LARGE: u32 = 512;
pub const SMALL: u32 = 96;
/// Entries of a folder that find room in a column.
const ENTRIES: usize = 9;

/// How a window is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    Folder,
    Explorer,
    Paper,
    Table,
    Slides,
    Photo,
    Code,
    Page,
    Notes,
    #[default]
    Plain,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Small(&'static str),
    Title(&'static str),
    Text(&'static str),
    Note(&'static str),
    Photo(PathBuf),
    /// Two words at both ends of a line.
    Pair(&'static str, &'static str),
}

/// One column of Trellis. The chosen entry leads to the next column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub width: f32,
    pub chosen: Option<usize>,
    /// Name, whether it is a folder, and the number of its colour.
    pub entries: Vec<(String, bool, usize)>,
}

/// What stands in a window, as far as it is known.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Inside {
    #[default]
    Unknown,
    Blocks(Vec<Block>),
    Rows {
        head: Vec<&'static str>,
        rows: Vec<Vec<&'static str>>,
        marked: usize,
    },
    Slides(Vec<(&'static str, PathBuf)>, &'static str),
    Lines(Vec<String>),
    Columns(Vec<Column>),
    Tasks(Vec<(&'static str, bool)>),
}

#[derive(Clone, Debug, Default)]
pub struct Face {
    pub kind: Kind,
    /// The file, the folder or what the title says.
    pub name: String,
    pub path: Option<PathBuf>,
    /// The key of the program, see [State::icon](crate::state::State::icon).
    pub app: String,
    /// The program itself, for its icon.
    pub program: Option<PathBuf>,
    pub icon: Option<Arc<Picture>>,
    /// In units of its monitor, see [Board].
    pub frame: Rect,
    pub board: usize,
    pub minimized: bool,
    pub inside: Inside,
    /// The open window itself, 0 for one that is only remembered.
    pub window: isize,
    /// Where pages and photos of the window come from.
    pub photos: Vec<(PathBuf, Arc<Picture>)>,
}

/// A monitor in the picture of a desk.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Board {
    /// Its size in device independent pixels.
    pub size: (f32, f32),
    /// Where it lies in the picture.
    pub area: Rect,
}

/// What the disk says about a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub missing: bool,
    pub inside: Inside,
    /// Pictures that belong into the window.
    pub keys: Vec<ThumbnailKey>,
}

pub fn kind_of_file(ending: &str) -> Kind {
    match ending {
        "doc" | "docx" | "docm" | "hwp" | "hwpx" | "odt" | "rtf" | "pdf" | "md" | "txt" | "epub" => Kind::Paper,
        "xls" | "xlsx" | "xlsm" | "ods" | "csv" | "tsv" | "cell" => Kind::Table,
        "ppt" | "pptx" | "pptm" | "odp" | "show" => Kind::Slides,
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "svg" | "avif" => Kind::Photo,
        "py" | "rs" | "js" | "ts" | "c" | "cpp" | "h" | "java" | "r" | "json" | "toml" | "yaml" | "yml" | "css" | "sh"
        | "ps1" | "ipynb" | "sql" | "go" | "html" | "xml" | "tex" | "log" => Kind::Code,
        _ => Kind::Plain,
    }
}

pub fn is_explorer(program: &str) -> bool {
    Path::new(program).file_name().is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
        || program.eq_ignore_ascii_case("Microsoft.Windows.Explorer")
}

fn kind_of(path: Option<&Path>, name: &str, program: &str) -> Kind {
    let ending = path.and_then(Path::extension).map(|ending| ending.to_string_lossy().to_lowercase());
    let ending = ending.or_else(|| view::has_ending(name).then(|| name.rsplit('.').next().unwrap_or_default().to_lowercase()));
    let of_file = kind_of_file(ending.as_deref().unwrap_or_default());
    if of_file != Kind::Plain {
        return of_file;
    }
    let short = view::program_name(program).to_lowercase();
    match &*short {
        "notes" | "microsoftstickynotes" => Kind::Notes,
        "powershell" | "pwsh" | "cmd" | "터미널" | "terminal" | "visual studio code" => Kind::Code,
        _ if view::is_browser(program) => Kind::Page,
        "word" => Kind::Paper,
        "excel" => Kind::Table,
        "powerpoint" => Kind::Slides,
        _ => Kind::Plain,
    }
}

impl Face {
    pub fn of_window(window: &DeskWindow) -> Face {
        let program = window.program();
        let folder_name =
            |path: &Path| path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into());
        let own = program.path.as_ref().map(|path| path.to_string_lossy().into_owned()).unwrap_or_else(|| program.key.clone());
        let (kind, name, path) = match &window.what {
            What::Trellis(known) => {
                let tab = known.tabs.get(known.active).or(known.tabs.first());
                let folder = tab.map(|tab| tab.folder.clone());
                (Kind::Folder, folder.as_deref().map_or_else(|| window.title.clone(), folder_name), folder)
            }
            What::Folder(folder) => {
                // Demo desks also use Folder for Trellis, with its own executable.
                let kind = if program.short_name().eq_ignore_ascii_case("tsuta-trellis") { Kind::Folder } else { Kind::Explorer };
                (kind, folder_name(folder), Some(folder.clone()))
            }
            What::Document(file) => (kind_of(Some(file), "", &own), folder_name(file), Some(file.clone())),
            What::Program => {
                let name = view::clean(&window.title, &own);
                let name = if name.is_empty() { view::program_name(&own) } else { name };
                let kind = if is_explorer(&own) { Kind::Explorer } else { kind_of(None, &name, &own) };
                (kind, name, None)
            }
        };
        Face { kind, name, path, app: program.key.clone(), program: program.path, ..Face::default() }
    }

    /// Something that was used at a time of the day. Its place is not known.
    pub fn of_used(used: &crate::state::Used) -> Face {
        let kind = if is_explorer(&used.app) {
            Kind::Explorer
        } else if used.app.ends_with("tsuta-trellis.exe") || used.path.as_ref().is_some_and(|path| path.extension().is_none()) {
            Kind::Folder
        } else {
            kind_of(used.path.as_deref(), &used.name, &used.app)
        };
        let program = Some(PathBuf::from(&used.app)).filter(|path| path.is_absolute());
        Face { kind, name: used.name.clone(), path: used.path.clone(), app: used.app.clone(), program, ..Face::default() }
    }

    pub fn is_document(&self) -> bool {
        self.path.is_some() && !matches!(self.kind, Kind::Folder | Kind::Explorer)
    }

    /// Asks the disk what belongs into the window. Runs on a worker.
    pub fn look(&self) -> Seen {
        if let Some(inside) = sample::inside(self) {
            let keys = sample::photos(&inside, self).into_iter().map(|path| sample::key(path, LARGE)).collect();
            return Seen { missing: false, inside, keys };
        }
        let Some(path) = &self.path else { return Seen::default() };
        if !is_near(path) {
            // A drive that sleeps or a server far away must not hold anything up.
            return Seen::default();
        }
        if matches!(self.kind, Kind::Folder | Kind::Explorer) {
            let columns = if self.kind == Kind::Explorer { vec![contents(path)] } else { columns_to(path) };
            return Seen { missing: !path.is_dir(), inside: Inside::Columns(columns), keys: Vec::new() };
        }
        let Some(key) = key_of(path, LARGE) else { return Seen { missing: true, ..Seen::default() } };
        let lines = if self.kind == Kind::Code { first_lines(path, key.size) } else { Vec::new() };
        let inside = if lines.is_empty() { Inside::Unknown } else { Inside::Lines(lines) };
        Seen { missing: false, inside, keys: vec![key] }
    }

    pub fn photo(&self, path: &Path) -> Option<&Arc<Picture>> {
        self.photos.iter().find(|(known, _)| known == path).map(|(_, photo)| photo)
    }
}

/// None when the file is gone.
pub fn key_of(path: &Path, edge: u32) -> Option<ThumbnailKey> {
    use std::os::windows::fs::MetadataExt;
    if sample::holds(path) {
        return Some(sample::key(path.to_owned(), edge));
    }
    let about = std::fs::metadata(path).ok()?;
    Some(ThumbnailKey { path: path.to_owned(), modified: FileTime(about.last_write_time()), size: about.file_size(), edge })
}

/// Whether a path lies on a disk of this PC.
pub fn is_near(path: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::HSTRING;
    let text = path.to_string_lossy();
    let is_letter = text.as_bytes().get(1) == Some(&b':');
    // 3 is a fixed disk.
    is_letter && unsafe { GetDriveTypeW(&HSTRING::from(&text[..2])) } == 3
}

/// The beginning of a small text file.
fn first_lines(path: &Path, size: u64) -> Vec<String> {
    use std::io::Read;
    if size > 4 << 20 {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(3_000).read_to_end(&mut bytes));
    if read.is_err() || bytes.contains(&0) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    text.trim_start_matches('\u{FEFF}')
        .lines()
        .take(28)
        .map(|line| line.replace('\t', "    ").chars().take(90).collect())
        .collect()
}

/// The way to a folder as the last columns Trellis would show.
fn columns_to(folder: &Path) -> Vec<Column> {
    let mut way: Vec<&Path> = folder.ancestors().filter(|part| part.file_name().is_some()).take(3).collect();
    way.reverse();
    let mut columns: Vec<Column> = Vec::new();
    for step in &way {
        let Some(above) = step.parent() else { continue };
        let name = step.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut entries = entries_of(above, true);
        let place = entries.iter().position(|entry| entry.0 == name).unwrap_or_else(|| {
            entries.insert(0, (name.clone(), true, 0));
            0
        });
        // The chosen one stays in sight.
        let first = (place + 1).saturating_sub(ENTRIES);
        let entries = entries.into_iter().skip(first).take(ENTRIES).collect();
        columns.push(Column { width: 190.0, chosen: Some(place - first), entries });
    }
    columns.push(contents(folder));
    columns
}

fn contents(folder: &Path) -> Column {
    Column { width: 222.0, chosen: None, entries: entries_of(folder, false).into_iter().take(ENTRIES).collect() }
}

/// Names in a folder, folders first. Stops early in a very large one.
fn entries_of(folder: &Path, folders_only: bool) -> Vec<(String, bool, usize)> {
    use std::os::windows::fs::MetadataExt;
    let mut entries: Vec<(String, bool)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .take(600)
        .filter(|entry| entry.metadata().is_ok_and(|about| about.file_attributes() & 0x6 == 0))
        .filter_map(|entry| Some((entry.file_name().to_string_lossy().into_owned(), entry.file_type().ok()?.is_dir())))
        .filter(|entry| entry.1 || !folders_only)
        .collect();
    entries.sort_by_key(|(name, folder)| (!folder, name.to_lowercase()));
    entries.into_iter().map(|(name, folder)| (name, folder, 0)).collect()
}

/// The monitors of a desk side by side in an area, and every window on its monitor.
pub fn boards_of(desk: &Desk, area: Rect) -> (Vec<Board>, Vec<Face>) {
    let mut monitors: Vec<&Monitor> = Vec::new();
    for window in &desk.windows {
        let monitor = &window.place.monitor;
        if !monitors.iter().any(|known| known.name == monitor.name && known.area == monitor.area) && monitor.area.width() > 0 {
            monitors.push(monitor);
        }
    }
    let boards = arranged(&monitors, area);
    let face = |window: &DeskWindow| {
        let place = &window.place;
        let same = |known: &&&Monitor| known.name == place.monitor.name && known.area == place.monitor.area;
        let board = monitors.iter().position(|known| same(&known)).unwrap_or(0);
        let unit = place.monitor.dpi.max(48) as f32 / 96.0;
        let whole = place.stand == Stand::Maximized;
        let from = if whole { place.monitor.work } else { place.frame };
        let frame = Rect::new(
            (from.left - place.monitor.area.left) as f32 / unit,
            (from.top - place.monitor.area.top) as f32 / unit,
            from.width() as f32 / unit,
            from.height() as f32 / unit,
        );
        Face { board, frame, minimized: place.stand == Stand::Minimized, ..Face::of_window(window) }
    };
    (boards, desk.windows.iter().map(face).collect())
}

fn arranged(monitors: &[&Monitor], area: Rect) -> Vec<Board> {
    const GAP: f32 = 22.0;
    if monitors.is_empty() {
        return vec![Board { size: (1600.0, 1600.0 * area.h / area.w), area }];
    }
    let edge = |pick: fn(&Monitor) -> i32| monitors.iter().map(move |monitor| pick(monitor));
    let (left, top) = (edge(|m| m.area.left).min().unwrap_or(0), edge(|m| m.area.top).min().unwrap_or(0));
    let (right, bottom) = (edge(|m| m.area.right).max().unwrap_or(1), edge(|m| m.area.bottom).max().unwrap_or(1));
    let many = monitors.len() > 1;
    let gap = if many { GAP * area.w / 928.0 } else { 0.0 };
    let (width, height) = ((right - left).max(1) as f32, (bottom - top).max(1) as f32);
    let grow = (area.w / width).min(area.h / height);
    let (x, y) = (area.x + (area.w - width * grow) / 2.0, area.y + (area.h - height * grow) / 2.0);
    let board = |monitor: &&Monitor| {
        let own = monitor.area;
        let unit = monitor.dpi.max(48) as f32 / 96.0;
        let place = Rect::new(
            x + (own.left - left) as f32 * grow,
            y + (own.top - top) as f32 * grow,
            own.width() as f32 * grow,
            own.height() as f32 * grow,
        );
        // Monitors that touch each other stand a little apart here, in their own proportions.
        let part = if many { 1.0 - gap / place.w.max(place.h) } else { 1.0 };
        let area = place.centered(place.w * part, place.h * part);
        Board { size: (own.width() as f32 / unit, own.height() as f32 / unit), area }
    };
    monitors.iter().map(board).collect()
}

/// Places for windows whose places are not known, the most important one first.
/// Returns the numbers of those that got one, the one in front first.
pub fn scattered(faces: &mut [Face], most: usize) -> Vec<usize> {
    const PLACES: [Rect; 4] = [
        Rect::new(70.0, 90.0, 760.0, 770.0),
        Rect::new(620.0, 150.0, 910.0, 560.0),
        Rect::new(300.0, 330.0, 700.0, 480.0),
        Rect::new(980.0, 420.0, 560.0, 420.0),
    ];
    let single = faces.len() == 1;
    let count = faces.len().min(most).min(PLACES.len());
    for (face, place) in faces.iter_mut().zip(PLACES).take(count) {
        face.frame = if single { Rect::new(330.0, 90.0, 940.0, 770.0) } else { place };
        face.board = 0;
    }
    // The later one lies on top.
    (0..count).rev().collect()
}

/// Asks Windows where the open windows stand. Returns the monitors in a picture that is 1600 wide, and the numbers of
/// the windows from the front to the back. None when none of them is there. Runs on a worker.
pub fn stand(faces: &mut [Face]) -> Option<(Vec<Board>, Vec<usize>)> {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsIconic};
    use windows::core::BOOL;
    extern "system" fn next(window: HWND, list: LPARAM) -> BOOL {
        // The list lives until EnumWindows returns.
        unsafe { &mut *(list.0 as *mut Vec<isize>) }.push(window.0 as isize);
        true.into()
    }
    let mut order: Vec<isize> = Vec::new();
    let _ = unsafe { EnumWindows(Some(next), LPARAM(&raw mut order as isize)) };
    let monitors = tsuta_shell::monitors();
    let mut drawn: Vec<(usize, usize)> = Vec::new();
    for (index, face) in faces.iter_mut().enumerate() {
        let window = HWND(face.window as *mut _);
        let Some(depth) = order.iter().position(|known| *known == face.window) else { continue };
        let mut frame = RECT::default();
        let size = size_of_val(&frame) as u32;
        let asked = unsafe { DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut frame).cast(), size) };
        let minimized = unsafe { IsIconic(window) }.as_bool();
        let middle = ((frame.left + frame.right) / 2, (frame.top + frame.bottom) / 2);
        let holds = |monitor: &&Monitor| {
            let area = monitor.area;
            (area.left..area.right).contains(&middle.0) && (area.top..area.bottom).contains(&middle.1)
        };
        face.minimized = minimized || asked.is_err();
        if let Some(board) = monitors.iter().position(|monitor| holds(&monitor)).filter(|_| !face.minimized) {
            let monitor = &monitors[board];
            let unit = monitor.dpi.max(48) as f32 / 96.0;
            face.board = board;
            face.frame = Rect::new(
                (frame.left - monitor.area.left) as f32 / unit,
                (frame.top - monitor.area.top) as f32 / unit,
                (frame.right - frame.left) as f32 / unit,
                (frame.bottom - frame.top) as f32 / unit,
            );
        } else {
            face.minimized = true;
        }
        drawn.push((depth, index));
    }
    if drawn.is_empty() {
        return None;
    }
    drawn.sort();
    let boards = arranged(&monitors.iter().collect::<Vec<_>>(), Rect::new(0.0, 0.0, 1600.0, 900.0));
    Some((boards, drawn.into_iter().map(|(_, index)| index).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsuta_shell::Rect as Pixels;
    use tsuta_shell::workspace::desks::{Certainty, Place};

    fn monitor(name: &str, left: i32, width: i32, height: i32, dpi: u32) -> Monitor {
        let area = Pixels::new(left, 0, width, height);
        Monitor { handle: 0, name: name.into(), area, work: Pixels::new(left, 0, width, height - 40), dpi, primary: left == 0 }
    }

    fn window(monitor: &Monitor, frame: Pixels, stand: Stand) -> DeskWindow {
        DeskWindow {
            what: What::Program,
            certainty: Certainty::ProgramOnly,
            title: "겨울 온실 - Microsoft Edge".into(),
            path: Some(r"C:\Edge\msedge.exe".into()),
            app_id: None,
            place: Place { frame, stand, monitor: monitor.clone() },
        }
    }

    #[test]
    fn explorer_is_the_same_program_before_and_after_saving_a_folder() {
        let screen = monitor("a", 0, 1920, 1080, 96);
        let mut open = window(&screen, Pixels::new(200, 100, 700, 480), Stand::Usual);
        open.path = Some(r"C:\Windows\Explorer.EXE".into());
        open.app_id = Some("Microsoft.Windows.Explorer".into());
        open.title = "Home".into();
        let used = crate::state::Used { app: open.program().key, ..Default::default() };
        assert_eq!(Face::of_used(&used).kind, Kind::Explorer);
        assert_eq!(Face::of_window(&open).kind, Kind::Explorer);
        open.what = What::Folder(r"C:\Garden".into());
        open.app_id = None;
        assert_eq!(Face::of_used(&crate::state::Used { app: open.program().key, ..used }).kind, Kind::Explorer);
        let saved = Face::of_window(&open);
        assert_eq!((saved.kind, saved.name.as_str(), saved.is_document()), (Kind::Explorer, "Garden", false));
        open.path = Some(crate::demo::TRELLIS.into());
        assert_eq!(Face::of_window(&open).kind, Kind::Folder);
    }

    #[test]
    fn windows_keep_their_share_of_the_monitor() {
        let screen = monitor("a", 0, 3200, 1800, 192);
        let windows = vec![
            window(&screen, Pixels::new(200, 100, 1000, 800), Stand::Usual),
            window(&screen, Pixels::new(0, 0, 10, 10), Stand::Maximized),
        ];
        let desk = Desk { id: 1, name: String::new(), note: String::new(), windows };
        let area = Rect::new(0.0, 0.0, 928.0, 522.0);
        let (boards, faces) = boards_of(&desk, area);
        assert_eq!(boards, [Board { size: (1600.0, 900.0), area }]);
        assert_eq!(faces[0].frame, Rect::new(100.0, 50.0, 500.0, 400.0));
        assert_eq!(faces[1].frame, Rect::new(0.0, 0.0, 1600.0, 880.0));
        assert_eq!((faces[0].kind, &*faces[0].name), (Kind::Page, "겨울 온실"));
    }

    #[test]
    fn several_monitors_stand_side_by_side() {
        let (one, other) = (monitor("a", 0, 1920, 1080, 96), monitor("b", 1920, 2560, 1440, 144));
        let frame = Pixels::new(2000, 100, 300, 300);
        let windows = vec![window(&other, frame, Stand::Usual), window(&one, frame, Stand::Minimized)];
        let desk = Desk { id: 1, name: String::new(), note: String::new(), windows };
        let area = Rect::new(0.0, 0.0, 928.0, 522.0);
        let (boards, faces) = boards_of(&desk, area);
        assert_eq!(boards.len(), 2);
        assert!(boards[1].area.right() < boards[0].area.x);
        assert!(boards.iter().all(|board| area.overlap(board.area) == board.area));
        assert_eq!((faces[0].board, faces[1].board, faces[1].minimized), (0, 1, true));
        let share = boards[0].area.w / boards[0].area.h;
        assert!((share - 16.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn folders_and_texts_are_read_from_the_disk() {
        let root = std::env::temp_dir().join(format!("tsuta-resume-faces-{}", std::process::id()));
        let folder = root.join("온실").join("관찰");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(root.join("세미나")).unwrap();
        std::fs::write(folder.join("a.py"), "import a\n\tb").unwrap();
        let columns = columns_to(&folder);
        assert_eq!(columns.len(), 4);
        assert_eq!(columns[1].entries.iter().map(|entry| &*entry.0).collect::<Vec<_>>(), ["세미나", "온실"]);
        assert_eq!((columns[1].chosen, columns[2].chosen, columns[3].chosen), (Some(1), Some(0), None));
        assert_eq!(columns[3].entries, [("a.py".to_owned(), false, 0)]);
        let face = Face { kind: Kind::Code, path: Some(folder.join("a.py")), ..Face::default() };
        let seen = face.look();
        assert_eq!(seen.inside, Inside::Lines(vec!["import a".into(), "    b".into()]));
        assert_eq!((seen.missing, seen.keys.len()), (false, 1));
        assert!(Face { path: Some(folder.join("b.py")), ..face }.look().missing);
        std::fs::remove_file(folder.join("a.py")).unwrap();
        for empty in [folder.clone(), root.join("온실"), root.join("세미나"), root] {
            std::fs::remove_dir(empty).unwrap();
        }
    }
}
