//! The OLE callback needs only the geometry of the visible buttons. The
//! normal panel loop handles the hover and its one wake-up.

use super::{Failure, Wish};
use crate::bar::Piece;
use crate::state::{App, Command};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tsuta_shell::WindowId;
use tsuta_shell::system::clipboard::Content;
use tsuta_ui::geometry::{Point, Rect};

#[derive(Clone, Default)]
pub struct Buttons(Arc<Mutex<Vec<(Rect, String)>>>);

impl Buttons {
    pub(crate) fn set<'a>(&self, pieces: impl Iterator<Item = (&'a Piece, Rect)>, scale: f32) {
        let mut buttons = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        buttons.clear();
        for (piece, rect) in pieces {
            if let Piece::App(key) = piece {
                buttons.push((Rect::new(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale), key.clone()));
            }
        }
    }

    pub(crate) fn at(&self, at: Point) -> Option<String> {
        let buttons = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        buttons.iter().find(|(rect, _)| rect.contains(at)).map(|(_, key)| key.clone())
    }
}

pub(crate) struct Over(pub Option<String>);

#[derive(Default)]
pub(crate) struct Hover(Option<(String, Instant)>);

impl Hover {
    pub(crate) fn change(&mut self, key: Option<String>, now: Instant) -> Option<Instant> {
        self.0 = key.map(|key| (key, now + Duration::from_millis(500)));
        self.0.as_ref().map(|(_, when)| *when)
    }

    pub(crate) fn wake(&mut self, now: Instant) -> Result<Option<String>, Instant> {
        if let Some((_, time)) = &self.0
            && *time > now
        {
            return Err(*time);
        }
        Ok(self.0.take().map(|(key, _)| key))
    }
}

pub(crate) fn front(app: &App) -> Option<WindowId> {
    if app.is_active() {
        return None;
    }
    app.windows.iter().find(|open| !open.minimized).or_else(|| app.windows.first()).map(|open| open.id)
}

pub(crate) fn dropped(key: String, content: Option<(Content, String)>) -> Command {
    match content {
        Some((Content::Files(paths), _)) if !paths.is_empty() => Command::App(Wish::Open { key, paths, dropped: true }),
        _ => Command::Say(Failure::Open.words().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Open;
    use crate::words;
    use trellis_words::Language;

    #[test]
    fn hit_testing_uses_physical_pixels_and_leaves_other_buttons_alone() {
        let buttons = Buttons::default();
        let parts = [Piece::Capture, Piece::App("editor".into())];
        buttons.set(parts.iter().enumerate().map(|(i, p)| (p, Rect::new(30.0 * i as f32, 0.0, 30.0, 40.0))), 2.0);
        assert!(buttons.at(Point { x: 45.0, y: 12.0 }).is_none());
        assert_eq!(buttons.at(Point { x: 90.0, y: 60.0 }).as_deref(), Some("editor"));
    }

    #[test]
    fn changing_buttons_cancels_the_first_wake_and_leaving_cancels_the_next() {
        let mut hover = Hover::default();
        let now = Instant::now();
        let first = hover.change(Some("one".into()), now).unwrap();
        assert_eq!(first - now, Duration::from_millis(500));
        let second = hover.change(Some("two".into()), now + Duration::from_millis(300)).unwrap();
        assert_eq!(hover.wake(first), Err(second));
        assert_eq!(hover.wake(second), Ok(Some("two".into())));
        assert_eq!(hover.wake(second), Ok(None));
        hover.change(Some("one".into()), now);
        hover.change(None, now);
        assert_eq!(hover.wake(first), Ok(None));
        let mut app = App::default();
        assert_eq!(front(&app), None);
        app.windows.push(Open { id: WindowId(3), minimized: true, ..Open::default() });
        assert_eq!(front(&app), Some(WindowId(3)));
        app.windows[0].active = true;
        assert_eq!(front(&app), None);
    }

    #[test]
    fn a_drop_keeps_its_recipient_and_never_goes_to_the_drawer() {
        let _turn = words::speak(Language::Korean);
        let files = Content::Files(Arc::from([r"C:\a.txt".into(), r"C:\b.txt".into()]));
        let action = dropped("editor".into(), Some((files, String::new())));
        assert!(matches!(action, Command::App(Wish::Open { key, paths, dropped: true }) if key == "editor" && paths.len() == 2));
        let text = Content::of_text("hello", None);
        for item in [None, Some((text, String::new())), Some((Content::Files(Arc::from([])), String::new()))] {
            assert!(matches!(dropped("editor".into(), item), Command::Say(_)));
        }
    }
}
