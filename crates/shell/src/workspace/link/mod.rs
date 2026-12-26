//! The connection between Tsuta Win and Trellis. Tsuta Win waits, and Trellis calls when it starts or when it
//! hears that Tsuta Win is there.

mod guard;
mod pipe;
mod protocol;

pub(crate) use guard::Identity;
pub(crate) use pipe::{Owned, event};
pub use protocol::*;

use crate::pump::{lock, wait_for};
use crate::{Event, Sink, Trouble};
use pipe::{Outbox, Pipe};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, PostMessageW, RegisterWindowMessageW,
};
use windows::core::{Result, w};

#[derive(Clone, Debug)]
pub enum TrellisChange {
    /// Trellis is there and speaks this version.
    Connected {
        version: u32,
    },
    Said(FromTrellis),
    Gone,
    /// A program of another user or with less trust tried to connect.
    Refused,
}

/// The name of the pipe. Every user has one.
pub fn usual_name() -> Result<String> {
    user_sid().map(|user| format!("Tsuta Win {user}"))
}

/// The same user's SID as used by Windows for per-user registrations.
pub fn user_sid() -> Result<String> {
    Identity::own().map(|own| own.user)
}

/// The message that all windows get when Tsuta Win starts to wait for Trellis.
pub fn here_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("Tsuta Win is here")) }
}

type Questions = Mutex<HashMap<u64, Sender<Vec<TrellisWindow>>>>;

struct Shared {
    outbox: Arc<Outbox>,
    questions: Questions,
    next: AtomicU64,
    connected: AtomicBool,
    process: AtomicU32,
}

/// The side of Tsuta Win.
pub struct TrellisLink {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl TrellisLink {
    pub(crate) fn start(
        name: String,
        call_out: bool,
        sink: Sink,
        trouble: Trouble,
    ) -> Result<TrellisLink> {
        let outbox = Outbox::new()?;
        let shared = Arc::new(Shared {
            outbox,
            questions: Mutex::default(),
            next: AtomicU64::new(1),
            connected: AtomicBool::new(false),
            process: AtomicU32::new(0),
        });
        let own = shared.clone();
        let run = move || {
            if let Err(error) = serve(&name, call_out, &own, &sink) {
                trouble(error);
            }
        };
        let builder = std::thread::Builder::new()
            .name("trellis link".into())
            .stack_size(512 * 1024);
        let thread = builder.spawn(run).map_err(windows::core::Error::from)?;
        Ok(TrellisLink {
            shared,
            thread: Some(thread),
        })
    }

    /// Lost when Trellis is not there.
    pub fn say(&self, message: ToTrellis) {
        if self.is_connected() {
            self.shared.outbox.put(&message);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.shared.connected.load(Ordering::SeqCst)
    }

    pub(crate) fn foreground(&self) {
        let process = self.shared.process.load(Ordering::SeqCst);
        if process != 0 {
            let _ = unsafe {
                windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(process)
            };
        }
    }

    /// Asks Trellis for its windows. The answer comes through the receiver, which ends without one when
    /// Trellis is not there.
    pub(crate) fn ask_windows(&self) -> Receiver<Vec<TrellisWindow>> {
        let (tell, told) = channel();
        if self.is_connected() {
            let question = self.shared.next.fetch_add(1, Ordering::Relaxed);
            lock(&self.shared.questions).insert(question, tell);
            self.shared.outbox.put(&ToTrellis::TellWindows { question });
        }
        told
    }
}

impl Drop for TrellisLink {
    fn drop(&mut self) {
        self.shared.outbox.leave();
        if let Some(thread) = self.thread.take() {
            wait_for(thread);
        }
    }
}

fn serve(name: &str, call_out: bool, shared: &Shared, sink: &Sink) -> Result<()> {
    let tell = |change| sink(Event::Trellis(change));
    let own = Identity::own()?;
    let pipe = Pipe::open(name, &own)?;
    if call_out {
        let _ = unsafe { PostMessageW(Some(HWND_BROADCAST), here_message(), WPARAM(0), LPARAM(0)) };
    }
    while pipe.wait_for_partner(&shared.outbox)? {
        let Some((process, _)) = pipe
            .partner()
            .filter(|(_, partner)| partner.is_welcome(&own))
        else {
            pipe.hang_up();
            tell(TrellisChange::Refused);
            continue;
        };
        shared.outbox.clear();
        shared.outbox.put(&ToTrellis::Hello { version: VERSION });
        pipe.talk(&shared.outbox, |message| match message {
            FromTrellis::Hello { version } => {
                shared.process.store(process, Ordering::SeqCst);
                shared.connected.store(true, Ordering::SeqCst);
                tell(TrellisChange::Connected { version });
            }
            // Nobody may speak before the greeting.
            _ if !shared.connected.load(Ordering::SeqCst) => {}
            FromTrellis::Windows { question, windows } => {
                if let Some(asked) = lock(&shared.questions).remove(&question) {
                    let _ = asked.send(windows);
                }
            }
            FromTrellis::Unknown => {}
            message => tell(TrellisChange::Said(message)),
        });
        pipe.hang_up();
        shared.process.store(0, Ordering::SeqCst);
        lock(&shared.questions).clear();
        if shared.connected.swap(false, Ordering::SeqCst) {
            tell(TrellisChange::Gone);
        }
        if shared.outbox.is_leaving() {
            break;
        }
    }
    Ok(())
}

/// The side of Trellis.
pub struct LinkToWin {
    outbox: Arc<Outbox>,
    thread: Option<JoinHandle<()>>,
}

impl LinkToWin {
    /// Fails at once when Tsuta Win is not there. Everything it says comes on a thread of the link, and None
    /// means that it is gone.
    pub fn connect(
        name: &str,
        heard: impl Fn(Option<ToTrellis>) + Send + 'static,
    ) -> Result<LinkToWin> {
        let pipe = Pipe::call(name)?;
        let outbox = Outbox::new()?;
        outbox.put(&FromTrellis::Hello { version: VERSION });
        let own = outbox.clone();
        let run = move || {
            pipe.talk(&own, |message| heard(Some(message)));
            heard(None);
        };
        let builder = std::thread::Builder::new()
            .name("tsuta win link".into())
            .stack_size(512 * 1024);
        let thread = builder.spawn(run).map_err(windows::core::Error::from)?;
        Ok(LinkToWin {
            outbox,
            thread: Some(thread),
        })
    }

    pub fn say(&self, message: &FromTrellis) {
        self.outbox.put(message);
    }
}

impl Drop for LinkToWin {
    fn drop(&mut self) {
        self.outbox.leave();
        if let Some(thread) = self.thread.take() {
            wait_for(thread);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SOON: Duration = Duration::from_secs(5);

    fn started(name: &str) -> (TrellisLink, Receiver<TrellisChange>, String) {
        let name = format!("Tsuta Win test {name} {}", std::process::id());
        let (tell, told) = channel();
        let sink: Sink = Arc::new(move |event| {
            if let Event::Trellis(change) = event {
                let _ = tell.send(change);
            }
        });
        let link = TrellisLink::start(
            name.clone(),
            false,
            sink,
            Box::new(|error| panic!("{error}")),
        )
        .unwrap();
        (link, told, name)
    }

    /// The pipe appears a moment after the start.
    fn connect(name: &str, heard: Sender<Option<ToTrellis>>) -> LinkToWin {
        for _ in 0..200 {
            let heard = heard.clone();
            let told = move |message| {
                let _ = heard.send(message);
            };
            if let Ok(link) = LinkToWin::connect(name, told) {
                return link;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no connection");
    }

    #[test]
    fn both_sides_talk_and_trellis_may_come_again() {
        let (link, told, name) = started("talk");
        assert!(!link.is_connected());
        assert!(link.ask_windows().recv().is_err());
        for _ in 0..2 {
            let (heard, hears) = channel();
            let trellis = connect(&name, heard);
            assert!(matches!(
                told.recv_timeout(SOON).unwrap(),
                TrellisChange::Connected { version: VERSION }
            ));
            assert_eq!(
                hears.recv_timeout(SOON).unwrap(),
                Some(ToTrellis::Hello { version: VERSION })
            );

            let answer = link.ask_windows();
            let Some(ToTrellis::TellWindows { question }) = hears.recv_timeout(SOON).unwrap()
            else {
                panic!()
            };
            let tab = TrellisTab {
                folder: r"C:\관찰 기록".into(),
                ..Default::default()
            };
            let windows = vec![
                TrellisWindow {
                    tabs: vec![tab; 500],
                    ..Default::default()
                };
                20
            ];
            trellis.say(&FromTrellis::Windows {
                question,
                windows: windows.clone(),
            });
            assert_eq!(answer.recv_timeout(SOON).unwrap(), windows);

            link.say(ToTrellis::Undo { deed: 4 });
            assert_eq!(
                hears.recv_timeout(SOON).unwrap(),
                Some(ToTrellis::Undo { deed: 4 })
            );
            drop(trellis);
            assert_eq!(hears.recv_timeout(SOON).unwrap(), None);
            assert!(matches!(
                told.recv_timeout(SOON).unwrap(),
                TrellisChange::Gone
            ));
        }
    }

    #[test]
    fn trellis_notices_when_tsuta_win_ends() {
        let (link, told, name) = started("end");
        let (heard, hears) = channel();
        let _trellis = connect(&name, heard);
        assert!(matches!(
            told.recv_timeout(SOON).unwrap(),
            TrellisChange::Connected { .. }
        ));
        assert!(hears.recv_timeout(SOON).unwrap().is_some());
        drop(link);
        assert_eq!(hears.recv_timeout(SOON).unwrap(), None);
        assert!(LinkToWin::connect(&name, |_| ()).is_err());
    }

    #[test]
    fn the_name_can_be_taken_only_once() {
        let (_link, _told, name) = started("once");
        std::thread::sleep(Duration::from_millis(100));
        let (tell, told) = channel();
        let sink: Sink = Arc::new(|_| ());
        let refused = Box::new(move |error: windows::core::Error| tell.send(error.code()).unwrap());
        let _second = TrellisLink::start(name, false, sink, refused).unwrap();
        assert!(told.recv_timeout(SOON).is_ok());
    }
}
