//! Hands events to a window. The window gets one message, however many events are waiting.

use crate::pump::lock;
use crate::{Event, Sink, WindowId};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Default)]
pub struct Mailbox(Arc<Mutex<Waiting>>);

#[derive(Default)]
struct Waiting {
    events: Vec<Event>,
    /// The window knows that something is here.
    is_told: bool,
}

impl Mailbox {
    /// Low-level input must return at once, even while the UI drains other news.
    pub(crate) fn try_post(&self, window: WindowId, message: u32, event: Event) -> bool {
        let Ok(mut waiting) = self.0.try_lock() else {
            return false;
        };
        if !waiting.is_told
            && unsafe { PostMessageW(Some(window.handle()), message, WPARAM(0), LPARAM(0)) }
                .is_err()
        {
            return false;
        }
        waiting.is_told = true;
        waiting.events.push(event);
        true
    }

    /// The sink puts events here and posts the message to the window when it does not know of any yet.
    pub fn new(window: WindowId, message: u32) -> (Mailbox, Sink) {
        let mailbox = Mailbox::default();
        let waiting = mailbox.0.clone();
        let sink = move |event| {
            let mut waiting = lock(&waiting);
            waiting.events.push(event);
            if !waiting.is_told {
                let post =
                    unsafe { PostMessageW(Some(window.handle()), message, WPARAM(0), LPARAM(0)) };
                waiting.is_told = post.is_ok();
            }
        };
        (mailbox, Arc::new(sink))
    }

    /// Everything that arrived since the last time.
    pub fn take(&self) -> Vec<Event> {
        let mut waiting = lock(&self.0);
        waiting.is_told = false;
        std::mem::take(&mut waiting.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tidy::TidyChange;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    #[test]
    fn many_events_come_with_one_message() {
        let hidden = unsafe {
            let class = w!("STATIC");
            CreateWindowExW(
                Default::default(),
                class,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        };
        let hidden = hidden.unwrap();
        let (mailbox, sink) = Mailbox::new(hidden.into(), WM_APP);
        let posted = || {
            let mut message = MSG::default();
            let next =
                || unsafe { PeekMessageW(&mut message, Some(hidden), WM_APP, WM_APP, PM_REMOVE) };
            std::iter::repeat_with(next)
                .take_while(|found| found.as_bool())
                .count()
        };
        for _ in 0..3 {
            sink(Event::Tidy(TidyChange::Sharing(true)));
        }
        assert_eq!((posted(), mailbox.take().len()), (1, 3));
        sink(Event::Tidy(TidyChange::Sharing(false)));
        assert_eq!(
            (posted(), mailbox.take().len(), mailbox.take().len()),
            (1, 1, 0)
        );
        unsafe { DestroyWindow(hidden) }.unwrap();
    }
}
