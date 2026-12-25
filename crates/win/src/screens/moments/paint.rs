use super::*;
use crate::when;
use std::path::Path;
use tsuta_shell::workspace::downloads::Received;
use tsuta_shell::workspace::link::DeedKind;
use tsuta_ui::{
    canvas::{Align, Keep},
    desk::{BUTTON_RADIUS, STEM_WIDTH},
    outline::{Corner, Stem},
};

fn leaf(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn bytes(n: u64) -> String {
    for (size, name) in [(1 << 30, "GB"), (1 << 20, "MB"), (1 << 10, "KB")] {
        if n >= size {
            let value = n as f64 / size as f64;
            if value < 10. && !n.is_multiple_of(size) {
                return format!("{value:.1} {name}");
            }
            return format!("{value:.0} {name}");
        }
    }
    format!("{n} B")
}

fn left(r: &Running) -> String {
    match r.work.state {
        WorkState::Failed => return words::move_failed().into(),
        WorkState::Finished => return either("끝났어요", "Finished").into(),
        WorkState::Held => return either("잠시 멈춤", "Paused").into(),
        _ => {}
    }
    let Some(time) = r.seconds_left() else { return either("계산 중", "Estimating").into() };
    let (n, unit) = if time >= 3600 {
        (time.div_ceil(3600), either("시간", "h"))
    } else if time >= 60 {
        (time.div_ceil(60), either("분", "min"))
    } else {
        (time, either("초", "s"))
    };
    if words::is_korean() { format!("{n}{unit} 남음") } else { format!("{n} {unit} left") }
}

fn ago(when: u64, state: &State) -> String {
    let age = (when::seconds(state.now).max(0) as u64).saturating_sub(when);
    if age < 60 {
        return either("방금", "Just now").into();
    }
    let (n, unit) = if age >= 86400 {
        (age / 86400, either("일 전", "d ago"))
    } else if age >= 3600 {
        (age / 3600, either("시간 전", "h ago"))
    } else {
        (age / 60, either("분 전", "m ago"))
    };
    format!("{n}{unit}")
}

fn summary(item: &Moment, state: &State) -> (String, String, Icon) {
    match item {
        Moment::Download { file, .. } => (leaf(&file.path), words::received().into(), Icon::Download),
        Moment::Work(id) => state.moments.work(*id).map_or_else(
            || (words::moments().into(), String::new(), Icon::Flow),
            |r| (r.work.title.clone(), r.work.text.clone(), Icon::Flow),
        ),
        Moment::Reading(text) => (
            either("화면에서 뽑은 글자", "Text from the screen").into(),
            text.lines().next().unwrap_or_default().into(),
            Icon::ReadText,
        ),
        Moment::Deeds => (words::recent_deeds().into(), String::new(), Icon::Undo),
    }
}

fn detail(state: &State, index: usize) -> Option<(String, String, Icon)> {
    let m = &state.moments;
    if let Some((_, d)) = m.deeds.get(index) {
        let time = ago(d.when, state);
        let target = if d.text.is_empty() { d.files.first().map(|p| leaf(p)).unwrap_or_default() } else { d.text.clone() };
        let detail = if target.is_empty() { time } else { format!("{time}  ·  {target}") };
        let icon = match d.kind {
            Some(DeedKind::Move) => Icon::Forward,
            Some(DeedKind::Copy) => Icon::Copy,
            Some(DeedKind::Rename) => Icon::Pencil,
            Some(DeedKind::Recycle) => Icon::Trash,
            Some(DeedKind::Pack) => Icon::Zip,
            Some(DeedKind::NewFolder) => Icon::FolderLine,
            Some(DeedKind::Unknown) | None => Icon::Clock,
        };
        return Some((d.title.clone(), detail, icon));
    }
    m.missed.get(index - m.deeds.len()).map(|item| summary(item, state))
}

impl Moments {
    fn draw_curve(&self, canvas: &mut Canvas, area: Rect, view: &View, r: &Running) {
        let p = self.pane;
        let w = p.w - 28.;
        let h = p.h - 118.;
        let bounds = Rect::new(p.x + 14., p.y + 62., w, h);
        if bounds.overlap(area).is_empty() || h < 12. {
            return;
        }
        let ink = view.desk.accent.fade(if r.work.state == WorkState::Held { 0.45 } else { 1. });
        canvas.moved(bounds.x, bounds.y, |canvas| {
            let max = r.speeds.iter().copied().max().unwrap_or(0).max(1) as f32;
            let len = r.speeds.len().saturating_sub(1).max(1) as f32;
            let extent = r.fraction().unwrap_or(1.);
            let points: Vec<_> = r
                .speeds
                .iter()
                .enumerate()
                .map(|(i, speed)| Point {
                    x: 5. + (w - 10.) * extent * i as f32 / len,
                    y: h - 5. - (h - 12.) * (*speed as f32 / max),
                })
                .collect();
            let Some(&end) = points.last() else { return };
            // Extend the two ends below the clip so only the rounded upper edge is stroked.
            let corners = points
                .iter()
                .copied()
                .map(|at| Corner { at, radius: if at.x == end.x || at.x == 5. { 0. } else { 9. } })
                .chain([
                    Corner { at: Point { x: end.x, y: h + 4. }, radius: 0. },
                    Corner { at: Point { x: 5., y: h + 4. }, radius: 0. },
                ])
                .collect::<Vec<_>>();
            if end.x > 7.
                && let Some(shape) = canvas.shape_of(&corners)
            {
                canvas.clipped(Rect::new(5., 0., end.x - 5., h), |canvas| {
                    canvas.fill_shape(&shape, ink.fade(0.17));
                    canvas.clipped(Rect::new(6., 0., end.x - 7., h), |canvas| canvas.outline_shape(&shape, 2., ink));
                });
            }
            canvas.line(end, Point { x: end.x, y: h }, 1., ink.fade(0.7));
            canvas.circle(end, 4., ink);
        });
    }

    pub(super) fn draw(&self, canvas: &mut Canvas, area: Rect, view: &View) {
        let p = self.pane;
        let d = view.desk;
        let dark = d.theme.dark;
        let m = &view.state.moments;
        // A small update inside the pane never touches either shadow or the bevel.
        if area.x > p.x + 5. && area.y > p.y + 5. && area.right() < p.right() - 5. && area.bottom() < p.bottom() - 5. {
            canvas.pane_ground(p, tsuta_ui::desk::PANE_RADIUS, d, view.state.ground);
        } else {
            parts::floating(canvas, view);
        }
        let Some(item) = m.front() else { return };
        let n = m.queue.len().saturating_sub(1);
        if n > 0 {
            let y = if matches!(item, Moment::Download { .. }) { 4. } else { 8. };
            let count = Rect::new(p.right() - 69., p.y + y, 32., 24.);
            canvas.text(&format!("+{n}"), count, parts::small(dark).aligned(Align::Right), d.ink_soft);
        }
        let head = Rect::new(p.x + 14., p.y + 8., p.w - 88., 26.);
        match item {
            Moment::Download { file, folder } => self.file(canvas, file, folder.as_deref(), view),
            Moment::Work(id) => {
                if let Some(r) = m.work(*id) {
                    self.draw_curve(canvas, area, view, r);
                    let end = p.right() - if n == 0 { 40. } else { 71. };
                    let title = Rect::new(p.x + 14., p.y + 12., end - p.x - 106., 22.);
                    canvas.text(&r.work.title, title, parts::bold(15.), d.ink);
                    canvas.text(&r.work.text, title.moved(0., 20.), parts::fact(dark).keeping(Keep::Ends), d.ink_soft);
                    if let Some(f) = r.fraction() {
                        let pc = format!("{:.0}%", f * 100.);
                        canvas.text(
                            &pc,
                            Rect::new(end - 90., p.y + 13., 90., 38.),
                            parts::bold(28.).aligned(Align::Right),
                            d.ink,
                        );
                    }
                    canvas.fill(Rect::new(p.x + 14., p.bottom() - 54., p.w - 28., 1.), d.line);
                    let foot = Rect::new(p.x + 14., p.bottom() - 45., 100., 31.);
                    let speed = format!("{}/s", bytes(r.work.bytes_per_second));
                    let width = canvas.width(&speed, parts::strong()).ceil() + 10.;
                    if !ended(r) {
                        canvas.text(&speed, Rect { w: width, ..foot }, parts::strong(), d.ink);
                    }
                    let status = if ended(r) {
                        Rect { w: p.w - 28., ..foot }
                    } else {
                        Rect { x: foot.x + width, w: 209. - width, ..foot }
                    };
                    canvas.text(&left(r), status, parts::fact(dark), d.ink_soft);
                }
            }
            Moment::Reading(text) => {
                canvas.text(either("화면에서 뽑은 글자", "Text from the screen"), head, parts::bold(15.), d.ink);
                let body = layout::reading_body(p);
                canvas.clipped(body, |canvas| {
                    if text.trim().is_empty() {
                        canvas.text(either("글자를 찾지 못했어요", "No text found"), body, parts::body(dark), d.ink_soft);
                    } else {
                        let (first, rest) = layout::lines(text);
                        let area = body.moved(0., -self.scroll);
                        let height = canvas.paragraph(first, area, parts::bold(14.5), d.ink);
                        canvas.paragraph(rest, area.moved(0., height + 3.), parts::body(dark), d.ink);
                    }
                });
                self.scrollbar(canvas, body, body.h, view)
            }
            Moment::Deeds => {
                canvas.text(words::recent_deeds(), head, parts::bold(15.), d.ink);
                canvas.fill(Rect::new(p.x + 14., p.y + 40., p.w - 28., 1.), d.line);
                let rows = layout::rows(p);
                for n in 0..rows {
                    let row = layout::row(p, n);
                    let Some((title, fact, icon)) = detail(view.state, self.scroll as usize + n) else {
                        if n == 0 {
                            canvas.text(either("아직 한 일이 없어요", "No recent actions"), row, parts::body(dark), d.ink_soft);
                        }
                        break;
                    };
                    let badge = Rect::new(row.x, row.y + 8., 28., 28.);
                    canvas.round(badge, 7., d.band);
                    parts::sign(canvas, icon, badge.centered(16., 16.), d.ink);
                    let line = Rect::new(row.x + 37., row.y + 3., row.w - 120., 20.);
                    canvas.text(&title, line, parts::strong(), d.ink);
                    canvas.text(&fact, line.moved(0., 18.), parts::small(dark).keeping(Keep::Ends), d.ink_soft);
                }
                self.scrollbar(canvas, Rect::new(p.x + 14., p.y + 46., p.w - 28., rows as f32 * 44. - 6.), rows as f32, view);
            }
        }
        for control in self.controls(view.state) {
            if !control.area.inset(-3., -3.).overlap(area).is_empty() {
                self.button(canvas, control, view)
            }
        }
    }

    fn scrollbar(&self, canvas: &Canvas, area: Rect, shown: f32, view: &View) {
        if self.limit > 0. {
            let h = (area.h * shown / (shown + self.limit)).max(10.);
            let y = area.y + (area.h - h) * self.scroll / self.limit;
            canvas.round(Rect::new(self.pane.right() - 9., y, 2.5, h), 1.25, view.desk.ink_faint.fade(0.65));
        }
    }

    fn file(&self, canvas: &mut Canvas, file: &Received, folder: Option<&Path>, view: &View) {
        let p = self.pane;
        let d = view.desk;
        let dark = d.theme.dark;
        let a = Rect::new(p.x + 14., p.y + 14., if folder.is_some() { 156. } else { 264. }, 34.);
        let b = Rect::new(p.x + 185., p.y + 24., 142., 34.);
        let image = Rect::new(a.x + 5., a.y + 5., 24., 24.);
        canvas.round(a, 7., d.band);
        if let Some(Some(pic)) = self.photo.as_ref().and_then(|key| view.state.thumbnails.get(key)) {
            canvas.picture(pic, image, 4., 1.);
        } else {
            parts::sign(canvas, Icon::Download, image.inset(2., 2.), d.ink);
        }
        let line = |r: Rect| Rect::new(r.x + 35., r.y, r.w - 42., r.h);
        canvas.text(&leaf(&file.path), line(a), parts::strong().keeping(Keep::Ends), d.ink);
        let question = if let Some(folder) = folder {
            let name = leaf(folder);
            // The edges face each other only in part, and the stem stays within that part.
            let part = |r: Rect| Rect::new(r.x, b.y + 5., r.w, a.bottom() - b.y - 10.);
            canvas.stem(part(a), &[part(b)], Stem { width: STEM_WIDTH, ..Stem::BAND }, d.band);
            canvas.round(b, 7., d.band);
            parts::sign(canvas, Icon::Folder, Rect::new(b.x + 6., b.y + 5., 24., 24.), d.warm);
            canvas.text(&name, line(b), parts::strong(), d.ink);
            if words::is_korean() { format!("{name} 폴더로 옮길까요?") } else { format!("Move to {name}?") }
        } else {
            either("어느 폴더로 옮길까요?", "Where should this file go?").into()
        };
        let title = Rect::new(p.x + 14., p.y + 60., p.w - 28., 21.);
        canvas.text(&question, title, parts::bold(14.5), d.ink);
        let note = if folder.is_some() {
            either("지난번에 이 폴더에 넣었어요", "You used this folder last time")
        } else {
            either("다운로드에 있어요", "In Downloads")
        };
        canvas.text(&format!("{note}  ·  {}", bytes(file.bytes)), title.moved(0., 18.), parts::fact(dark), d.ink_soft);
    }

    fn button(&self, canvas: &mut Canvas, c: Control, view: &View) {
        let d = view.desk;
        let a = c.area;
        let active = self.enabled(c.action);
        let over = self.hover == Some(c.action);
        let down = over && self.pressed == Some(c.action);
        let alpha = if active { 1. } else { 0.45 };
        let close = c.action == Act::Close;
        let fg = if c.primary {
            d.chosen_ink
        } else if close {
            d.ink_soft
        } else {
            d.ink
        }
        .fade(alpha);
        if c.primary {
            canvas.round(
                a,
                BUTTON_RADIUS,
                d.chosen.mix(
                    d.chosen_ink,
                    if down {
                        0.22
                    } else if over {
                        0.11
                    } else {
                        0.
                    },
                ),
            );
        } else if close {
            parts::touch(canvas, a, 6., over, down, view);
        } else {
            canvas.round(
                a,
                BUTTON_RADIUS,
                if down {
                    d.band
                } else if over {
                    d.fill_strong
                } else {
                    d.fill
                }
                .fade(alpha),
            );
            canvas.outline(a, BUTTON_RADIUS, 0.8, d.line.fade(alpha));
        }
        if self.focus == Some(c.action) {
            canvas.outline(a.inset(-2., -2.), BUTTON_RADIUS + 1., 1.5, d.accent)
        }
        if close {
            parts::sign(canvas, Icon::Close, a.centered(13., 13.), fg);
            return;
        }
        let style = if c.primary { parts::strong() } else { parts::bold(12.5) };
        let label = if let Some(icon) = c.icon {
            let width = canvas.width(c.label, style);
            parts::sign(canvas, icon, a.centered(15., 15.).moved(-(width + 6.) / 2., 0.), fg);
            a.moved(10.5, 0.)
        } else {
            a
        };
        canvas.text(c.label, label, style.aligned(Align::Center), fg);
    }

    pub(super) fn descriptions(&self, view: &View) -> Vec<Named> {
        if hidden(view.state) || self.pane.is_empty() {
            return vec![];
        }
        let state = view.state;
        let m = &state.moments;
        let Some(item) = m.front() else { return vec![] };
        let (title, mut description, _) = summary(item, state);
        match item {
            Moment::Reading(text) => description = if text.trim().is_empty() { words::no_letters().into() } else { text.clone() },
            Moment::Download { folder: Some(folder), .. } => description = folder.to_string_lossy().into_owned(),
            Moment::Work(id) => {
                if let Some(r) = m.work(*id) {
                    if let Some(f) = r.fraction() {
                        description.push_str(&format!(" {:.0}%", 100. * f));
                    }
                    description.push_str(&format!(" {}/s {}", bytes(r.work.bytes_per_second), left(r)));
                }
            }
            _ => {}
        }
        let mut names = vec![Named { area: self.pane, name: format!("{title} {description}"), role: Role::Text }];
        for (n, c) in self.controls(state).into_iter().enumerate() {
            let name = if matches!(c.action, Act::Undo(_) | Act::Show(_))
                && let Some((title, info, _)) = detail(state, n + self.scroll as usize)
            {
                format!("{}  {title}  {info}", c.label)
            } else {
                c.label.into()
            };
            let role = if self.enabled(c.action) { Role::Button } else { Role::Text };
            names.push(Named { area: c.area, name, role });
        }
        names
    }
}
