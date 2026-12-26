//! What is chosen, large and with its facts.

use super::*;
use crate::canvas::{Align, Keep};
use crate::format::{self, Kind};
use trellis_files::api::{Entry, PreviewBody};
use trellis_words::words;

const NAME: Style = Style::new(18.0, Weight::Bold);
const FACT: Style = Style::new(13.0, Weight::Medium);

impl App {
    pub(super) fn paint_preview(&mut self, canvas: &mut Canvas, area: Rect) {
        let theme = self.theme;
        let edge = Rect::new(area.x - 2.0, area.y, 7.0, area.h);
        self.react(area, Target::Blank);
        self.react(edge, Target::PreviewEdge);
        let held = self.press.is_some_and(|press| press.target == Target::PreviewEdge);
        if held || self.hot(edge) {
            canvas.round(Rect::new(area.x + 1.0, area.y + 8.0, 2.0, area.h - 24.0), 1.0, theme.accent.alpha(0.45));
        }
        let inner = Rect::new(area.x + 12.0, area.y + 2.0, area.w - 24.0, area.h - 14.0);
        let several = match self.found() {
            Some(find) => find.selection.chosen.len(),
            None => self.pane().column().map_or(0, |column| column.selection.chosen.len()),
        };
        if several > 1 {
            self.paint_several(canvas, inner);
        } else if let Some(entry) = self.subject.entry.clone() {
            // The panel may come into sight long after the file was chosen, in a window that grew.
            if self.subject.edge == 0 && self.subject.due.is_none() && !entry.folder {
                self.ask_preview();
            }
            let most = (inner.h - 190.0).min(inner.h * 0.62).max(90.0);
            let bottom = match self.subject.weighing {
                Some(_) => self.paint_weights(canvas, Rect { h: most, ..inner }),
                None => self.paint_body(canvas, Rect { h: most, ..inner }, &entry),
            };
            self.paint_facts(
                canvas,
                Rect::new(inner.x + 2.0, bottom + 14.0, inner.w - 4.0, inner.bottom() - bottom - 14.0),
                &entry,
            );
        } else {
            self.paint_folder_card(canvas, inner);
        }
    }

    fn paint_facts(&mut self, canvas: &mut Canvas, area: Rect, entry: &Entry) {
        let theme = self.theme;
        let name = entry.name.to_string_lossy();
        let height = canvas.paragraph_height(&name, area.w, NAME);
        let mut y = area.y;
        if height > NAME.line_height() * 2.5 {
            let place = Rect::new(area.x, y, area.w, NAME.line_height());
            if canvas.text(&name, place, NAME.keeping(Keep::Ends), theme.ink) {
                self.hint(place, &name);
            }
            y = place.bottom();
        } else {
            y += canvas.paragraph(&name, Rect::new(area.x, y, area.w, height), NAME, theme.ink);
        }
        let facts = self.subject.facts.clone();
        let kind = match facts.type_name.as_str() {
            "" if entry.folder => words().folder.to_owned(),
            "" => name.rfind('.').map_or(words().file.to_owned(), |dot| (words().file_type)(&name[dot + 1..].to_uppercase())),
            kind => kind.to_owned(),
        };
        let line = if entry.folder { kind } else { format!("{kind} · {}", format::size(entry.size)) };
        canvas.text(&line, Rect::new(area.x, y + 1.0, area.w, 20.0), FACT, theme.ink_soft);
        y += 32.0;

        let mut rows: Vec<(&str, String)> = Vec::new();
        if entry.folder {
            let open = self.pane().columns.iter().find(|column| column.path == self.subject.path);
            if let Some(listing) = open.and_then(|column| column.listing.as_ref()) {
                rows.push((words().contents, (words().folder_files)(listing.folders as u64, listing.files as u64)));
            }
        }
        if let Some((width, height)) = facts.pixels {
            rows.push((words().pixels, format!("{width} × {height}")));
        }
        if let Some(time) = facts.duration {
            rows.push((words().length, format::duration(time)));
        }
        let kind = Kind::of(&entry.name);
        if let Some(PreviewBody::Tables(tables)) = self.subject.body.as_ref().filter(|_| kind == Kind::Excel) {
            rows.push((words().sheets, (words().sheet_count)(tables.len())));
        }
        let pages = match &self.subject.paper {
            _ if kind == Kind::Excel => None,
            // A text that was cut into pieces only for the preview.
            Some(paper) if !paper.has_ground() => None,
            Some(paper) if paper.is_complete() => Some(paper.count() as u32),
            _ => facts.pages,
        };
        if let Some(pages) = pages {
            let slides = kind == Kind::Slides;
            let (label, unit) =
                if slides { (words().slides, words().slide_suffix) } else { (words().pages, words().page_suffix) };
            rows.push((label, format!("{}{unit}", format::count(pages.into()))));
        }
        if let Some(time) = facts.taken {
            rows.push((words().taken, format::time(time)));
        }
        if let Some(camera) = facts.camera {
            rows.push((words().camera, camera));
        }
        rows.push((words().modified, format::file_time(entry.modified)));
        rows.push((words().created, format::file_time(entry.created)));
        if entry.online_only {
            rows.push((words().storage, words().online_only.to_owned()));
        }
        if entry.folder && !entry.online_only {
            y = self.paint_total(canvas, Rect::new(area.x, y, area.w, 29.0));
        }
        for (index, (label, value)) in rows.iter().filter(|(_, value)| !value.is_empty()).enumerate() {
            // The tags keep their place at the end.
            if y + 28.0 + 29.0 > area.bottom() {
                break;
            }
            if index > 0 || entry.folder {
                canvas.fill(Rect::new(area.x, y, area.w, 1.0), theme.line);
            }
            let width = canvas.width(label, FACT).ceil().max(58.0);
            canvas.text(label, Rect::new(area.x, y, width, 29.0), FACT, theme.ink_soft);
            let place = Rect::new(area.x + width + 4.0, y, area.w - width - 4.0, 29.0);
            if canvas.text(value, place, FACT, theme.ink) {
                self.hint(place, value);
            }
            y += 29.0;
        }
        if y + 28.0 <= area.bottom() {
            self.paint_tags(canvas, Rect::new(area.x, y, area.w, 29.0));
        }
    }

    /// The tags of the file. A click opens the list of all tags.
    fn paint_tags(&mut self, canvas: &mut Canvas, area: Rect) {
        let theme = self.theme;
        canvas.fill(Rect { h: 1.0, ..area }, theme.line);
        canvas.text(words().tags, Rect { w: 58.0, ..area }, FACT, theme.ink_soft);
        let place = Rect::new(area.x + 62.0, area.y, area.w - 62.0, area.h);
        let button = Rect::new(place.x - 7.0, area.y + 2.5, place.w + 7.0, 25.0);
        self.react(button, Target::Command(Command::Tags));
        if self.hot(button) {
            canvas.round(button, 7.0, if self.pressed(button) { theme.press } else { theme.hover });
        }
        let tags = self.tags_of(&self.subject.path);
        if tags.is_empty() {
            canvas.icon(Icon::Plus, Rect::new(place.x - 2.0, area.center().y - 8.0, 16.0, 16.0), 1.6, theme.ink_faint);
            self.hint(button, words().add_tags);
            return;
        }
        let mut x = place.x;
        for tag in &tags {
            let room = place.right() - x - 16.0;
            if room < 24.0 {
                break;
            }
            let width = canvas.width(&tag.name, FACT) + 1.0;
            canvas.circle(Point { x: x + 5.0, y: area.center().y }, 5.0, tag.shade());
            canvas.text(&tag.name, Rect::new(x + 16.0, area.y, width.min(room), area.h), FACT, theme.ink);
            x += width + 30.0;
        }
        let names: Vec<_> = tags.iter().map(|tag| tag.name.as_str()).collect();
        self.hint(button, &names.join(", "));
    }

    /// Size of a folder with everything below it, counted when asked for.
    fn paint_total(&mut self, canvas: &mut Canvas, area: Rect) -> f32 {
        let theme = self.theme;
        canvas.text(words().size, Rect { w: 58.0, ..area }, FACT, theme.ink_soft);
        let place = Rect::new(area.x + 62.0, area.y, area.w - 62.0, area.h);
        match &self.subject.weighing {
            Some(weighing) => {
                canvas.text(&map::sum(&weighing.total()), place, FACT, theme.ink);
            }
            None => {
                let button = Rect::new(place.x - 8.0, area.y + 2.0, canvas.width(words().calculate, SMALL_BOLD) + 18.0, 25.0);
                self.react(button, Target::Command(Command::MeasureFolder));
                canvas.round(button, 12.5, if self.hot(button) { theme.accent_soft.fade(1.7) } else { theme.accent_soft });
                canvas.text(words().calculate, button, SMALL_BOLD.aligned(Align::Center), theme.accent);
            }
        }
        area.bottom()
    }

    fn paint_several(&mut self, canvas: &mut Canvas, area: Rect) {
        let theme = self.theme;
        let (mut folders, mut files, mut bytes) = (0u64, 0u64, 0u64);
        let mut shown: Vec<(Entry, std::path::PathBuf)> = Vec::new();
        let mut add = |entry: &Entry, folder: &std::path::Path| {
            if entry.folder {
                folders += 1
            } else {
                files += 1
            }
            bytes = bytes.saturating_add(entry.size);
            if shown.len() < 3 {
                shown.push((entry.clone(), folder.join(&entry.name)));
            }
        };
        if let Some(find) = self.found() {
            find.selection
                .chosen
                .iter()
                .filter_map(|row| find.found.get(*row))
                .for_each(|found| add(&found.entry, &found.folder));
        } else if let Some(column) = self.pane().column() {
            column.chosen().for_each(|entry| add(entry, &column.path));
        }
        let sheet = Rect { h: (area.w * 0.62).min(area.h * 0.5), ..area };
        canvas.round(sheet, 12.0, theme.sheet);
        // A pile, with the first item in front.
        let pile = sheet.centered(100.0 + 26.0 * (shown.len().max(1) - 1) as f32, 100.0);
        for (index, (entry, path)) in shown.iter().enumerate().rev() {
            let behind = index as f32;
            let size = pile.h - 12.0 * behind;
            let place = Rect::new(pile.x + 100.0 + 26.0 * behind - size, pile.center().y - size / 2.0, size, size);
            if entry.folder {
                let ground = if theme.dark { theme.ground } else { Color::rgb(0xFFFFFF) };
                let color = theme.folder.mix(ground, 0.34 * behind);
                self.paint_folder(
                    canvas,
                    path,
                    Some(entry),
                    place.moved(0.0, -4.0 * behind).inset(size * 0.1, size * 0.1),
                    color,
                    1.0,
                );
            } else {
                self.paint_file_icon(canvas, entry, path, place);
            }
        }
        let title = Rect::new(area.x + 2.0, sheet.bottom() + 14.0, area.w - 4.0, NAME.line_height());
        canvas.text(&(words().selected)(&format::count(folders + files)), title, NAME, theme.ink);
        let mut parts = Vec::new();
        if folders > 0 {
            parts.push((words().folders)(folders));
        }
        if files > 0 {
            parts.push((words().files_size)(files, &format::size(bytes)));
        }
        canvas.text(&parts.join(", "), Rect::new(title.x, title.bottom() + 1.0, title.w, 20.0), FACT, theme.ink_soft);
    }

    /// Nothing is chosen, so the open folder tells about itself.
    fn paint_folder_card(&mut self, canvas: &mut Canvas, area: Rect) {
        let theme = self.theme;
        let pane = self.pane();
        let Some(column) = pane.columns.last() else {
            return;
        };
        let name = if pane.columns.len() == 1 {
            self.label(&column.path, pane.from_drive)
        } else {
            column.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
        };
        let listing = column.listing.clone();
        let sheet = Rect { h: (area.w * 0.62).min(area.h * 0.5), ..area };
        canvas.round(sheet, 12.0, theme.sheet);
        self.paint_folder(canvas, &column.path.clone(), None, sheet.centered(96.0, 96.0), theme.folder, 1.0);
        if self.found().is_none() {
            self.react(sheet, Target::PreviewPicture);
            self.hint(sheet, words().map_hint);
        }
        let title = Rect::new(area.x + 2.0, sheet.bottom() + 14.0, area.w - 4.0, NAME.line_height());
        if canvas.text(&name, title, NAME.keeping(Keep::Ends), theme.ink) {
            self.hint(title, &name);
        }
        if let Some(listing) = listing {
            let mut text = (words().folder_files)(listing.folders as u64, listing.files as u64);
            if listing.bytes > 0 {
                text.push_str(&format!(" · {}", format::size(listing.bytes)));
            }
            canvas.text(&text, Rect::new(title.x, title.bottom() + 1.0, title.w, 20.0), FACT, theme.ink_soft);
        }
    }
}
