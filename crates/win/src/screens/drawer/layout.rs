use super::{Kind, Spot, Thing};
use std::ops::Range;
use tsuta_ui::{
    desk::BUTTON_HEIGHT,
    geometry::{Point, Rect},
};

pub const GAP: f32 = 8.0;

#[derive(Default)]
pub(super) struct Layout {
    pub pane: Rect,
    pub header: Rect,
    pub band: Rect,
    pub list: Rect,
    pub foot: Rect,
    pub buttons: [(Spot, Rect); 4],
}

impl Layout {
    pub fn new(pane: Rect, band: f32) -> Self {
        let inner = pane.inset(14.0, 0.0);
        let header = Rect { h: 44.0, ..inner };
        let band = Rect { y: header.bottom(), h: band, ..inner };
        let foot = Rect { y: inner.bottom() - 84.0, h: 84.0, ..inner };
        let list = Rect { y: band.bottom() + 10.0, h: (foot.y - band.bottom() - 20.0).max(0.0), ..inner };
        let close = Rect::new(inner.right() - 28.0, header.y + 8.0, 28.0, 28.0);
        let collect = Rect { y: foot.y + 8.0, h: BUTTON_HEIGHT, ..foot };
        let pack = Rect { y: collect.bottom() + 6.0, w: (inner.w - GAP) * 168.0 / 284.0, ..collect };
        let clear = Rect { x: pack.right() + GAP, w: inner.w - GAP - pack.w, ..pack };
        let buttons = [(Spot::Close, close), (Spot::Collect, collect), (Spot::Pack, pack), (Spot::Clear, clear)];
        Self { pane, header, band, list, foot, buttons }
    }

    pub fn edge(&self) -> Rect {
        Rect::new(self.pane.right(), self.pane.center().y - 34.0, 12.0, 68.0)
    }
    pub fn remove(row: Rect) -> Rect {
        Rect::new(row.right() - 25.0, row.y + 3.0, 22.0, 22.0)
    }
    pub fn body(&self) -> Rect {
        self.list.inset(-10.0, -8.0)
    }
}

#[derive(Default)]
pub(super) struct Rows {
    // Includes a sentinel so the end of the list is also an insertion point.
    tops: Vec<f32>,
    pub scroll: f32,
}

impl Rows {
    pub fn reset(&mut self, items: &[Thing], list: Rect) {
        self.tops.clear();
        let mut y = 0.0;
        for item in items {
            self.tops.push(y);
            y += GAP
                + match item.kind {
                    Kind::Picture if item.paths.len() > 1 => 98.0,
                    Kind::Picture => 120.0,
                    Kind::Text => 74.0,
                    _ => 48.0,
                };
        }
        self.tops.push(y);
        self.move_by(0.0, list);
    }
    pub fn limit(&self, list: Rect) -> f32 {
        (self.tops.last().copied().unwrap_or_default() - GAP - list.h).max(0.0)
    }
    pub fn visible(&self, list: Rect) -> Range<usize> {
        let first = self.tops.partition_point(|&top| top <= self.scroll + GAP).saturating_sub(1);
        let end = self.tops.partition_point(|&top| top < self.scroll + list.h).min(self.tops.len().saturating_sub(1));
        first..end
    }
    pub fn row(&self, i: usize, list: Rect) -> Rect {
        Rect { y: list.y + self.tops[i] - self.scroll, h: self.tops[i + 1] - self.tops[i] - GAP, ..list }
    }
    pub fn hit(&self, at: Point, list: Rect) -> Option<usize> {
        if !list.contains(at) {
            return None;
        }
        self.visible(list).find(|&i| self.row(i, list).contains(at))
    }
    pub fn move_by(&mut self, dy: f32, list: Rect) -> bool {
        let old = self.scroll;
        self.scroll = (old + dy).clamp(0.0, self.limit(list));
        self.scroll != old
    }
    pub fn reveal(&mut self, i: usize, list: Rect) -> bool {
        let row = self.row(i, list);
        self.move_by(if row.y < list.y { row.y - list.y } else { (row.bottom() - list.bottom()).max(0.0) }, list)
    }
    pub fn gap(&self, at: Point, list: Rect) -> usize {
        let rows = self.visible(list);
        let last = rows.end;
        rows.into_iter().find(|&i| at.y < self.row(i, list).center().y).unwrap_or(last)
    }
    pub fn line(&self, i: usize, list: Rect) -> Rect {
        let y = (list.y + self.tops[i] - self.scroll - GAP / 2.0).clamp(list.y - 4.0, list.bottom() + 4.0);
        Rect { y: y - 1.0, h: 2.0, ..list }
    }
}
