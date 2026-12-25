//! The same places serve painting, hit testing and screen readers.
use super::*;
use tsuta_ui::desk::{BELOW_BAR, BUTTON_HEIGHT};

pub(super) fn dock(room: &Room, state: &State, w: f32, h: f32) -> (Rect, f32) {
    let free = room.free();
    let open = |screen| state.is_open(screen);
    let drawer = open(Screen::Drawer);
    let bar = room.anchor.is_some_and(|a| !a.overlap(room.bar).is_empty())
        && matches!(state.moments.front(), Some(Moment::Work(_)))
        && ![Screen::Sheet, Screen::Find, Screen::Tidy].into_iter().any(open);
    if bar {
        let pane = room.beside_bar(w, h, BELOW_BAR);
        if !drawer || pane.right() <= free.right() - 344. {
            return (pane, if room.at_bottom { 8. } else { -8. });
        }
    }
    let left = if drawer && free.w < 1360. { free.x + 16. } else { free.right() - w - if drawer { 344. } else { 16. } };
    let mut top = free.y + 16.;
    let mut bottom = free.bottom() - 16.;
    // A bottom bar also puts the sheet and tidy at the bottom. Use the other end then.
    if open(Screen::Sheet) || open(Screen::Tidy) {
        let occupied = if open(Screen::Sheet) { 450. } else { 156. } + 16.;
        if room.at_bottom {
            bottom = free.bottom() - occupied;
        } else {
            top = free.y + occupied;
        }
    }
    if open(Screen::Find) {
        let find_height = 465.0_f32.min(free.h - 32.);
        let find_width = 820.0_f32.min(free.w - 32.);
        let right = free.center().x + find_width / 2.;
        if left < right + 6. && left + w > right - find_width - 6. {
            top = free.y + (free.h - find_height) * 0.142 + find_height + 6.;
        }
    }
    let height = h.min(bottom - top);
    let minimum = match state.moments.front() {
        Some(Moment::Download { .. }) => 148.,
        Some(Moment::Work(_)) => 140.,
        Some(Moment::Deeds) => 100.,
        _ => 124.,
    };
    if height < minimum || w > free.w - if drawer { 360. } else { 32. } {
        return (Rect::default(), 8.);
    }
    (Rect::new(left, bottom - height, w, height), 8.)
}

pub(super) fn reading_body(p: Rect) -> Rect {
    Rect::new(p.x + 14., p.y + 41., p.w - 32., p.h - 96.)
}

pub(super) fn lines(text: &str) -> (&str, &str) {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    (first.trim_end_matches('\r'), rest)
}

pub(super) fn row(p: Rect, n: usize) -> Rect {
    Rect::new(p.x + 14., p.y + 43. + 44. * n as f32, p.w - 28., 44.)
}

pub(super) fn title_line(row: Rect) -> Rect {
    Rect::new(row.x + 37., row.y + 3., row.w - 120., 20.)
}

pub(super) fn rows(p: Rect) -> usize {
    ((p.h - 43.) / 44.).floor().max(1.) as usize
}

/// Waiting prompts can also be reached from Recent actions after a quiet period.
pub(super) fn count(state: &State) -> usize {
    state.moments.deeds.len() + state.moments.missed.len()
}

impl Moments {
    pub(super) fn layout(&mut self, room: &Room, state: &State, canvas: &mut Canvas) -> Rect {
        let m = &state.moments;
        let mut text_height = 0.;
        let (w, h) = match m.front() {
            Some(Moment::Download { .. }) => (372., 148.),
            Some(Moment::Work(_)) => (368., 192.),
            Some(Moment::Reading(text)) => {
                let (first, rest) = lines(text);
                text_height = canvas.paragraph_height(first, 288., parts::bold(14.5));
                if !rest.is_empty() {
                    text_height += 3. + canvas.paragraph_height(rest, 288., parts::body(state.dark));
                }
                (320., (text_height.ceil() + 99.).clamp(124., 196.))
            }
            Some(Moment::Deeds) => {
                // Measure every title so scrolling doesn't move the buttons. Leave room for the drawer.
                let usual = 340.;
                let line = title_line(row(Rect { w: usual, ..Rect::default() }, 0));
                let widest = m.deeds.iter().map(|(_, d)| canvas.width(&d.title, parts::strong())).fold(0., f32::max);
                let available = room.free().w - if state.is_open(Screen::Drawer) { 360. } else { 32. };
                let width = (usual + widest.ceil() - line.w).clamp(usual, available.clamp(usual, 560.));
                (width, (56. + 44. * count(state) as f32).clamp(100., 196.))
            }
            None => return Rect::default(),
        };
        let (pane, dy) = dock(room, state, w, h);
        self.dy = dy;
        if pane.is_empty() {
            self.pane = Rect::default();
            return Rect::new(room.screen.x, room.screen.y, 1., 1.);
        }
        let window = parts::around(pane);
        self.pane = parts::inner(Rect { x: 0., y: 0., ..window });
        self.limit = match m.front() {
            Some(Moment::Deeds) => count(state).saturating_sub(rows(pane)) as f32,
            Some(Moment::Reading(_)) => (text_height - reading_body(pane).h).max(0.),
            _ => 0.,
        };
        self.scroll = self.scroll.min(self.limit);
        window
    }

    pub(super) fn controls(&self, state: &State) -> Vec<Control> {
        let m = &state.moments;
        let p = self.pane;
        let mut controls = Vec::new();
        if p.is_empty() {
            return controls;
        }
        let mut add = |action, area, label, icon, primary| controls.push(Control { action, area, label, icon, primary });
        let button = |x, w| Rect::new(p.x + x, p.bottom() - 14. - BUTTON_HEIGHT, w, BUTTON_HEIGHT);
        match m.front() {
            Some(Moment::Download { folder, .. }) => {
                if folder.is_some() {
                    add(Act::Move, button(14., 190.), either("옮기기", "Move"), None, true);
                    add(Act::Choose, button(212., 146.), either("다른 폴더", "Another folder"), Some(Icon::FolderLine), false);
                } else {
                    add(Act::Choose, button(14., 344.), either("폴더 선택", "Choose folder"), Some(Icon::FolderLine), true);
                }
            }
            Some(Moment::Work(id)) => {
                if let Some(r) = m.work(*id)
                    && !ended(r)
                {
                    let held = r.work.state == WorkState::Held;
                    let label = if held { either("이어서 옮기기", "Resume") } else { words::hold_work() };
                    add(
                        Act::Hold(*id, !held),
                        button(226., 128.),
                        label,
                        Some(if held { Icon::PlayFull } else { Icon::Pause }),
                        false,
                    );
                }
            }
            Some(Moment::Reading(text)) => {
                let empty = text.trim().is_empty();
                if !empty {
                    add(Act::Copy, button(14., 150.), either("복사", "Copy"), Some(Icon::Copy), true);
                }
                let area = if empty { button(14., 292.) } else { button(172., 134.) };
                add(Act::Read, area, either("다시 고르기", "Select again"), Some(Icon::Capture), empty);
            }
            Some(Moment::Deeds) => {
                for n in 0..rows(p) {
                    let index = self.scroll as usize + n;
                    let line = row(p, n);
                    let area = Rect::new(line.right() - 76., line.y + 8., 76., 28.);
                    if let Some((id, _)) = m.deeds.get(index) {
                        add(Act::Undo(*id), area, words::take_back(), None, false);
                    } else if index < count(state) {
                        add(Act::Show(index - m.deeds.len()), area, either("보기", "View"), None, false);
                    }
                }
            }
            _ => {}
        }
        add(Act::Close, Rect::new(p.right() - 34., p.y + 8., 24., 24.), words::close(), Some(Icon::Close), false);
        controls
    }
}
