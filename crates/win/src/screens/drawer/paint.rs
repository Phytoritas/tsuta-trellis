use super::*;
use tsuta_ui::{
    canvas::{Align, Keep},
    desk::{BUTTON_RADIUS, PANE_RADIUS},
    emblems::{Emblem, Tone},
    icons::Icon,
};

fn hint() -> [&'static str; 2] {
    [
        either("파일이나 글을 이쪽으로 끌어오거나", "Drag files or text here"),
        either("Ctrl+D로 담으세요", "or press Ctrl+D to add them"),
    ]
}

fn missing(item: &Thing) -> &'static str {
    if item.paths.len() > 1 { words::missing_item() } else { either("파일을 찾을 수 없어요", "File unavailable") }
}

fn file_icon(item: &Thing) -> (Icon, Option<&'static str>) {
    if item.kind == Kind::Link {
        return (Icon::Link, None);
    }
    let extension = item.paths.first().and_then(|p| p.extension()).and_then(|s| s.to_str()).unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "xlsx" | "xls" | "xlsm" => (Icon::Excel, Some("excel")),
        "docx" | "doc" => (Icon::Word, Some("word")),
        "pptx" | "ppt" => (Icon::Slides, Some("ppt")),
        "pdf" => (Icon::Pdf, None),
        "hwp" | "hwpx" => (Icon::Hangul, None),
        "txt" | "md" => (Icon::TextLines, None),
        "zip" | "7z" | "tar" => (Icon::Zip, None),
        "csv" | "tsv" => (Icon::Sheet, None),
        _ => (Icon::Page, None),
    }
}

fn caption(canvas: &mut Canvas, item: &Thing, area: Rect, view: &View) {
    let d = view.desk;
    let source = Rect { y: area.bottom() - 17.0, h: 17.0, ..area };
    if item.kind != Kind::Text {
        canvas.text(&item.title, Rect { h: 18.0, ..area }, parts::strong().keeping(Keep::Ends), d.ink);
    }
    let fact = parts::fact(d.theme.dark);
    if item.missing {
        let warning = missing(item);
        let w = (canvas.width(warning, fact) + 5.0).min(area.w);
        canvas.text(warning, Rect { w, ..source }, fact, d.warm);
        canvas.text(&item.source, Rect { x: source.x + w, w: source.w - w, ..source }, fact.keeping(Keep::Ends), d.ink_soft);
    } else {
        canvas.text(&item.source, source, fact.keeping(Keep::Ends), d.ink_soft);
    }
}

fn pictures(canvas: &mut Canvas, item: &Thing, row: Rect, view: &View) {
    let d = view.desk;
    let group = item.paths.len() > 1;
    let n = item.paths.len().clamp(1, 3);
    let h = if group { 60.0 } else { 84.0 };
    // Share the full width, with 10 dip of overlap for each neighbour.
    let pitch = (row.w - 10.0) / n as f32;
    let w = pitch + 10.0;
    for i in 0..n {
        let area = Rect::new(row.x + pitch * i as f32, row.y, w, h);
        let r = if group { 5.0 } else { 6.0 };
        if let Some(photo) = item.pictures.get(i).filter(|p| p.width > 0 && p.height > 0) {
            if group || photo.width as f32 * h == photo.height as f32 * w {
                canvas.picture(photo, area, r, 1.0);
            } else {
                // Keep every edge of a screenshot, including legends and axes.
                let inner = area.inset(2.0, 2.0);
                let fit = (inner.w / photo.width as f32).min(inner.h / photo.height as f32);
                let fitted = area.centered(photo.width as f32 * fit, photo.height as f32 * fit);
                canvas.round(area, r, d.fill);
                canvas.picture(photo, fitted, 5.0, 1.0);
            }
        } else {
            canvas.round(area, r, d.sheet);
            parts::sign(canvas, Icon::Picture, area.centered(24.0, 24.0), d.ink_faint);
        }
        if group {
            canvas.outline(area, r, 1.5, d.ground);
        } else {
            canvas.outline(area, r, 1.0, d.line);
        }
    }
    caption(canvas, item, Rect { y: row.bottom() - 35.0, h: 35.0, ..row }, view);
}

impl Drawer {
    fn button(&self, c: &mut Canvas, spot: Spot, area: Rect, view: &View) {
        let d = view.desk;
        let main = spot == Spot::Collect;
        let close = spot == Spot::Close;
        let icon = match spot {
            Spot::Collect => Icon::Folder,
            Spot::Pack => Icon::Zip,
            Spot::Clear => Icon::Trash,
            _ => Icon::Close,
        };
        let opacity = if close || !self.items(view.state).is_empty() { 1.0 } else { 0.45 };
        let r = if close { 7.0 } else { BUTTON_RADIUS };
        let hot = self.hot == Some(spot);
        let down = hot && self.down.is_some_and(|(s, _)| s == spot);
        if main {
            let color = if down {
                d.chosen.mix(d.ink, 0.20)
            } else if hot {
                d.chosen.mix(d.accent, 0.23)
            } else {
                d.chosen
            };
            c.round(area, r, color.fade(opacity));
        } else if !close {
            c.round(area, r, if hot { d.fill_strong } else { d.fill }.fade(opacity));
            c.outline(area, r, 1.0, if down { d.accent } else { d.line }.fade(opacity));
        } else {
            parts::touch(c, area, r, hot, down, view);
        }
        if self.focus == Some(spot) {
            c.outline(area.inset(-1.5, -1.5), r + 1.5, 1.5, d.accent);
        }
        let ink = if main { d.chosen_ink } else { d.ink }.fade(opacity);
        if close {
            parts::sign(c, icon, area.centered(13.0, 13.0), ink);
            return;
        }
        let style = if main { parts::strong() } else { parts::body(d.theme.dark) };
        let width = (c.width(spot.label(), style) + 22.0).min(area.w - 6.0);
        let group = area.centered(width, area.h);
        parts::sign(c, icon, Rect::new(group.x, area.center().y - 7.5, 15.0, 15.0), ink);
        c.text(spot.label(), Rect { x: group.x + 21.0, w: width - 21.0, ..group }, style, ink);
    }

    fn row(&self, c: &mut Canvas, item: &Thing, row: Rect, view: &View) {
        let d = view.desk;
        let selected = self.focus == Some(Spot::Item(item.id));
        let remove = self.remove_visible(item.id);
        match item.kind {
            Kind::Picture => pictures(c, item, row, view),
            Kind::Text => {
                let box_area = Rect { h: 54.0, ..row };
                c.round(box_area, 6.0, d.fill);
                c.outline(box_area, 6.0, 1.0, d.line);
                let mut text = box_area.inset(10.0, 8.0);
                if remove {
                    text.w -= 18.0;
                }
                let style = parts::body(d.theme.dark);
                let words = if item.words.is_empty() { &item.title } else { &item.words };
                let short = &words[..words.floor_char_boundary(512.min(words.len()))];
                if c.paragraph_height(short, text.w, style) <= style.line_height() + 0.1 {
                    c.text(short, text, style, d.ink);
                } else {
                    c.clipped(text, |c| {
                        c.paragraph(short, text, style, d.ink);
                    });
                }
                caption(c, item, row, view);
            }
            _ => {
                c.round(row, 7.0, d.fill);
                let icon = Rect::new(row.x + 10.0, row.y + 12.0, 24.0, 24.0);
                if item.kind == Kind::Folder {
                    c.emblem(Emblem::Folder(Tone::Jade), icon, 1.0);
                } else {
                    let (sign, key) = file_icon(item);
                    if let Some(pic) = key.and_then(|k| view.state.icon(k)) {
                        c.picture(pic, icon, 0.0, 1.0);
                    } else {
                        parts::sign(c, sign, icon, d.accent);
                    }
                }
                let w = row.w - 44.0 - if remove { 27.0 } else { 8.0 };
                caption(c, item, Rect::new(row.x + 44.0, row.y + 6.5, w, 35.0), view);
            }
        }
        if selected {
            c.outline(row.inset(-2.0, -2.0), 8.0, 1.5, d.accent);
        }
        if remove {
            let rect = Layout::remove(row);
            let hot = self.hot == Some(Spot::Remove(item.id));
            c.round(rect, 6.0, if hot { d.chosen } else { d.ground });
            c.outline(rect, 6.0, 1.0, d.line);
            parts::sign(c, Icon::Close, rect.centered(11.0, 11.0), if hot { d.chosen_ink } else { d.ink });
        }
    }

    fn empty(c: &mut Canvas, list: Rect, view: &View) {
        let d = view.desk;
        let middle = list.center().y;
        parts::sign(c, Icon::FolderLine, list.centered(36.0, 36.0).moved(0.0, -38.0), d.ink_faint);
        c.text(
            either("비어 있어요", "The drawer is empty"),
            Rect { y: middle - 10.0, h: 20.0, ..list },
            parts::bold(14.5).aligned(Align::Center),
            d.ink,
        );
        for (i, line) in hint().into_iter().enumerate() {
            c.text(
                line,
                Rect { y: middle + 16.0 + i as f32 * 18.0, h: 18.0, ..list },
                parts::fact(d.theme.dark).aligned(Align::Center),
                d.ink_soft,
            );
        }
    }

    fn band(&self, c: &mut Canvas, view: &View) {
        let d = view.desk;
        let area = self.layout.band;
        if self.over {
            c.round(area, 7.0, d.band);
            let icon = Rect::new(area.x + 10.0, area.center().y - 15.0, 30.0, 30.0);
            c.round(icon, 7.0, d.chosen);
            parts::sign(c, Icon::Plus, icon.centered(17.0, 17.0), d.chosen_ink);
            c.text(drop_hint(), Rect { x: icon.right() + 10.0, w: area.w - 58.0, ..area }, parts::strong(), d.ink);
        } else if !self.status.title.is_empty() {
            let hot = self.focus == Some(Spot::Result) || self.hot == Some(Spot::Result);
            c.round(area, 7.0, if hot { d.band } else { d.band_soft });
            let text = area.inset(9.0, 4.0);
            if self.status.folder.is_some() {
                parts::sign(c, Icon::Folder, Rect::new(text.right() - 16.0, text.y, 16.0, 16.0), d.accent);
            }
            c.text(&self.status.title, Rect { h: 18.0, w: text.w - 20.0, ..text }, parts::strong(), d.ink);
            c.text(
                &self.status.detail,
                Rect { y: text.y + 19.0, h: 18.0, ..text },
                parts::fact(d.theme.dark).keeping(Keep::Ends),
                d.ink_soft,
            );
        }
    }

    pub(super) fn draw(&self, c: &mut Canvas, area: Rect, view: &View) {
        let d = view.desk;
        let l = &self.layout;
        let items = self.items(view.state);
        if l.pane.inset(4.0, 4.0).overlap(area) == area {
            c.pane_ground(l.pane, PANE_RADIUS, d, view.state.ground);
        } else {
            parts::floating(c, view);
        }
        let touched = |r: Rect| !r.inset(-3.0, -3.0).overlap(area).is_empty();
        if touched(l.header) {
            let style = parts::bold(15.5);
            let w = c.width(words::drawer(), style) + 6.0;
            c.text(words::drawer(), Rect { w, ..l.header }, style, d.ink);
            c.text(
                &count(items.len()),
                Rect { x: l.header.x + w, w: l.header.w - w - 30.0, ..l.header },
                parts::fact(d.theme.dark),
                d.ink_soft,
            );
            self.button(c, Spot::Close, l.buttons[0].1, view);
            c.fill(Rect { y: l.header.bottom() - 1.0, h: 1.0, ..l.header }, d.line);
        }
        if !l.band.is_empty() && touched(l.band) {
            self.band(c, view);
        }
        if touched(l.foot) {
            c.fill(Rect { h: 1.0, ..l.foot }, d.line);
            for &(spot, rect) in &l.buttons[1..] {
                if touched(rect) {
                    self.button(c, spot, rect, view);
                }
            }
        }
        let list = l.list;
        if !touched(l.body()) || list.is_empty() {
            return;
        }
        c.clipped(list.inset(-4.0, -3.0), |c| {
            if items.is_empty() {
                Self::empty(c, list, view);
            }
            for i in self.rows.visible(list) {
                let row = self.rows.row(i, list);
                if touched(row) {
                    self.row(c, &items[i], row, view);
                }
            }
        });
        if let Some(i) = self.insert {
            c.round(self.rows.line(i, list), 1.0, d.accent);
        }
        let limit = self.rows.limit(list);
        if limit > 0.0 {
            let h = (list.h * list.h / (list.h + limit)).max(20.0).min(list.h);
            c.round(
                Rect::new(list.right() + 5.0, list.y + (list.h - h) * self.rows.scroll / limit, 3.0, h),
                1.5,
                d.ink_faint.fade(0.56),
            );
        }
    }

    pub(super) fn accessible(&self, view: &View) -> Vec<Named> {
        let l = &self.layout;
        let items = self.items(view.state);
        let mut names =
            vec![Named { area: l.header, name: format!("{} {}", words::drawer(), count(items.len())), role: Role::Text }];
        let mut add = |area: Rect, name: String, role: Role| {
            if !area.is_empty() {
                names.push(Named { area, name, role })
            }
        };
        add(l.buttons[0].1, Spot::Close.label().into(), Role::Button);
        if self.over {
            add(l.band, drop_hint().into(), Role::Text);
        } else if !l.band.is_empty() {
            let name = format!("{} {}", self.status.title, self.status.detail);
            if self.status.folder.is_some() {
                add(l.band, format!("{name} {}", Spot::Result.label()), Role::Button);
            } else {
                add(l.band, name, Role::Text);
            }
        }
        if items.is_empty() {
            add(l.list, hint().join(" "), Role::Text);
        }
        for i in self.rows.visible(l.list) {
            let item = &items[i];
            let row = self.rows.row(i, l.list);
            let mut name = format!("{} {}", item.title, item.source);
            if item.missing {
                name.push(' ');
                name.push_str(missing(item));
            }
            add(row.overlap(l.list), name, Role::Entry(self.focus == Some(Spot::Item(item.id))));
            if self.remove_visible(item.id) {
                add(
                    Layout::remove(row).overlap(l.list),
                    format!("{} {}", item.title, Spot::Remove(item.id).label()),
                    Role::Button,
                );
            }
        }
        for &(spot, rect) in &l.buttons[1..] {
            add(rect, spot.label().into(), if items.is_empty() { Role::Text } else { Role::Button });
        }
        names
    }
}

fn drop_hint() -> &'static str {
    either("놓으면 서랍에 담겨요", "Drop here to add to the drawer")
}
