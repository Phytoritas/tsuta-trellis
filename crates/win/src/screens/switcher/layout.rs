//! A stable row of programs above as many complete rows of windows as will fit.
use super::Visit;
use crate::panel::Room;
use crate::parts;
use tsuta_ui::geometry::Rect;

const PAD: f32 = 14.0;
const GAP: f32 = 8.0;
const RIBBON: f32 = 52.0;
const STEM: f32 = 20.0;
const FOOT: f32 = 46.0;

#[derive(Default, Clone, PartialEq)]
pub(super) struct Layout {
    pub bounds: Rect,
    pub pane: Rect,
    pub apps: Vec<(usize, Rect)>,
    pub cards: Vec<Card>,
    pub scope: Rect,
    pub foot: Rect,
    pub columns: usize,
}

#[derive(Clone, PartialEq)]
pub(super) struct Card {
    pub index: usize,
    pub area: Rect,
    pub picture: Rect,
    pub close: Rect,
    pub bring: Rect,
}

impl Card {
    fn new(index: usize, area: Rect) -> Self {
        let close = Rect::new(area.right() - 28.0, area.y + 3.0, 24.0, 24.0);
        Self {
            index,
            area,
            picture: Rect::new(area.x + 6.0, area.y + 31.0, area.w - 12.0, area.h - 61.0),
            close,
            bring: close.moved(-26.0, 0.0),
        }
    }
}

impl Layout {
    pub fn new(room: &Room, visit: &Visit) -> Self {
        let free = room.free();
        let available = (free.w - 32.0 - PAD * 2.0).clamp(160.0, 1120.0);
        let space = (free.h - 24.0 - PAD - RIBBON - STEM - FOOT).max(90.0);
        let groups = &visit.groups;
        let n = groups.len().max(1);
        let pitch = (available / n as f32).clamp(46.0, 66.0).floor();
        let shown = n.min((available / pitch) as usize);
        let ribbon = shown as f32 * pitch;
        let group = visit.group();
        let count = group.map_or(1, |group| group.windows.len());
        let selected = group.map_or(0, |group| group.at);
        let most = ((available + GAP) / (172.0 + GAP)).floor().max(1.0) as usize;
        let columns = count.min(most);
        let rows = count.div_ceil(columns);
        let max_rows = ((space + GAP) / (151.0 + GAP)).floor().clamp(1.0, 3.0) as usize;
        let visible = rows.min(max_rows);
        // The ribbon stays under the pointer when moving between one and many windows.
        let deepest = groups.iter().map(|g| g.windows.len().div_ceil(most)).max().unwrap_or(1).min(max_rows);
        let height = (if deepest == 1 { 215.0 } else { deepest as f32 * 173.0 - GAP }).min(space);
        let cell_h = ((height + GAP) / visible as f32).floor() - GAP;
        let cell_w =
            ((available + GAP) / columns as f32 - GAP).min((cell_h - 61.0) * 1.86 + 16.0).max(available.min(164.0)).floor();
        let shelf = (cell_w + GAP) * columns as f32 - GAP;
        let width = ribbon.max(shelf).max(422.0).min(available) + PAD * 2.0;
        let height = PAD + RIBBON + STEM + height + FOOT;
        let pane = room.screen.centered(width, height);
        let y = pane.y.min(free.bottom() - height).max(free.y);
        let bounds = parts::around(Rect { y, ..pane });
        let pane = parts::inner(Rect::new(0.0, 0.0, bounds.w, bounds.h));
        let mid = pane.center().x;
        let first = (visit.app / shown) * shown;
        let apps = (first..(first + shown).min(groups.len()))
            .enumerate()
            .map(|(col, index)| {
                let x = mid - ribbon / 2.0 + col as f32 * pitch;
                (index, Rect::new(x + 2.0, pane.y + PAD, pitch - 4.0, RIBBON))
            })
            .collect();
        let page = visible * columns;
        let first = selected / page * page;
        let cards = (first..(first + page).min(count))
            .enumerate()
            .map(|(slot, index)| {
                let (row, col) = (slot / columns, slot % columns);
                let across = columns.min(count - first - row * columns);
                let x = mid - ((cell_w + GAP) * across as f32 - GAP) / 2.0 + (cell_w + GAP) * col as f32;
                let y = pane.y + PAD + RIBBON + STEM + (cell_h + GAP) * row as f32;
                Card::new(index, Rect::new(x, y, cell_w, cell_h))
            })
            .collect();
        let foot = Rect::new(pane.x + PAD, pane.bottom() - FOOT + 5.0, pane.w - 2.0 * PAD, 32.0);
        let scope = Rect::new(foot.right() - 172.0, foot.y + 1.0, 172.0, 30.0);
        Self { bounds, pane, apps, cards, scope, foot, columns }
    }
}
