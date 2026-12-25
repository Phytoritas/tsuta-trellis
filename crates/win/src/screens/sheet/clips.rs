//! 클립보드. What was copied before, pinned pieces first.

use super::Sheet;
use super::layout::*;
use super::places::{Section, Spot};
use crate::panel::View;
use crate::parts::{self, text};
use crate::state::{Clip, Copied};
use crate::words::{self, either};
use tsuta_ui::canvas::Canvas;
use tsuta_ui::geometry::{Color, Rect};
use tsuta_ui::icons::Icon;

pub(super) fn clear() -> &'static str {
    either("비우기", "Clear")
}

impl Sheet {
    pub(super) fn lay_clips(&mut self, canvas: &mut Canvas, view: &View, column: Rect) {
        let clips = &view.state.clips;
        if clips.iter().any(|clip| !clip.pinned) {
            let width = canvas.width(clear(), WORDS) + 14.0;
            self.put(Spot::ClearClips, Rect::new(column.right() - width + 7.0, column.y + 2.0, width, HEAD - 3.0));
        }
        let room = Rect::new(column.x - OUT, column.y + BODY, column.w + OUT * 2.0, column.h - BODY);
        self.clips.fit(room, clips.len() as f32 * CLIP_ROW);
        for (index, clip) in clips.iter().enumerate() {
            let row = Rect::new(room.x, room.y + index as f32 * CLIP_ROW - self.clips.at, room.w, CLIP_ROW);
            // The buttons lie on the row, so they come first when a place is looked for.
            self.put_in(Spot::RemoveClip(clip.id), button(row, 2.0), room);
            self.put_in(Spot::PinClip(clip.id), button(row, 1.0), room);
            self.put_in(Spot::Clip(clip.id), Rect { w: row.w - CLIP_BUTTON * 2.0 - 6.0, ..row }, room);
        }
    }

    pub(super) fn paint_clips(&mut self, canvas: &mut Canvas, view: &View, column: Rect, area: Rect) {
        self.paint_heading(canvas, view, column, Section::Clips, words::clipboard());
        if self.is_hot(Section::Clips)
            && let Some(place) = self.place_of(&Spot::ClearClips)
        {
            self.paint_quiet(canvas, view, place.area, &Spot::ClearClips, clear(), None, self.is_hovered(&Spot::ClearClips));
        }
        let clips = &view.state.clips;
        if clips.is_empty() {
            let first = Rect::new(column.x, column.y + BODY, column.w, 24.0);
            canvas.text(either("아직 비어 있어요", "Still empty"), first, STRONG, view.desk.ink);
            let hint = either("복사한 글, 사진, 파일이 여기에 모여요", "Texts, pictures and files you copy gather here");
            canvas.paragraph(hint, first.moved(0.0, 26.0), text(13.5), view.desk.ink_soft);
            return;
        }
        let list = self.clips;
        if list.room.overlap(area).is_empty() {
            return;
        }
        canvas.soft_ends(list.room, list.at, list.most - list.at, |canvas| {
            for (index, clip) in clips.iter().enumerate() {
                let row = Rect::new(list.room.x, list.room.y + index as f32 * CLIP_ROW - list.at, list.room.w, CLIP_ROW);
                if !row.overlap(list.room).overlap(area).is_empty() {
                    self.paint_clip(canvas, view, clip, row);
                }
            }
        });
    }

    fn paint_clip(&self, canvas: &mut Canvas, view: &View, clip: &Clip, row: Rect) {
        let desk = view.desk;
        let copied = self.copied.is_some_and(|(id, _)| id == clip.id);
        let here = self.is_in_row(&Spot::Clip(clip.id));
        if clip.pinned || copied {
            canvas.round(row, RADIUS + 1.0, desk.band.fade(MARKED));
        }
        if here {
            let held = self.is_held(&Spot::Clip(clip.id));
            canvas.round(row, RADIUS + 1.0, if held { desk.fill_strong } else { desk.fill });
        }
        let sign = Rect::new(row.x + OUT, row.center().y - CLIP_SIGN / 2.0, CLIP_SIGN, CLIP_SIGN);
        match &clip.kind {
            Copied::Picture(picture) => canvas.picture(picture, sign, SMALL_RADIUS, 1.0),
            Copied::Colour([r, g, b]) => {
                let hex = (u32::from(*r) << 16) | (u32::from(*g) << 8) | u32::from(*b);
                canvas.round(sign, SMALL_RADIUS, Color::rgb(hex));
            }
            other => {
                canvas.round(sign, SMALL_RADIUS, desk.fill_strong);
                let (icon, size) = match other {
                    Copied::Link => (Icon::Link, 0.45),
                    Copied::Files => (Icon::FolderLine, 0.43),
                    _ => (Icon::Document, 0.41),
                };
                parts::sign(canvas, icon, sign.centered(CLIP_SIGN * size, CLIP_SIGN * size), desk.ink_soft);
            }
        }
        let buttons = match (here, clip.pinned || copied) {
            (true, _) => CLIP_BUTTON * 2.0 + 4.0,
            (false, true) => CLIP_BUTTON + 4.0,
            (false, false) => 0.0,
        };
        let left = sign.right() + CLIP_LEFT;
        let words = Rect::new(left, row.y, row.right() - OUT - buttons - left, row.h);
        let from = if clip.from.is_empty() { kind_name(&clip.kind) } else { &clip.from };
        if CLIP_ROW < 44.0 {
            let width = if here { 0.0 } else { (canvas.width(from, SMALL) + 1.0).min(words.w * 0.38) };
            canvas.text(from, Rect { x: words.right() - width, w: width, ..words }, SMALL, desk.ink_soft);
            canvas.text(&clip.title, Rect { w: words.w - width - 10.0, ..words }, STRONG, desk.ink);
        } else {
            canvas.text(&clip.title, words.moved(0.0, -10.4), STRONG, desk.ink);
            canvas.text(from, words.moved(0.0, 9.4), SMALL, desk.ink_soft);
        }
        if here {
            let spot = Spot::RemoveClip(clip.id);
            parts::touch(canvas, button(row, 2.0), SMALL_RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
            parts::sign(canvas, Icon::Close, button(row, 2.0).centered(15.0, 15.0), desk.ink_soft);
        }
        if here || clip.pinned || copied {
            let spot = Spot::PinClip(clip.id);
            parts::touch(canvas, button(row, 1.0), SMALL_RADIUS, self.is_hovered(&spot), self.is_held(&spot), view);
            let ink = if clip.pinned || copied { desk.accent } else { desk.ink_soft };
            let icon = if copied { Icon::Check } else { Icon::Pin };
            parts::sign(canvas, icon, button(row, 1.0).centered(17.0, 17.0).moved(1.5, 0.5), ink);
        }
    }
}

/// The buttons of a row, counted from its right end.
fn button(row: Rect, place: f32) -> Rect {
    Rect::new(row.right() - 6.0 - CLIP_BUTTON * place, row.center().y - CLIP_BUTTON / 2.0, CLIP_BUTTON, CLIP_BUTTON)
}

pub(super) fn kind_name(kind: &Copied) -> &'static str {
    match kind {
        Copied::Text => either("글", "Text"),
        Copied::Link => either("링크", "Link"),
        Copied::Colour(_) => either("색", "Colour"),
        Copied::Files => either("파일", "Files"),
        Copied::Picture(_) => either("사진", "Picture"),
    }
}
