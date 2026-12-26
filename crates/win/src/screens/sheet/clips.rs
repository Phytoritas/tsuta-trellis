//! 클립보드. What was copied before, by its kind, with a look at the chosen piece.

use super::Sheet;
use super::columns::{Branch, Card, Mark, Top, two_lines};
use super::layout::*;
use super::pen::{self, Button, Look};
use super::places::{Deed, Section, Spot, Zone};
use crate::demo;
use crate::panel::{Cx, View};
use crate::state::{Clip, Command, Copied};
use crate::words::{self, either};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use trellis_files::api::{FileTime, PreviewBody, ThumbnailKey};
use tsuta_index::Moment;
use tsuta_ui::canvas::Canvas;
use tsuta_ui::desk::ROW_HEIGHT;
use tsuta_ui::geometry::{Color, Point, Rect};
use tsuta_ui::icons::Icon;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::core::HSTRING;

/// The side of the small picture in a row.
const SIGN: f32 = 30.0;
/// Files whose small pictures are asked for.
const MOST: usize = 60;

/// What the disk knows about the first file of each piece.
pub struct Seen(HashMap<u64, ThumbnailKey>);

/// The rows of the first column.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    All,
    Photos,
    Texts,
    Links,
    Colours,
    Files,
    Pinned,
}

impl Kind {
    const ALL: [Kind; 7] = [Kind::All, Kind::Photos, Kind::Texts, Kind::Links, Kind::Colours, Kind::Files, Kind::Pinned];

    fn holds(self, clip: &Clip) -> bool {
        match self {
            Kind::All => true,
            Kind::Photos => is_photo(clip),
            Kind::Texts => matches!(clip.kind, Copied::Text),
            Kind::Links => matches!(clip.kind, Copied::Link),
            Kind::Colours => matches!(clip.kind, Copied::Colour(_)),
            Kind::Files => matches!(clip.kind, Copied::Files) && !is_photo(clip),
            Kind::Pinned => clip.pinned,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::All => either("모두", "All"),
            Kind::Photos => either("사진", "Pictures"),
            Kind::Texts => either("글", "Texts"),
            Kind::Links => either("링크", "Links"),
            Kind::Colours => either("색", "Colors"),
            Kind::Files => either("파일", "Files"),
            Kind::Pinned => either("고정한 것", "Pinned"),
        }
    }
}

fn is_photo(clip: &Clip) -> bool {
    const ENDINGS: [&str; 10] = ["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "tif", "tiff", "avif"];
    let ending = |path: &PathBuf| path.extension().map(|ending| ending.to_string_lossy().to_lowercase());
    match clip.kind {
        Copied::Picture(_) => true,
        Copied::Files => clip.files.first().and_then(ending).is_some_and(|ending| ENDINGS.contains(&&*ending)),
        _ => false,
    }
}

pub(super) fn kind_name(clip: &Clip) -> &'static str {
    match clip.kind {
        Copied::Text => either("글", "Text"),
        Copied::Link => either("링크", "Link"),
        Copied::Colour(_) => either("색", "Color"),
        Copied::Files if !is_photo(clip) => either("파일", "Files"),
        _ => either("사진", "Picture"),
    }
}

/// Where it was copied from, or what it is when nobody knows.
pub(super) fn from(clip: &Clip) -> &str {
    if clip.from.is_empty() { kind_name(clip) } else { &clip.from }
}

fn color_of([red, green, blue]: [u8; 3]) -> Color {
    Color::rgb(u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue))
}

/// 오후 1:48, 어제, or the day.
fn copied_at(then: Moment, now: Moment, whole: bool) -> String {
    let clock = words::clock(then.minute);
    let day = match now.date.days() - then.date.days() {
        0 if !whole => return clock,
        0 => words::today().to_owned(),
        1 => either("어제", "Yesterday").to_owned(),
        _ => words::day(then.date),
    };
    if whole { format!("{day} {clock}") } else { day }
}

/// 1.2 MB.
fn size_words(bytes: u64) -> String {
    match bytes as f64 {
        bytes if bytes < 1024.0 => format!("{bytes} B"),
        bytes if bytes < 1024.0 * 1024.0 => format!("{:.0} KB", bytes / 1024.0),
        bytes if bytes < 1024.0 * 1024.0 * 1024.0 => format!("{:.1} MB", bytes / 1024.0 / 1024.0),
        bytes => format!("{:.1} GB", bytes / 1024.0 / 1024.0 / 1024.0),
    }
}

/// Asks the disk about a file. A drive that sleeps or a server far away must not hold anything up.
fn key_of(path: &Path, edge: u32) -> Option<ThumbnailKey> {
    use std::os::windows::fs::MetadataExt;
    if path.starts_with(demo::folder()) {
        return Some(ThumbnailKey { path: path.to_owned(), modified: FileTime(0), size: 0, edge });
    }
    let text = path.to_string_lossy();
    let is_letter = text.is_char_boundary(2) && text.as_bytes().get(1) == Some(&b':');
    // 3 is a fixed disk.
    if !is_letter || unsafe { GetDriveTypeW(&HSTRING::from(&text[..2])) } != 3 {
        return None;
    }
    let about = std::fs::metadata(path).ok().filter(|about| about.is_file())?;
    Some(ThumbnailKey { path: path.to_owned(), modified: FileTime(about.last_write_time()), size: about.file_size(), edge })
}

impl Sheet {
    fn kinds(view: &View) -> Vec<Kind> {
        let clips = &view.state.clips;
        // Other files than photos are rare, so their row comes only with them.
        Kind::ALL.into_iter().filter(|kind| *kind != Kind::Files || clips.iter().any(|clip| kind.holds(clip))).collect()
    }

    pub(super) fn clip_kinds(&self, view: &View) -> Vec<Branch> {
        let clips = &view.state.clips;
        let branch = |kind: Kind| {
            let icon = match kind {
                Kind::All => Icon::Columns,
                Kind::Photos => Icon::Photo,
                Kind::Texts => Icon::Document,
                Kind::Links => Icon::Link,
                Kind::Colours => Icon::Sun,
                Kind::Files => Icon::FolderLine,
                Kind::Pinned => Icon::Pin,
            };
            let mut mine = clips.iter().filter(|clip| kind.holds(clip));
            let first = mine.next();
            let branch = Branch::counted(icon, kind.name(), mine.count() + usize::from(first.is_some()));
            match first.map(|clip| &clip.kind) {
                Some(Copied::Colour(color)) if kind == Kind::Colours => Branch { mark: Mark::Dot(color_of(*color)), ..branch },
                _ => branch,
            }
        };
        Sheet::kinds(view).into_iter().map(branch).collect()
    }

    pub(super) fn clips_shown(&self, view: &View) -> Vec<u64> {
        let kind = Sheet::kinds(view).get(self.branch()).copied().unwrap_or(Kind::All);
        view.state.clips.iter().filter(|clip| kind.holds(clip)).map(|clip| clip.id).collect()
    }

    pub(super) fn no_clips(&self) -> (&'static str, &'static str) {
        if self.section == Section::Clips && self.branch() > 0 {
            return (either("여기에는 아직 없어요", "Nothing here yet"), either("다른 칸을 골라 보세요", "Try another kind"));
        }
        (
            either("아직 비어 있어요", "Still empty"),
            either("복사한 글, 사진, 파일이 여기에 모여요", "Texts, pictures and files you copy gather here"),
        )
    }

    pub(super) fn paint_clip_sign(&self, canvas: &mut Canvas, view: &View, clip: &Clip, center: Point, look: Look) {
        let area = Rect::new(center.x - SIGN / 2.0, center.y - SIGN / 2.0, SIGN, SIGN);
        let photo = self.faces.get(&clip.id).and_then(|key| view.state.thumbnails.get(key)?.as_ref());
        match (&clip.kind, photo) {
            (Copied::Colour(color), _) => {
                canvas.round(area, 6.6, color_of(*color));
                canvas.outline(area, 6.6, 0.5, look.ink.alpha(0.2));
            }
            (Copied::Link, _) => pen::sign(canvas, Icon::Link, center, 20.0, look.soft),
            (Copied::Text, _) => pen::page(canvas, view, center, 24.0, look),
            (Copied::Picture(photo), _) | (_, Some(photo)) => pen::photo(canvas, photo, area, 6.6, look.ink),
            (Copied::Files, None) => {
                canvas.round(area, 6.6, look.ink.alpha(0.08));
                let icon = if is_photo(clip) { Icon::Photo } else { Icon::FolderLine };
                pen::sign(canvas, icon, center, 16.0, look.soft);
            }
        }
    }

    pub(super) fn paint_clip_row(&self, canvas: &mut Canvas, view: &View, id: u64, row: Rect, look: Look) {
        let Some(clip) = view.state.clips.iter().find(|clip| clip.id == id) else { return };
        self.paint_clip_sign(canvas, view, clip, Point { x: row.x + 24.0, y: row.center().y }, look);
        let copied = self.copied.is_some_and(|(copied, _)| copied == id);
        let mut inside = row;
        if clip.pinned || copied {
            let center = Point { x: row.right() - 20.0, y: row.center().y };
            pen::sign(canvas, if copied { Icon::Check } else { Icon::Pin }, center, 15.0, look.accent);
            inside.w -= 22.0;
        }
        let time = clip.copied.map_or(String::new(), |then| copied_at(then, view.state.now, false));
        two_lines(canvas, view, inside, (&clip.title, from(clip), &time), look);
    }

    pub(super) fn clip_card(&self, view: &View) -> Option<Card> {
        let clip = view.state.clips.iter().find(|clip| Some(clip.id) == self.chosen())?;
        let preview = view.state.preview.as_ref().filter(|preview| clip.files.first() == Some(&preview.path));
        let mut facts = Vec::new();
        let (mut title, mut note) = (clip.title.clone(), String::new());
        let top = match &clip.kind {
            Copied::Text => {
                let count = clip.words.chars().count();
                let most = count >= crate::engines::MOST_WORDS;
                let count = if most { format!("{count}+") } else { count.to_string() };
                facts.push((either("글자 수", "Letters"), count));
                Top::Words(if clip.words.is_empty() { clip.title.clone() } else { clip.words.trim().to_owned() })
            }
            Copied::Link => {
                note = clip.words.to_string();
                Top::None
            }
            Copied::Colour(color) => {
                let [red, green, blue] = color;
                title = format!("#{red:02X}{green:02X}{blue:02X}");
                facts.push(("RGB", format!("{red}, {green}, {blue}")));
                Top::Colour(color_of(*color))
            }
            Copied::Files | Copied::Picture(_) => {
                let pixels = clip.size.or_else(|| preview.and_then(|preview| preview.facts.pixels));
                if let Some((width, height)) = pixels {
                    facts.push((either("해상도", "Size"), format!("{width} × {height}")));
                }
                let size = self.faces.get(&clip.id).filter(|key| key.size > 0).map(|key| size_words(key.size));
                facts.extend(size.map(|size| (either("크기", "On disk"), size)));
                if clip.files.len() > 1 {
                    facts.push((either("파일 수", "Files"), clip.files.len().to_string()));
                }
                match (preview.map(|preview| &preview.body), &clip.kind) {
                    (Some(PreviewBody::Picture(photo)), _) | (_, Copied::Picture(photo)) => Top::Photo(photo.clone()),
                    (None, _) if !clip.files.is_empty() => Top::Blank(None),
                    _ => Top::Blank(Some(Icon::FolderLine)),
                }
            }
        };
        let time = clip.copied.map_or(String::new(), |then| copied_at(then, view.state.now, true));
        facts.push((either("복사한 때", "Copied"), time));
        facts.push((either("복사한 곳", "From"), clip.from.clone()));
        Some(Card { top, title, note, facts })
    }

    pub(super) fn clip_deeds(&self, view: &View) -> Vec<(Deed, Button)> {
        let Some(clip) = view.state.clips.iter().find(|clip| Some(clip.id) == self.chosen()) else { return Vec::new() };
        let pin = if clip.pinned { words::unpin() } else { either("고정하기", "Pin") };
        vec![
            (Deed::Paste, Button::main(either("붙여넣기", "Paste"))),
            (Deed::Copy, Button::new(either("다시 복사", "Copy again"))),
            (Deed::Pin, Button::new(pin)),
            (Deed::Remove, Button::new(either("삭제", "Remove"))),
        ]
    }

    /// The quiet row at the lower end of the first column.
    fn clear_row(&self) -> Rect {
        let column = self.frame.branches;
        Rect::new(column.x, column.bottom() - ROW_HEIGHT, column.w, ROW_HEIGHT)
    }

    pub(super) fn lay_clear(&mut self, view: &View) {
        let row = self.clear_row();
        let fits = self.branches.len() as f32 * BRANCH <= row.y - self.frame.branches.y;
        if fits && view.state.clips.iter().any(|clip| !clip.pinned) {
            self.put(Zone::Branches, Spot::ClearClips, row);
        }
    }

    pub(super) fn paint_clear(&self, canvas: &mut Canvas, view: &View) {
        let Some(row) = self.area_of(&Spot::ClearClips) else { return };
        let color = if self.is_hovered(&Spot::ClearClips) { view.desk.ink } else { view.desk.ink_soft };
        pen::sign(canvas, Icon::Trash, Point { x: row.x + 18.0, y: row.center().y }, 15.0, color);
        canvas.text(either("비우기", "Clear"), Rect::new(row.x + 36.0, row.y, row.w - 44.0, row.h), pen::body(view), color);
    }

    /// Asks a worker for the small pictures, and for a large one of the chosen piece.
    pub(super) fn fetch_photos(&mut self, cx: &mut Cx) {
        let clips = &cx.view.state.clips;
        let edge = (SIGN * 1.5 * cx.view.scale).ceil() as u32;
        let files: Vec<(u64, PathBuf)> =
            clips.iter().filter_map(|clip| Some((clip.id, clip.files.first()?.clone()))).take(MOST).collect();
        if files != self.asked {
            self.asked.clone_from(&files);
            cx.orders.work(move || Seen(files.into_iter().filter_map(|(id, path)| Some((id, key_of(&path, edge)?))).collect()));
        }
        if self.section != Section::Clips {
            return;
        }
        let chosen = clips.iter().find(|clip| Some(clip.id) == self.chosen());
        let Some(path) = chosen.and_then(|clip| clip.files.first()) else { return };
        if self.large.as_ref() != Some(path) {
            self.large = Some(path.clone());
            let wide = (self.frame.details.w * cx.view.scale).ceil() as u32;
            cx.send(Command::Preview(path.clone(), wide * 5 / 4));
        }
    }

    pub(super) fn seen(&mut self, seen: Seen, cx: &mut Cx) {
        self.faces = seen.0;
        if !self.find.showing {
            self.ask_for_faces(cx);
        }
    }

    pub(super) fn ask_for_faces(&self, cx: &mut Cx) {
        let mut wanted: Vec<ThumbnailKey> = self.faces.values().cloned().collect();
        wanted.sort_by(|one, other| one.path.cmp(&other.path));
        if !wanted.is_empty() {
            cx.send(Command::Thumbnails(wanted));
        }
    }

    /// What stands below the kinds, and the lines beside the details.
    pub(super) fn lay_beside_branches(&mut self, canvas: &mut Canvas, view: &View) {
        match self.section {
            Section::Clips => self.lay_clear(view),
            Section::Plans => self.lay_small_month(canvas, view),
            _ => {}
        }
    }

    pub(super) fn paint_beside_branches(&self, canvas: &mut Canvas, view: &View) {
        match self.section {
            Section::Clips => self.paint_clear(canvas, view),
            Section::Plans => self.paint_small_month(canvas, view),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trellis_words::Language;

    #[test]
    fn times_and_sizes_are_short() {
        let _turn = words::speak(Language::Korean);
        let now = Moment { date: demo::DAY, minute: 864 };
        let then = |days: i64| Moment { date: now.date.plus(-days), minute: 828 };
        let row = [0, 1, 5].map(|days| copied_at(then(days), now, false));
        assert_eq!(row, ["오후 1:48", "어제", "12월 19일"]);
        assert_eq!(copied_at(then(0), now, true), "오늘 오후 1:48");
        assert_eq!((size_words(900), size_words(1_258_291)), ("900 B".into(), "1.2 MB".into()));
    }

    #[test]
    fn files_far_away_are_not_asked_for() {
        let _turn = words::speak(Language::Korean);
        assert_eq!(key_of(Path::new(r"\\server\share\photo.jpg"), 60), None);
        assert_eq!(key_of(Path::new("가나"), 60), None);
        assert!(key_of(&demo::path_of("토마토 잎.jpg"), 60).is_some());
    }
}
