//! The content of a file, in the panel and in the large view. Pictures, the pages of documents, text and tables.

use super::*;
use crate::canvas::{Align, Keep};
use crate::geometry::Glide;
use crate::paper::Lay;
use crate::sheet::Column;
use std::borrow::Cow;
use trellis_files::api::{Entry, PreviewBody};
use trellis_words::words;

/// Free space above the first page and below the last one in the large view.
pub const ABOVE: f32 = 30.0;
const BELOW: f32 = 76.0;
/// Free space at both sides of the large view.
const SIDE: f32 = 46.0;
/// A page is at least this wide in the large view, so its letters are easy to read.
const READING: f32 = 880.0;
/// So large a point becomes in a text without pages of its own. Its letters are about 18 high then.
const POINT: f32 = 1.45;
/// The names of the tables in a workbook.
const NAMES: f32 = 34.0;
const WHITE: Color = Color::rgb(0xFFFFFF);

/// The panel.
impl App {
    /// The content itself. Returns where it ends.
    pub(super) fn paint_body(&mut self, canvas: &mut Canvas, area: Rect, entry: &Entry) -> f32 {
        let theme = self.theme;
        let scale = canvas.scale();
        match self.subject.body.clone() {
            Some(PreviewBody::Picture(picture)) => {
                let natural = self.subject.facts.pixels.unwrap_or((picture.width, picture.height));
                let (width, height) = (picture.width as f32, picture.height as f32);
                let grow = (area.w / width).min(area.h / height);
                let fits = grow.min((natural.0 as f32 / width).max(1.0) / scale.min(1.0));
                let (w, h) = (canvas.snap(width * fits), canvas.snap(height * fits));
                let place = Rect::new(canvas.snap(area.x + (area.w - w) / 2.0), area.y, w, h);
                let radius = 12.0f32.min(w.min(h) / 4.0);
                canvas.picture(&picture, place, radius, 1.0);
                canvas.outline(place, radius, 1.0, theme.rim.fade(0.6));
                self.react(place, Target::PreviewPicture);
                self.hint(place, words().preview_hint);
                place.bottom()
            }
            Some(PreviewBody::Pages(_)) if self.has_pages() => self.paint_document(canvas, area),
            Some(body @ (PreviewBody::Text { .. } | PreviewBody::Tables(_))) => {
                let sheet = &mut self.subject.sheet;
                sheet.fit(canvas, area.w - 24.0, false);
                let rows = sheet.head(false) + sheet.count(false) as f32 * sheet.line(false);
                let names = if has_names(&body) { NAMES } else { 0.0 };
                let card = Rect { h: (rows + 24.0 + names).clamp(80.0, area.h), ..area };
                canvas.round(card, 12.0, theme.sheet);
                canvas.outline(card, 12.0, 1.0, theme.rim.fade(0.5));
                self.react(card, Target::PreviewSheet);
                self.paint_sheet(canvas, Rect { h: card.h - names, ..card }, 12.0, false);
                if names > 0.0 {
                    self.paint_table_names(canvas, Rect::new(card.x, card.bottom() - names, card.w, names), false);
                }
                card.bottom()
            }
            Some(PreviewBody::Icon(picture)) => {
                let card = Rect { h: (area.w * 0.62).min(area.h), ..area };
                canvas.round(card, 12.0, theme.sheet);
                let side = (card.h * 0.55).min(picture.width as f32 / scale.min(1.0));
                canvas.picture(&picture, card.centered(side, side), 0.0, 1.0);
                card.bottom()
            }
            body => {
                let card = Rect { h: (area.w * 0.62).min(area.h), ..area };
                canvas.round(card, 12.0, theme.sheet);
                self.paint_without_content(canvas, card, entry, body, 92.0);
                if entry.folder {
                    self.react(card, Target::PreviewPicture);
                    self.hint(card, words().map_hint);
                }
                card.bottom()
            }
        }
    }

    fn has_pages(&self) -> bool {
        self.subject.paper.as_ref().is_some_and(|paper| paper.count() > 0)
    }

    /// The sign of the file, with the reason why there is no more, or while the content is being read.
    fn paint_without_content(&mut self, canvas: &mut Canvas, card: Rect, entry: &Entry, body: Option<PreviewBody>, size: f32) {
        let path = self.subject.path.clone();
        let icon = card.centered(size, size);
        if let Some(PreviewBody::Message(message)) = body {
            let style = SMALL.aligned(Align::Center);
            let width = card.w - 28.0;
            let height = canvas.paragraph_height(&message, width, style);
            let icon = icon.moved(0.0, -height / 2.0 - 4.0);
            self.paint_file_icon(canvas, entry, &path, icon);
            let place = Rect::new(card.x + 14.0, icon.bottom() + 6.0, width, height);
            canvas.paragraph(&message, place, style, self.theme.ink_soft);
            return;
        }
        self.paint_file_icon(canvas, entry, &path, icon);
        if let Some(since) = self.subject.asked {
            self.spinner(canvas, Point { x: card.right() - 20.0, y: card.bottom() - 20.0 }, 8.0, since);
        }
    }

    fn paint_document(&mut self, canvas: &mut Canvas, area: Rect) -> f32 {
        let theme = self.theme;
        let Some(paper) = &self.subject.paper else {
            return area.y;
        };
        let ground = paper.has_ground();
        let lay = Lay { width: canvas.snap(area.w), gap: if ground { 10.0 } else { 0.0 } };
        let view = Rect { h: paper.height(lay).min(f64::from(area.h)) as f32, ..area };
        if !ground {
            canvas.round(view, 12.0, theme.sheet);
            canvas.outline(view, 12.0, 1.0, theme.rim.fade(0.5));
        }
        self.react(view, Target::PreviewSheet);
        self.paint_pages(canvas, view, lay, false);
        if self.large.is_none() {
            self.hint(view, words().preview_hint);
            if let Some(number) = self.page_number() {
                let width = canvas.width(&number, SMALL_BOLD) + 18.0;
                let pill = Rect::new(view.right() - width - 12.0, view.bottom() - 32.0, width, 22.0);
                canvas.round(pill, 11.0, Color::rgb(0x0B1F18).alpha(0.68));
                canvas.text(&number, pill, SMALL_BOLD.aligned(Align::Center), WHITE);
            }
            let (scroll, content) = (self.subject.scroll.at, self.subject.content);
            let color = if ground { Color::rgb(0x0B1F18) } else { theme.ink };
            self.paint_thumb(canvas, view, view, scroll, content, color, Target::PreviewThumb);
        }
        view.bottom()
    }

    /// Where the reader is, when a document has more than one page.
    fn page_number(&self) -> Option<String> {
        let subject = &self.subject;
        let paper = subject.paper.as_ref().filter(|paper| paper.has_ground() && paper.count() > 1)?;
        // At the beginning the first page counts, at the end the last one, however many are in sight.
        let part = if subject.limits.1 > 0.0 { (subject.scroll.at / subject.limits.1).clamp(0.0, 1.0) } else { 0.0 };
        let above = if self.large.is_some() { ABOVE } else { 0.0 };
        let page = paper.page_at(subject.scroll.at + f64::from(subject.area.h) * part - f64::from(above), paper.lay());
        let more = if paper.is_complete() { "" } else { "+" };
        Some(format!("{} / {}{more}", page + 1, paper.count()))
    }
}

/// Pages, text and tables.
impl App {
    /// The pages in sight. The engine draws them for exactly this size, older pictures stand in until then.
    fn paint_pages(&mut self, canvas: &mut Canvas, area: Rect, lay: Lay, large: bool) {
        let (now, theme, scale) = (self.now, self.theme, canvas.scale());
        // The large view leads. The panel below it shows the same place.
        let leads = large || self.large.is_none();
        let subject = &mut self.subject;
        let Some(paper) = &mut subject.paper else {
            return;
        };
        // What is shorter than the window stands in the middle.
        let space = |height: f64| match large {
            true => canvas.snap(ABOVE + ((f64::from(area.h - ABOVE - BELOW) - height) / 2.0).max(0.0) as f32),
            false => 0.0,
        };
        let (above, below) = (space(paper.height(lay)), if large { BELOW } else { 0.0 });
        let content = paper.height(lay) + f64::from(above + below);
        let limits = (f64::from(lay.width - area.w).max(0.0), (content - f64::from(area.h)).max(0.0));
        let within = |glide: Glide, most: f64| Glide { at: glide.at.clamp(0.0, most), to: glide.to.clamp(0.0, most) };
        let (mut aside, mut down) = (0.0, 0.0);
        if leads {
            if let Some(before) = paper.lay_out(lay, now) {
                let hold = subject.hold.unwrap_or(Point { x: area.w / 2.0, y: above });
                let (x, old) = (f64::from(hold.x), f64::from(hold.y - space(paper.height(before))));
                let y = f64::from(hold.y - above);
                let grow = f64::from(lay.width / before.width);
                let left = |aside: f64| if before.width > area.w { -aside } else { f64::from(area.w - before.width) / 2.0 };
                let (across, along) =
                    (|aside: f64| (x - left(aside)) * grow - x, |scroll: f64| paper.along(scroll + old, before, lay) - y);
                subject.aside = Glide { at: across(subject.aside.at), to: across(subject.aside.to) };
                subject.scroll = Glide { at: along(subject.scroll.at), to: along(subject.scroll.to) };
            }
            // Text at the new width can arrive a few pages at a time.
            if let Some(part) = subject.read {
                subject.scroll = Glide::still(part * paper.height(lay));
                if paper.is_complete() {
                    subject.read = None;
                }
            }
            if let Some(page) = subject.seek.0.filter(|page| page + 1 < paper.count() || paper.is_complete()) {
                subject.seek.0 = None;
                subject.read = None;
                subject.scroll = Glide::still(paper.spot(page, lay).top);
            }
            (subject.aside, subject.scroll) = (within(subject.aside, limits.0), within(subject.scroll, limits.1));
            (subject.limits, subject.area, subject.content) = (limits, area, content);
            (aside, down) = (subject.aside.at, subject.scroll.at);
        } else if paper.lay().width > 0.0 {
            down = paper.along(subject.scroll.at, paper.lay(), lay).min(limits.1);
        }

        let first = paper.page_at(down - f64::from(above), lay);
        let last = paper.page_at(down + f64::from(area.h - above), lay);
        if let Some(id) = subject.id.filter(|_| leads) {
            let (wanted, waits) = paper.wish(first..=last, scale, now);
            if let Some(wanted) = wanted {
                self.engine.files.show_pages(id, wanted);
            }
            self.moving |= waits;
        }
        let left = area.x + if lay.width > area.w { -aside as f32 } else { (area.w - lay.width) / 2.0 };
        let top = f64::from(area.y + above) - down;
        let pages: Vec<_> = (first..=last)
            .filter(|page| *page < paper.count())
            .map(|page| {
                let spot = paper.spot(page, lay);
                let (picture, since) = paper.picture(page);
                let mut place = canvas.snapped(Rect::new(left + spot.x, (top + spot.top) as f32, spot.w, spot.h));
                // A picture made for this size is not scaled, so its letters stay sharp.
                if let Some(picture) = picture.filter(|picture| leads && picture.width == paper.dots(page, scale)) {
                    let (w, h) = (picture.width as f32 / scale, picture.height as f32 / scale);
                    if (w - place.w).abs() < 2.0 && (h - place.h).abs() < 2.0 {
                        (place.w, place.h) = (w, h);
                    }
                }
                (place, picture.cloned(), since, paper.is_missing(page))
            })
            .collect();

        let ground = paper.has_ground();
        let whole = Rect::new(left, top as f32, lay.width, paper.height(lay) as f32);
        let radius = if ground { 5.0 } else { 0.0 };
        let draw = |canvas: &mut Canvas| {
            if large && !ground {
                // One long sheet below all pages. Far ends stay outside of the window.
                let seen = whole.overlap(area.inset(-60.0, -60.0));
                canvas.shadow(seen, 14.0, 30.0, theme.shadow.alpha(0.45));
                canvas.round(seen, 14.0, theme.popup);
            }
            for (place, picture, ..) in &pages {
                if ground && large {
                    canvas.shadow(*place, radius, 26.0, theme.shadow.alpha(0.4));
                }
                match picture {
                    Some(picture) => canvas.picture(picture, *place, radius, 1.0),
                    None if ground => canvas.round(*place, radius, WHITE),
                    None => {}
                }
                if ground && !large {
                    canvas.outline(*place, radius, 1.0, Color::rgb(0x0B1F18).alpha(0.14));
                }
            }
        };
        if large {
            draw(canvas);
        } else {
            canvas.soft_ends(area, down as f32, (limits.1 - down) as f32, draw);
        }
        for (place, picture, since, missing) in pages {
            let center = place.overlap(area).center();
            if missing {
                let color = if ground { Color::rgb(0x5A675F) } else { theme.ink_faint };
                let line = Rect::new(place.x, center.y - 10.0, place.w, 20.0);
                canvas.text(words().page_failed, line, SMALL.aligned(Align::Center), color);
            } else if let Some(since) = since.filter(|_| picture.is_none()) {
                self.spinner(canvas, center, 10.0, since);
            }
        }
    }

    /// Rows of a text or a table. Only those in sight are drawn, so long files stay quick.
    fn paint_sheet(&mut self, canvas: &mut Canvas, card: Rect, space: f32, large: bool) {
        let theme = self.theme;
        let leads = large || self.large.is_none();
        let mouse = self.mouse.filter(|_| leads && !self.covered);
        let area = card.inset(space, space);
        let subject = &mut self.subject;
        let sheet = &mut subject.sheet;
        sheet.fit(canvas, area.w, large);
        let (line, head, count) = (sheet.line(large), sheet.head(large), sheet.count(large));
        let body = Rect::new(area.x, area.y + head, area.w, area.h - head);
        let sideways = (sheet.width(large) - area.w).max(0.0);
        let content = count as f64 * f64::from(line);
        let limits = (f64::from(sideways), (content - f64::from(body.h)).max(0.0));
        let marked = sheet.marked(large);
        if leads {
            if subject.seek.1.take().is_some() {
                let row = marked.start as f64 * f64::from(line) - f64::from(body.h) * 0.3;
                subject.scroll = Glide::still(row.clamp(0.0, limits.1));
            }
            subject.aside.to = subject.aside.to.clamp(0.0, limits.0);
            subject.scroll.to = subject.scroll.to.clamp(0.0, limits.1);
            (subject.limits, subject.area, subject.content) = (limits, body, content);
        }
        let (aside, down) = (subject.aside.at.min(limits.0) as f32, subject.scroll.at.min(limits.1));
        let style = sheet.style(large);
        let first = (down / f64::from(line)) as usize;
        let last = (first + (body.h / line) as usize + 2).min(count);
        let row_at = |index: usize| Rect::new(area.x, body.y + (index as f64 * f64::from(line) - down) as f32, area.w, line);
        let goes_on = |canvas: &mut Canvas, row: Rect| {
            canvas.text(words().truncated, row, SMALL, theme.ink_faint);
        };
        let mut cut = None;
        canvas.soft_sides(area, aside, sideways - aside, |canvas| match &sheet.grid {
            Some(grid) => {
                let columns = grid.columns(large);
                let mut paint = |canvas: &mut Canvas, cells: &[String], row: Rect, style: Style, color: Color| {
                    let under = mouse.filter(|mouse| row.overlap(area).contains(*mouse));
                    let found = paint_cells(canvas, cells, columns, row.moved(-aside, 0.0), area, style, color, under);
                    cut = cut.take().or(found);
                };
                if let Some(names) = grid.names() {
                    let row = Rect { h: line, ..area };
                    paint(canvas, names, row, Style { weight: Weight::Bold, ..style }, theme.ink);
                    canvas.fill(Rect::new(area.x, row.bottom() + 1.0, area.w, 1.0), theme.line.fade(1.6));
                }
                let rows = grid.rows();
                if rows.is_empty() {
                    canvas.text(words().empty_table, row_at(0), SMALL, theme.ink_faint);
                }
                canvas.clipped(body, |canvas| {
                    for index in first..last {
                        let row = row_at(index);
                        if marked.contains(&index) {
                            canvas.round(row.inset(-5.0, 0.5), 5.0, theme.accent_soft.fade(1.4));
                        } else if index % 2 == 1 {
                            canvas.round(row.inset(-5.0, 0.5), 5.0, theme.hover.fade(0.8));
                        }
                        match rows.get(index) {
                            Some(cells) => paint(canvas, cells, row, style, theme.ink),
                            None => goes_on(canvas, row),
                        }
                    }
                });
            }
            None => canvas.clipped(body, |canvas| {
                let rows = &sheet.page(large).rows;
                for index in first..last {
                    let row = row_at(index);
                    let Some((start, end)) = rows.get(index) else {
                        goes_on(canvas, row);
                        continue;
                    };
                    if marked.contains(&index) {
                        canvas.fill(row, theme.accent_soft.fade(1.4));
                    }
                    canvas.text(shortened(sheet.text[*start..*end].trim_end(), 4_000), row, style, theme.ink);
                }
            }),
        });
        if let Some((place, text)) = cut {
            self.hint(place, &text);
        }
        if leads {
            let place = Rect::new(card.x, body.y, card.w, body.h);
            self.paint_thumb(canvas, place, card, down, content, theme.ink, Target::PreviewThumb);
        }
    }

    /// The names of the tables in a workbook. The one in sight is marked.
    fn paint_table_names(&mut self, canvas: &mut Canvas, area: Rect, large: bool) {
        const GAP: f32 = 4.0;
        let theme = self.theme;
        let Some(PreviewBody::Tables(tables)) = self.subject.body.clone() else {
            return;
        };
        canvas.fill(Rect::new(area.x + 12.0, area.y, area.w - 24.0, 1.0), theme.line);
        let row = area.inset(10.0, 5.0);
        let mut across = 0.0;
        let mut places = Vec::with_capacity(tables.len());
        for table in tables.iter() {
            let width = canvas.width(shortened(&table.name, 60), SMALL_BOLD).min(190.0) + 22.0;
            places.push((across, width));
            across += width + GAP;
        }
        let shown = self.subject.table;
        let most = f64::from((across - GAP - row.w).max(0.0));
        if large || self.large.is_none() {
            let subject = &mut self.subject;
            if subject.named != Some(shown)
                && let Some((left, width)) = places.get(shown)
            {
                // The name of the table that was just opened comes into sight, with a part of the next one.
                let (left, right) = (f64::from(left - 30.0), f64::from(left + width + 30.0 - row.w));
                subject.names.to = subject.names.to.min(left).max(right);
                subject.named = Some(shown);
            }
            subject.names_most = most;
            subject.names.to = subject.names.to.clamp(0.0, most);
        }
        let shift = self.subject.names.at.clamp(0.0, most) as f32;
        canvas.soft_sides(row, shift, most as f32 - shift, |canvas| {
            for (index, (left, width)) in places.into_iter().enumerate() {
                let place = Rect::new(row.x + left - shift, row.y, width, row.h);
                let seen = place.overlap(row);
                if seen.is_empty() {
                    continue;
                }
                self.react(seen, Target::TableName(index));
                let chosen = index == shown;
                if chosen {
                    canvas.round(place, row.h / 2.0, theme.accent_soft);
                } else if self.hot(seen) {
                    canvas.round(place, row.h / 2.0, theme.hover);
                }
                let (style, color) = if chosen { (SMALL_BOLD, theme.accent) } else { (SMALL, theme.ink_soft) };
                let name = shortened(&tables[index].name, 60);
                if canvas.text(name, place.inset(10.0, 0.0), style.aligned(Align::Center), color) {
                    self.hint(seen, &tables[index].name);
                }
            }
        });
    }
}

/// The large view over the whole window.
impl App {
    pub(super) fn paint_large(&mut self, canvas: &mut Canvas) {
        let (Some(opened), Some(entry)) = (self.large, self.subject.entry.clone()) else {
            return;
        };
        let all = Rect::new(0.0, 0.0, self.width, self.height);
        let arrival = self.arrival(opened);
        self.react(all, Target::Dismiss);
        let frost = canvas.frost(all);
        canvas.faded(all, arrival, |canvas| {
            if let Some(frost) = frost {
                canvas.frosted(&frost, all, 0.0);
            }
            canvas.fill(all, Color::rgb(0x04110B).alpha(if self.theme.dark { 0.5 } else { 0.32 }));
            self.paint_opened(canvas, all, &entry);
            self.paint_opened_name(canvas, all, &entry);
        });
        self.paint_rim(canvas);
    }

    fn paint_opened(&mut self, canvas: &mut Canvas, all: Rect, entry: &Entry) {
        let theme = self.theme;
        let room = Rect::new(all.x + SIDE, all.y + ABOVE, all.w - SIDE * 2.0, all.h - ABOVE - BELOW);
        let shade = theme.shadow.alpha(0.5);
        if entry.folder {
            self.paint_map(canvas, room);
            return;
        }
        match self.subject.body.clone() {
            Some(PreviewBody::Picture(picture)) => {
                let natural = self.subject.facts.pixels.unwrap_or((picture.width, picture.height));
                let place = canvas.snapped(room.fitted(natural.0 as f32, natural.1 as f32));
                canvas.shadow(place, 10.0, 34.0, shade);
                canvas.picture(&picture, place, 10.0, 1.0);
                self.react(place, Target::PreviewPicture);
            }
            Some(PreviewBody::Pages(_)) if self.has_pages() => {
                let Some(paper) = &self.subject.paper else { return };
                let (wide, gap) = match paper.has_ground() {
                    true => ((room.h * paper.shape(0)).max(READING), 22.0),
                    false => (paper.widest() * POINT, 0.0),
                };
                let lay = Lay { width: canvas.snap(room.w.min(wide) * self.subject.grown()), gap };
                let width = lay.width;
                let pages = Rect::new(all.center().x - width / 2.0, all.y, width, all.h);
                self.react(pages.overlap(all), Target::PreviewSheet);
                self.paint_pages(canvas, all, lay, true);
                let (scroll, content) = (self.subject.scroll.at, self.subject.content);
                self.paint_thumb(canvas, all, all, scroll, content, WHITE, Target::PreviewThumb);
            }
            Some(body @ (PreviewBody::Text { .. } | PreviewBody::Tables(_))) => {
                const SPACE: f32 = 26.0;
                let sheet = &mut self.subject.sheet;
                let reading = room.w.min(980.0);
                sheet.fit(canvas, reading - SPACE * 2.0, true);
                let width = match sheet.grid {
                    Some(_) => (sheet.width(true) + SPACE * 2.0).clamp(560.0f32.min(room.w), room.w),
                    None => reading,
                };
                let names = if has_names(&body) { NAMES + 4.0 } else { 0.0 };
                let rows = sheet.head(true) + sheet.count(true) as f32 * sheet.line(true);
                let height = (rows + SPACE * 2.0 + names).clamp(240.0f32.min(room.h), room.h);
                let card = canvas.snapped(room.centered(width, height));
                canvas.shadow(card, 14.0, 34.0, shade);
                canvas.round(card, 14.0, theme.popup);
                self.react(card, Target::PreviewSheet);
                self.paint_sheet(canvas, Rect { h: card.h - names, ..card }, SPACE, true);
                if names > 0.0 {
                    let row = Rect::new(card.x + 8.0, card.bottom() - names, card.w - 16.0, names);
                    self.paint_table_names(canvas, row, true);
                }
            }
            body => {
                // The next picture comes quickly, so nothing flickers in between.
                let quick = self.subject.asked.is_some_and(|since| self.now.duration_since(since) < QUIET);
                if body.is_none() && (quick || self.subject.due.is_some()) {
                    return;
                }
                let card = room.centered(420.0f32.min(room.w), 320.0f32.min(room.h));
                canvas.shadow(card, 14.0, 34.0, shade);
                canvas.round(card, 14.0, theme.popup);
                self.react(card, Target::Blank);
                match body {
                    Some(PreviewBody::Icon(icon)) => canvas.picture(&icon, card.centered(128.0, 128.0), 0.0, 1.0),
                    body => self.paint_without_content(canvas, card, entry, body, 128.0),
                }
            }
        }
    }

    /// The name of the file at the lower edge, with the page and how much it was enlarged.
    fn paint_opened_name(&mut self, canvas: &mut Canvas, all: Rect, entry: &Entry) {
        const SPACE: f32 = 18.0;
        let strong = Style::new(14.0, Weight::Bold);
        let light = Style::new(13.0, Weight::Medium).tabular();
        let name = entry.name.to_string_lossy();
        let mut notes: Vec<String> = self.page_number().into_iter().collect();
        notes.extend(self.subject.weighing.as_ref().map(|weighing| map::sum(&weighing.total())));
        let grown = self.subject.grown();
        if self.subject.paper.is_some() && (grown - 1.0).abs() > 0.01 {
            notes.push(format!("{:.0}%", grown * 100.0));
        }
        let note = notes.join("   ");
        let beside = if note.is_empty() { 0.0 } else { canvas.width(&note, light) + 14.0 };
        let width = (canvas.width(&name, strong) + 1.0).min(all.w - 120.0 - beside);
        let pill =
            Rect::new(all.center().x - (width + beside) / 2.0 - SPACE, all.bottom() - 54.0, width + beside + SPACE * 2.0, 34.0);
        canvas.shadow(pill, 17.0, 14.0, Color::rgb(0x000000).alpha(0.3));
        canvas.round(pill, 17.0, Color::rgb(0x07201A).alpha(0.94));
        canvas.outline(pill, 17.0, 1.0, WHITE.alpha(0.16));
        self.react(pill, Target::Blank);
        canvas.text(&name, Rect::new(pill.x + SPACE, pill.y, width, pill.h), strong.keeping(Keep::Ends), WHITE);
        canvas.text(&note, Rect::new(pill.x + SPACE + width + 14.0, pill.y, beside, pill.h), light, WHITE.alpha(0.76));
    }
}

/// Whether there are several tables to choose from.
fn has_names(body: &PreviewBody) -> bool {
    matches!(body, PreviewBody::Tables(tables) if tables.len() > 1)
}

fn shortened(text: &str, letters: usize) -> &str {
    text.char_indices().nth(letters).map_or(text, |(end, _)| &text[..end])
}

/// One row of a table. Returns the cell under the mouse when a part of it is missing.
fn paint_cells(
    canvas: &mut Canvas,
    cells: &[String],
    columns: &[Column],
    row: Rect,
    seen: Rect,
    style: Style,
    color: Color,
    mouse: Option<Point>,
) -> Option<(Rect, String)> {
    let first = columns.partition_point(|column| row.x + column.left + column.width < seen.x);
    let mut under = None;
    for (column, cell) in columns.iter().zip(cells).skip(first) {
        let place = Rect::new(row.x + column.left, row.y, column.width, row.h);
        if place.x > seen.right() {
            break;
        }
        if cell.is_empty() {
            continue;
        }
        let short = shortened(cell, 300);
        let line =
            if short.contains(['\n', '\r', '\t']) { Cow::Owned(short.replace(['\n', '\r', '\t'], " ")) } else { short.into() };
        let style = if column.number { style.aligned(Align::Right) } else { style };
        let cut = canvas.text(&line, place, style, color);
        if (cut || short.len() < cell.len()) && mouse.is_some_and(|mouse| place.contains(mouse)) {
            under = Some((place.overlap(seen), shortened(cell, 1_200).to_owned()));
        }
    }
    under
}
