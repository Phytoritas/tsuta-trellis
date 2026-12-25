//! What woke the services, counted for measurements. The numbers say how much of the work came from the PC.

use std::sync::atomic::{AtomicU32, Ordering};

/// One kind of news from Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woke {
    Key,
    /// The thread woke for one key or several together.
    Typing,
    Hook,
    Window,
    Timer,
    Media,
    Sound,
    Network,
    Power,
    Alerts,
    Quiet,
    Clipboard,
    Tray,
}

const ALL: [Woke; 13] = [
    Woke::Key,
    Woke::Typing,
    Woke::Hook,
    Woke::Window,
    Woke::Timer,
    Woke::Media,
    Woke::Sound,
    Woke::Network,
    Woke::Power,
    Woke::Alerts,
    Woke::Quiet,
    Woke::Clipboard,
    Woke::Tray,
];

static COUNTS: [AtomicU32; ALL.len()] = [const { AtomicU32::new(0) }; ALL.len()];

pub(crate) fn woke(what: Woke) {
    COUNTS[what as usize].fetch_add(1, Ordering::Relaxed);
}

/// How often each kind came since the start of the program.
pub fn counts() -> [(Woke, u32); ALL.len()] {
    ALL.map(|what| (what, COUNTS[what as usize].load(Ordering::Relaxed)))
}
