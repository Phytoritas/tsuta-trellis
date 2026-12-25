//! The history of the clipboard. What password managers mark as private is never looked at.

pub mod drag;
mod formats;
mod history;
mod kinds;
mod open;
mod paste;
pub use paste::{Destination, Paste};

pub use history::Clip;
pub use kinds::{Content, CopiedPicture};

use crate::counts::{Woke, woke};
use crate::pump::{Ear, Listener, Pump};
use crate::windows::{Program, process_of};
use crate::{Event, Picture, Sink, Trouble};
use history::History;
use open::{Formats, Opened};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

/// The longer side of the small picture.
const SMALL: u32 = 320;
/// Many programs fill the clipboard in several steps.
const READ: usize = 1;
const READ_AFTER: u32 = 50;
/// Another program has the clipboard open. Tried again a few times.
const TRIES: u32 = 8;
const MOST_TEXT: usize = 4 << 20;
const MOST_PICTURE: usize = 160 << 20;

pub struct Clipboard(Pump<Keeper>);

impl Clipboard {
    pub(crate) fn start(home: &Path, sink: Sink, trouble: Trouble) -> std::io::Result<Clipboard> {
        let home = home.to_owned();
        let make = move |window| Keeper::new(window, &home, sink);
        Pump::start("clipboard", Ear::Messages, make, trouble).map(Clipboard)
    }

    /// Puts something of the history on the clipboard again.
    pub fn copy_again(&self, id: u64) {
        self.0.run(move |keeper| {
            if let Some(content) = keeper.history.get(id).map(|clip| clip.content.clone()) {
                keeper.write(content);
            }
        });
    }

    /// Copies without making a new history entry. Only the original recipient may get the keys.
    pub fn paste(&self, id: u64, to: Destination, report: impl FnOnce(Paste) + Send + 'static) {
        self.0.run(move |keeper| {
            let content = keeper.history.get(id).map(|clip| clip.content.clone());
            let result = paste::deliver(
                || content.is_some_and(|content| keeper.put(&content, false)),
                || to.ready(keeper.window),
                paste::keys,
            );
            report(result);
        });
    }

    /// Gives the drawer the full content without touching the system clipboard.
    pub fn get(&self, id: u64, report: impl FnOnce(Option<Clip>) + Send + 'static) {
        self.0
            .run(move |keeper| report(keeper.history.get(id).cloned()));
    }

    /// Copies something new, for example letters that were read from a picture.
    pub fn copy(&self, content: Content) {
        self.0.run(move |keeper| keeper.write(content));
    }

    /// Pinned things also stay on the disk.
    pub fn pin(&self, id: u64, pinned: bool) {
        self.change(move |history| history.pin(id, pinned));
    }

    pub fn remove(&self, id: u64) {
        self.change(move |history| history.remove(id));
    }

    /// Forgets everything that is not pinned.
    pub fn clear(&self) {
        self.change(History::clear);
    }

    fn change(&self, change: impl FnOnce(&mut History) + Send + 'static) {
        self.0.run(move |keeper| {
            change(&mut keeper.history);
            keeper.tell();
        });
    }
}

struct Keeper {
    window: HWND,
    sink: Sink,
    history: History,
    formats: Formats,
    tries: u32,
}

impl Keeper {
    fn new(window: HWND, home: &Path, sink: Sink) -> Result<Keeper> {
        unsafe { AddClipboardFormatListener(window) }?;
        let keeper = Keeper {
            window,
            sink,
            history: History::open(home),
            formats: Formats::new(),
            tries: 0,
        };
        keeper.tell();
        Ok(keeper)
    }

    fn tell(&self) {
        (self.sink)(Event::Clipboard(self.history.clips().into()));
    }

    fn read_soon(&self) {
        unsafe { SetTimer(Some(self.window), READ, READ_AFTER, None) };
    }

    fn read(&mut self) {
        let owner = unsafe { GetClipboardOwner() }.unwrap_or_default();
        if owner == self.window || self.formats.is_marked_private() {
            return;
        }
        let Some(opened) = Opened::new(self.window) else {
            self.tries += 1;
            if self.tries < TRIES {
                self.read_soon();
            }
            return;
        };
        let content = if opened.wants_no_history(&self.formats) {
            None
        } else {
            self.content(&opened)
        };
        drop(opened);
        let Some(content) = content.and_then(Found::finished) else {
            return;
        };
        // Some programs copy without a window. Then it was most likely the one in front.
        let window = if owner.is_invalid() {
            unsafe { GetForegroundWindow() }
        } else {
            owner
        };
        let source = (process_of(window) != 0).then(|| Arc::new(Program::of(window)));
        self.history.add(content, source, SystemTime::now());
        self.tell();
    }

    /// Takes the bytes out as fast as possible, because other programs wait for the clipboard meanwhile.
    fn content(&self, opened: &Opened) -> Option<Found> {
        if let Some(files) = opened.bytes(CF_HDROP, MOST_TEXT) {
            let files = formats::files_in(&files);
            return (!files.is_empty()).then(|| Found::Content(Content::Files(files.into())));
        }
        if let Some(text) = opened.text(MOST_TEXT) {
            let page = opened.bytes(self.formats.page, MOST_TEXT);
            let page = page.map(|page| String::from_utf8_lossy(&page).into_owned());
            let content = Content::of_text(&text, page.as_deref());
            return (!text.trim().is_empty()).then_some(Found::Content(content));
        }
        if let Some(file) = opened.bytes(self.formats.png, MOST_PICTURE) {
            return Some(Found::Picture(file));
        }
        formats::bitmap_file(&opened.bytes(CF_DIBV5, MOST_PICTURE)?).map(Found::Bitmap)
    }

    fn write(&mut self, content: Content) {
        if self.put(&content, true) {
            self.history.add(content, None, SystemTime::now());
            self.tell();
        }
    }

    fn put(&self, content: &Content, keep: bool) -> bool {
        // Decoded before the clipboard is opened, for the same reason.
        let bitmap = match content {
            Content::Picture(picture) => Picture::decode(&picture.file, u32::MAX).ok(),
            _ => None,
        };
        let Some(opened) = Opened::new(self.window) else {
            return false;
        };
        let written = opened.empty().and_then(|()| match content {
            Content::Text(text)
            | Content::Colour { text, .. }
            | Content::Link { address: text, .. } => opened.put_text(text),
            Content::Files(files) => {
                const COPY: u32 = 1;
                opened.put(CF_HDROP, &formats::file_list(files))?;
                opened.put(self.formats.effect, &COPY.to_le_bytes())
            }
            Content::Picture(picture) => {
                opened.put(self.formats.png, &picture.file)?;
                bitmap.map_or(Ok(()), |bitmap| {
                    opened.put(CF_DIB, &formats::plain_bitmap(&bitmap))
                })
            }
        });
        if !keep && written.is_ok() {
            let _ = opened.put(self.formats.history, &0u32.to_le_bytes());
        }
        drop(opened);
        written.is_ok()
    }
}

const CF_DIB: u32 = 8;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;

/// What was taken from the clipboard and may still need work.
enum Found {
    Content(Content),
    Picture(Vec<u8>),
    Bitmap(Vec<u8>),
}

impl Found {
    fn finished(self) -> Option<Content> {
        let (whole, file) = match self {
            Found::Content(content) => return Some(content),
            Found::Picture(file) => (Picture::decode(&file, u32::MAX).ok()?, file),
            Found::Bitmap(bitmap) => {
                let whole = Picture::decode(&bitmap, u32::MAX).ok()?;
                let file = whole.to_png().ok()?;
                (whole, file)
            }
        };
        let small = whole.shrunk(SMALL).ok()?;
        let (width, height) = (whole.width, whole.height);
        Some(Content::Picture(CopiedPicture {
            width,
            height,
            file: file.into(),
            small,
        }))
    }
}

impl Listener for Keeper {
    fn message(
        &mut self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        _: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_CLIPBOARDUPDATE => {
                woke(Woke::Clipboard);
                self.tries = 0;
                self.read_soon();
            }
            WM_TIMER => {
                let _ = unsafe { KillTimer(Some(window), wparam.0) };
                self.read();
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        let _ = unsafe { RemoveClipboardFormatListener(self.window) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TestFolder;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    #[ignore = "replaces what is on the clipboard"]
    fn copied_text_comes_into_the_history() {
        let folder = TestFolder::new("clipboard");
        let (tell, told) = channel();
        let sink: Sink = Arc::new(move |event| {
            let _ = tell.send(event);
        });
        let clipboard =
            Clipboard::start(&folder.0, sink, Box::new(|error| panic!("{error}"))).unwrap();
        let next = || match told.recv_timeout(Duration::from_secs(5)).unwrap() {
            Event::Clipboard(clips) => clips,
            other => panic!("{other:?}"),
        };
        assert!(next().is_empty());
        clipboard.copy(Content::Text("먼저 핀 꽃이 먼저 익습니다".into()));
        assert_eq!(next().len(), 1);
    }
}
