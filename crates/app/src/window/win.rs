//! One connection serves all the windows on this thread. An absent Win costs one failed call after first paint.
use super::*;
use crate::companion::{Reports, restore, snapshot};
use std::sync::mpsc::Sender;
use trellis_actions::api::ActionId;
use tsuta_shell::workspace::link::{self, FromTrellis, LinkToWin, ToTrellis, TrellisWindow};

pub(super) const MAIL: u32 = WM_APP + 8;
pub(super) const QUIT_ALL: u32 = WM_APP + 10;

pub(super) struct Desk {
    pub windows: Vec<Rc<Window>>,
    pub here: u32,
    incoming: Option<Receiver<Option<ToTrellis>>>,
    outgoing: Option<Sender<FromTrellis>>,
    joined: bool,
    again: bool,
    /// Trellis was asked to end, so its open questions end with it. Closing a window leaves them alone.
    ending: bool,
    front: HWND,
}

impl Desk {
    pub fn new(window: Rc<Window>, enabled: bool) -> Self {
        let here = if enabled { link::here_message() } else { 0 };
        let front = window.handle;
        let (joined, again, ending) = (false, false, false);
        Self { windows: vec![window], here, incoming: None, outgoing: None, joined, again, ending, front }
    }

    pub fn call(&mut self) {
        if self.here == 0 {
            return;
        }
        if self.incoming.is_some() {
            self.again = true;
            return;
        }
        let trial = settings::own_home().is_some();
        let name = if trial {
            let Ok(name) = std::env::var("TRELLIS_TEST_PIPE") else {
                return;
            };
            if !name.starts_with("Trellis test ") {
                return;
            }
            Some(name)
        } else {
            None
        };
        let (say, listen) = channel();
        let (send, receive) = channel();
        let thread = unsafe { GetCurrentThreadId() };
        let run = move || {
            let tell = move |message| {
                if send.send(message).is_ok() {
                    let _ = unsafe { PostThreadMessageW(thread, MAIL, WPARAM(0), LPARAM(0)) };
                }
            };
            let heard = tell.clone();
            let name = name.or_else(|| link::usual_name().ok());
            let Some(connection) = name.and_then(|name| LinkToWin::connect(&name, heard).ok()) else {
                tell(None);
                return;
            };
            for message in listen {
                connection.say(&message);
            }
        };
        if std::thread::Builder::new().name("Trellis to Win".into()).stack_size(512 * 1024).spawn(run).is_ok() {
            self.incoming = Some(receive);
            self.outgoing = Some(say);
        }
    }

    pub fn receive(&mut self) {
        while let Some(message) = self.incoming.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match message {
                None => {
                    self.incoming = None;
                    self.outgoing = None;
                    if self.joined {
                        for window in &self.windows {
                            window.connect(None);
                        }
                    }
                    self.joined = false;
                    if std::mem::take(&mut self.again) {
                        self.call();
                    }
                }
                Some(ToTrellis::Hello { version: link::VERSION }) if !self.joined => {
                    self.joined = true;
                    for window in &self.windows {
                        window.connect(self.outgoing.clone());
                    }
                }
                Some(message) if self.joined => self.answer(message),
                _ => (),
            }
        }
    }

    fn answer(&mut self, message: ToTrellis) {
        let Some(first) = self.windows.first() else { return };
        match message {
            ToTrellis::TellWindows { question } => {
                let windows = self.windows.iter().filter_map(|window| window.snapshot()).collect();
                if let Some(out) = &self.outgoing {
                    let _ = out.send(FromTrellis::Windows { question, windows });
                }
            }
            ToTrellis::Hold { work, on } => {
                let id = ActionId(work);
                for window in &self.windows {
                    let state = window.state.borrow();
                    if state.app.asked.contains_key(&id) {
                        let actions = &state.app.engine.actions;
                        if on {
                            actions.pause(id);
                        } else {
                            actions.resume(id);
                        }
                        break;
                    }
                }
            }
            ToTrellis::Undo { deed } => {
                let id = ActionId(deed);
                for window in &self.windows {
                    let kind = window
                        .state
                        .borrow()
                        .app
                        .engine
                        .actions
                        .history()
                        .iter()
                        .find(|past| past.id == id)
                        .map(|past| past.kind);
                    if let Some(kind) = kind {
                        window.with(|state| state.app.win_undo(id, kind));
                        return;
                    }
                }
                if let Some(out) = &self.outgoing {
                    let _ = out.send(FromTrellis::Undone { deed, worked: false });
                }
            }
            ToTrellis::Show { ref paths } | ToTrellis::Select { ref paths } => {
                let window = self.windows.iter().find(|window| window.handle == self.front).unwrap_or(first);
                let available =
                    window.state.borrow().app.may_go() || (paths.len() == 1 && matches!(message, ToTrellis::Show { .. }));
                let window = if available {
                    window.clone()
                } else if let Some(extra) = self.additional() {
                    extra
                } else {
                    return;
                };
                window.with(|state| match message {
                    ToTrellis::Select { paths } => state.app.select_files(paths),
                    ToTrellis::Show { paths } if paths.is_empty() => state.app.run(Command::NewTab),
                    ToTrellis::Show { paths } => state.app.show_files(paths),
                    _ => unreachable!(),
                });
                window.appear();
            }
            ToTrellis::OpenWindows { windows } => {
                for saved in windows {
                    if !saved.tabs.iter().any(|tab| tab.folder.is_absolute()) {
                        continue;
                    }
                    let hidden = self
                        .windows
                        .iter()
                        .find(|w| {
                            let state = w.state.borrow();
                            state.app.hidden && state.app.may_go() && !state.app.is_busy()
                        })
                        .cloned();
                    if let Some(window) = hidden.or_else(|| self.additional()) {
                        window.reopen(saved);
                    }
                }
            }
            _ => (),
        }
    }

    fn additional(&mut self) -> Option<Rc<Window>> {
        let (mut settings, tags) = {
            let state = self.windows.first()?.state.borrow();
            (state.app.settings.clone(), state.app.tags.clone())
        };
        let beginning = settings.beginning;
        settings.beginning = Beginning::First;
        settings.tabs.clear();
        let mut app = App::with_tags(Engine::for_a_question(), settings, None, None, Instant::now(), Some(tags));
        app.settings.beginning = beginning;
        let opening = Opening {
            class: EXTRA,
            style: WS_OVERLAPPEDWINDOW,
            owner: None,
            area: first_area(USUAL, None),
            placement: None,
            hidden: true,
        };
        let window = create(app, opening).ok()?;
        window.connect(self.outgoing.clone());
        self.windows.push(window.clone());
        Some(window)
    }

    pub fn dispatch(&mut self, message: &MSG) -> bool {
        if message.message == QUIT_ALL && message.hwnd == HWND::default() {
            self.ending = true;
            for window in &self.windows {
                window.quit();
            }
            return true;
        }
        if message.message == MAIL {
            self.receive();
            return true;
        }
        if self.here != 0 && message.message == self.here {
            if self.windows.first().is_some_and(|window| window.handle == message.hwnd) {
                self.call();
            }
            return true;
        }
        if matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
            return self.windows.iter().find(|w| w.handle == message.hwnd).is_some_and(|w| w.key(message));
        }
        false
    }

    pub fn after(&mut self) {
        if self.windows.len() > 1 {
            // Only one store writes tags. Siblings begin with the same revision and
            // handle one message at a time, so only the writer has a newer copy.
            let revision = |w: &Rc<Window>| w.state.borrow().app.tags.revision;
            let newest = self.windows.iter().max_by_key(|w| revision(w)).unwrap();
            let latest = revision(newest);
            for window in &self.windows {
                if revision(window) != latest {
                    window.with(|state| {
                        state.app.tags = newest.state.borrow().app.tags.clone();
                        state.app.tags.keep(&state.app.engine.store);
                        state.app.tags_arrived();
                    });
                }
            }
            let first = &self.windows[0];
            if first.closing.get()
                && let Some(next) = self.windows.iter().find(|w| !w.closing.get())
            {
                std::mem::swap(&mut first.state.borrow_mut().app.engine.store, &mut next.state.borrow_mut().app.engine.store);
            }
        }
        self.windows.retain(|window| !window.closing.get());
        if self.ending && self.windows.is_empty() {
            questions::cancel_all();
        }
        if self.windows.len() > 1 {
            let handle = unsafe { GetActiveWindow() };
            if self.windows.iter().any(|w| w.handle == handle) {
                self.front = handle;
            }
        }
    }
}

impl Window {
    fn connect(&self, sender: Option<Sender<FromTrellis>>) {
        self.with(|state| {
            let app = &mut state.app;
            app.win = Reports::default();
            app.win.sender = sender;
            app.win.window = self.handle.0 as i64;
            if app.win.connected() {
                for job in &app.jobs {
                    app.win.status(&job.status, app.now);
                }
                app.win.history(app.engine.actions.history(), None);
            } else if app.menu.as_ref().is_some_and(|m| m.entries.iter().any(|e| e.command == crate::app::Command::Gather)) {
                app.menu = None;
                app.dirty = true;
            }
        });
    }

    fn snapshot(&self) -> Option<TrellisWindow> {
        let state = self.state.try_borrow().ok()?;
        if state.app.hidden || self.closing.get() {
            return None;
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe { GetWindowPlacement(self.handle, &mut p).ok()? };
        let mut frame = p.rcNormalPosition;
        let minimized = unsafe { IsIconic(self.handle).as_bool() };
        let maximized = unsafe { IsZoomed(self.handle).as_bool() } || (minimized && p.flags.contains(WPF_RESTORETOMAXIMIZED));
        let (dx, dy) = workspace_offset(&frame);
        unsafe {
            let _ = OffsetRect(&mut frame, dx, dy);
        }
        if !minimized
            && !maximized
            && let Some(seen) = self.visible_frame()
        {
            frame = seen;
        }
        let mut tabs: Vec<_> = state.app.tabs.iter().map(snapshot).collect();
        if state.app.found().is_some()
            && let Some(context) = state.app.context()
            && let Some(tab) = tabs.get_mut(state.app.tab)
        {
            tab.selected = context.paths();
        }
        Some(TrellisWindow {
            window: self.handle.0 as i64,
            frame: frame.into(),
            maximized,
            minimized,
            active: state.app.tab,
            tabs,
        })
    }

    fn visible_frame(&self) -> Option<RECT> {
        let mut seen = RECT::default();
        unsafe {
            DwmGetWindowAttribute(self.handle, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32)
        }
        .ok()?;
        (seen.right > seen.left && seen.bottom > seen.top).then_some(seen)
    }

    // DWM reports the visible edges. Windows sizes the whole frame, including
    // the transparent resize border. Measure that border at the destination DPI.
    fn fit_frame(&self, frame: tsuta_shell::Rect) {
        let Some(seen) = self.visible_frame() else { return };
        let mut outer = RECT::default();
        if unsafe { GetWindowRect(self.handle, &mut outer) }.is_err() {
            return;
        }
        let left = frame.left.saturating_add(outer.left - seen.left);
        let top = frame.top.saturating_add(outer.top - seen.top);
        let width = frame.right.saturating_sub(frame.left) + (outer.right - seen.right) + (seen.left - outer.left);
        let height = frame.bottom.saturating_sub(frame.top) + (outer.bottom - seen.bottom) + (seen.top - outer.top);
        unsafe {
            let _ = SetWindowPos(self.handle, None, left, top, width, height, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }

    fn reopen(&self, saved: TrellisWindow) {
        let frame = saved.frame;
        let placeable = (200..=100000).contains(&frame.right.saturating_sub(frame.left))
            && (200..=100000).contains(&frame.bottom.saturating_sub(frame.top))
            && !unsafe { MonitorFromRect(&frame.into(), MONITOR_DEFAULTTONULL) }.is_invalid();
        if placeable {
            let (x, y) = workspace_offset(&frame.into());
            place(
                self.handle,
                &Placement {
                    left: frame.left.saturating_sub(x),
                    top: frame.top.saturating_sub(y),
                    right: frame.right.saturating_sub(x),
                    bottom: frame.bottom.saturating_sub(y),
                    maximized: saved.maximized,
                },
            );
        }
        self.with(|state| restore(&mut state.app, saved.tabs, saved.active));
        self.come_back();
        self.first_show.set(Some(if saved.maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }));
        if saved.minimized {
            self.first_show.set(None);
            unsafe {
                let _ = ShowWindow(self.handle, SW_SHOWMINNOACTIVE);
                if saved.maximized {
                    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    if GetWindowPlacement(self.handle, &mut placement).is_ok() {
                        placement.flags |= WPF_RESTORETOMAXIMIZED;
                        placement.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
                        let _ = SetWindowPlacement(self.handle, &placement);
                    }
                }
            }
        } else {
            self.show();
            if placeable && !saved.maximized {
                self.fit_frame(frame);
            }
        }
    }
}

/// WINDOWPLACEMENT uses work-area coordinates. The wire uses screen pixels.
fn workspace_offset(frame: &RECT) -> (i32, i32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let monitor = MonitorFromRect(frame, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    (info.rcWork.left - info.rcMonitor.left, info.rcWork.top - info.rcMonitor.top)
}
