//! A program holding a file is asked to close only after the user chooses its window.
use crate::app::{App, Asked, Dialog};
use crate::engine::Event;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use trellis_actions::api::{ActionId, ActionState, ActionStatus, Reason, Request};
use trellis_actions::locks::{self, Holder, Release};
use trellis_words::words;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug)]
pub struct Retry {
    pub id: ActionId,
    pub paths: Vec<PathBuf>,
    pub request: Request,
    pub deleted: Vec<trellis_actions::api::Doomed>,
    pub renamed: Option<PathBuf>,
}

// DeleteForever checks this again inside the engine. Recycle also needs a
// check when the user took time to save a document or answer another app.
fn still_shown(items: &[trellis_actions::api::Doomed]) -> bool {
    items.iter().all(|item| {
        item.shown.is_none_or(|shown| {
            std::fs::symlink_metadata(&item.path).is_ok_and(|meta| (meta.is_dir(), meta.creation_time()) == shown)
        })
    })
}

impl Retry {
    /// Never repeat a successful move or a deletion. A batch rename is atomic.
    pub fn of(status: &ActionStatus, asked: &mut Asked) -> Option<Self> {
        if asked.unwanted || status.state != ActionState::Finished {
            return None;
        }
        let mut paths: Vec<_> = status.failures.iter().filter(|f| f.reason == Reason::InUse).map(|f| f.path.clone()).collect();
        if paths.is_empty() {
            return None;
        }
        let mut request = asked.retry.take()?;
        // MoveFileEx reports the destination even when a lock on the source
        // prevented the rename. Restore the original path before looking for its holder.
        match &request {
            Request::Rename { path, name } => {
                let destination = path.with_file_name(name);
                for item in &mut paths {
                    if *item == destination {
                        *item = path.clone();
                    }
                }
            }
            Request::Move { sources, into } => {
                for item in &mut paths {
                    if item.parent() == Some(into.as_path())
                        && let Some(source) = sources.iter().find(|p| p.file_name() == item.file_name())
                    {
                        *item = source.clone();
                    }
                }
            }
            _ => {}
        }
        let failed = |path: &PathBuf| paths.contains(path) && !status.arrivals.iter().any(|a| &a.from == path);
        match &mut request {
            Request::Recycle { paths } | Request::Move { sources: paths, .. } => {
                paths.retain(failed);
                if paths.is_empty() {
                    return None;
                }
            }
            Request::DeleteForever { items } => {
                items.retain(|item| failed(&item.path));
                if items.is_empty() {
                    return None;
                }
            }
            Request::Rename { path, .. } if failed(path) => (),
            Request::RenameMany { .. } if status.arrivals.is_empty() && status.results.is_empty() => (),
            _ => return None,
        }
        let deleted = asked.deleted.iter().filter(|item| failed(&item.path)).cloned().collect();
        Some(Self { id: status.id, request, paths, deleted, renamed: asked.renamed.clone() })
    }

    pub fn action(&self) -> &'static str {
        match self.request {
            Request::Recycle { .. } => words().close_recycle,
            Request::DeleteForever { .. } => words().close_delete,
            Request::Move { .. } => words().close_move,
            _ => words().close_rename,
        }
    }
}

pub struct Held {
    pub retry: Retry,
    pub holders: Vec<Holder>,
    pub index: usize,
    pub message: Option<&'static str>,
    pub waiting: Option<Arc<AtomicBool>>,
    wait: Option<locks::Waiting>,
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(cancel) = &self.waiting {
            cancel.store(true, Ordering::Release);
        }
    }
}

impl Held {
    pub fn new(retry: Retry, holders: Vec<Holder>) -> Self {
        Self { retry, holders, index: 0, message: None, waiting: None, wait: None }
    }

    pub fn holder(&self) -> &Holder {
        &self.holders[self.index]
    }

    pub fn note(&self) -> &'static str {
        let holder = self.holder();
        self.message.unwrap_or_else(|| {
            if self.waiting.is_some() {
                words().waiting_close
            } else if holder.own || holder.window().is_none() {
                words().manual_close
            } else {
                words().save_first
            }
        })
    }

    pub fn labels(&self) -> Vec<String> {
        let holder = self.holder();
        let mut labels = vec![(words().go_program)(&holder.name), self.retry.action().into()];
        if self.holders.len() > 1 {
            labels.push(words().next_program.into());
        }
        labels.push(words().cancel.into());
        labels
    }

    pub fn enabled(&self, button: usize) -> bool {
        match button {
            0 => self.waiting.is_none() && !self.holder().windows.is_empty(),
            1 => self.waiting.is_none() && !self.holder().own && self.holder().window().is_some(),
            2 if self.holders.len() > 1 => self.waiting.is_none(),
            _ => true,
        }
    }
}

impl App {
    pub(crate) fn find_holder(&self, retry: Retry) {
        self.engine.ask(move |results| {
            if let Ok(holders) = locks::holders(&retry.paths)
                && !holders.is_empty()
            {
                results.push(Event::Holders(Box::new(retry), holders));
            }
        });
    }

    pub(crate) fn held_button(&mut self, button: usize) {
        let Some(Dialog::Held(held)) = self.dialogs.front_mut() else {
            return;
        };
        if !held.enabled(button) {
            return;
        }
        let holder = held.holder().clone();
        let id = held.retry.id;
        let paths = held.retry.paths.clone();
        self.dirty = true;
        match button {
            0 => {
                let sent = self.engine.ask(move |results| {
                    let Some(window) = holder.windows.first() else {
                        return;
                    };
                    let same = locks::holders(&paths).is_ok_and(|list| {
                        list.iter().any(|h| {
                            h.process == holder.process
                                && h.started == holder.started
                                && h.windows.iter().any(|w| w.handle == window.handle)
                        })
                    });
                    let hwnd = HWND(window.handle as *mut _);
                    if same {
                        unsafe {
                            if IsIconic(hwnd).as_bool() {
                                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                            }
                            if SetForegroundWindow(hwnd).as_bool() {
                                return;
                            }
                        }
                    }
                    results.push(Event::NoWindow(id, holder.process));
                });
                if !sent {
                    held.message = Some(words().not_closed);
                }
            }
            1 => {
                let results = self.engine.results.clone();
                let deleted = held.retry.deleted.clone();
                let stop = Arc::new(AtomicBool::new(false));
                held.waiting = Some(stop.clone());
                held.message = None;
                let sent = self.engine.ask(move |queue| {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    if !still_shown(&deleted) {
                        queue.push(Event::Changed(id));
                        return;
                    }
                    // Refresh ownership before asking. A program may have closed just
                    // this document and reused its window while the question was open.
                    let same = locks::holders(&paths).is_ok_and(|list| {
                        list.iter().any(|now| {
                            now.process == holder.process
                                && now.started == holder.started
                                && now.window().map(|w| w.handle) == holder.window().map(|w| w.handle)
                        })
                    });
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    if !same {
                        queue.push(Event::Released(id, Release::NoWindow));
                        return;
                    }
                    let answered = Arc::new(AtomicBool::new(false));
                    let sent = answered.clone();
                    let wait = locks::close_and_wait(paths, holder, Duration::from_secs(30), move |release| {
                        sent.store(true, Ordering::Release);
                        if release == Release::Free && !still_shown(&deleted) {
                            results.push(Event::Changed(id));
                        } else {
                            results.push(Event::Released(id, release));
                        }
                    });
                    if let Some(wait) = wait {
                        queue.push(Event::Waiting(id, crate::engine::Waiting(wait)));
                    } else if !answered.load(Ordering::Acquire) {
                        queue.push(Event::Released(id, Release::Held));
                    }
                });
                if !sent {
                    held.waiting = None;
                    held.message = Some(words().not_closed);
                } else {
                    self.dialog_button = held.labels().len() - 1;
                }
            }
            2 if held.holders.len() > 1 => {
                held.index = (held.index + 1) % held.holders.len();
                held.message = None;
            }
            _ => {
                self.dialogs.pop_front();
                self.next_dialog();
            }
        }
    }

    pub(crate) fn waiting_for(&mut self, id: ActionId, wait: locks::Waiting) {
        for dialog in &mut self.dialogs {
            if let Dialog::Held(h) = dialog
                && h.retry.id == id
                && h.waiting.is_some()
            {
                h.wait = Some(wait);
                break;
            }
        }
    }

    pub(crate) fn released(&mut self, id: ActionId, release: Release) {
        let Some(index) = self.dialogs.iter().position(|d| matches!(d,Dialog::Held(h) if h.retry.id==id)) else { return };
        let Dialog::Held(h) = &mut self.dialogs[index] else { return };
        let waiting = h.waiting.take().is_some();
        h.wait = None;
        if !waiting {
            return;
        }
        if release != Release::Free {
            h.message = Some(if release == Release::NoWindow { words().no_window } else { words().not_closed });
            return;
        }
        let Some(Dialog::Held(mut h)) = self.dialogs.remove(index) else { return };
        if index == 0 {
            self.next_dialog();
        }
        let asked = Asked { deleted: std::mem::take(&mut h.retry.deleted), renamed: h.retry.renamed.take(), ..Asked::default() };
        self.ask(h.retry.request.clone(), asked);
    }
}
