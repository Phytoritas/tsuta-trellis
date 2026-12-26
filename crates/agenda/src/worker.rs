//! A single thread owns both the saved file and every request. Nothing wakes it while signed out.
use crate::browser::Asking;
use crate::clock::{Window, now, today};
use crate::http::{Http, Options};
use crate::store::Saved;
use crate::{Account, Agenda, Draft, Event, EventId, Keys, News, Service, Sink, Status, Trouble, api, store, sync};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use tsuta_index::Date;
use windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime;

pub enum Wish {
    Keys(Service, Option<Keys>),
    Connect(Service),
    Cancel(Service),
    Disconnect(Service),
    Show(Service, String, bool),
    Attend(bool),
    Refresh,
    Month(Date),
    Add(u64, Service, String, Draft),
    Change(EventId, Draft),
    Remove(EventId),
}

pub fn start(folder: PathBuf, sink: Sink, options: Options) -> Agenda {
    let (send, receive) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let report = sink.clone();
    let started = std::thread::Builder::new().name("agenda".to_owned()).spawn(move || {
        let saved = store::read(&folder);
        let error = saved.as_ref().err().copied();
        let mut worker = Worker {
            folder,
            sink,
            saved: saved.unwrap_or_default(),
            state: Default::default(),
            near: false,
            requested: None,
            http: Http::new(options, done),
        };
        for service in Service::ALL {
            worker.state[service as usize].trouble = error;
            worker.publish(service, false, false);
        }
        worker.run(receive);
    });
    if started.is_err() {
        for service in Service::ALL {
            report(News::Account(service, Account { trouble: Some(Trouble::Other), ..Default::default() }));
        }
    }
    Agenda { send, stop }
}

#[derive(Default)]
struct State {
    asking: Option<Asking>,
    trouble: Option<Trouble>,
    sent: Option<Account>,
    shown: Arc<[Event]>,
    checked: Option<Instant>,
    details: Option<Instant>,
    manual: bool,
    failures: u32,
}

impl State {
    fn due(&self, near: bool) -> Duration {
        let Some(checked) = self.checked else { return Duration::ZERO };
        let normal = if near { 60 } else { 900 };
        let seconds = (normal << self.failures.min(6)).min(3600);
        Duration::from_secs(seconds).saturating_sub(checked.elapsed())
    }

    fn soon(&mut self) {
        self.checked = None;
    }
}

struct Worker {
    folder: PathBuf,
    sink: Sink,
    saved: [Saved; 2],
    state: [State; 2],
    near: bool,
    requested: Option<Date>,
    http: Http,
}

fn sleep_offset() -> i64 {
    // Unlike the wall clock this counter excludes sleep and hibernation.
    let mut ticks = 0;
    unsafe {
        let _ = QueryUnbiasedInterruptTime(&mut ticks);
    }
    now() - (ticks / 10_000_000) as i64
}

impl Worker {
    fn run(&mut self, receive: mpsc::Receiver<Wish>) {
        let mut offset = sleep_offset();
        while !self.http.stop.load(Ordering::Acquire) {
            match receive.try_recv() {
                Ok(wish) => {
                    self.act(wish);
                    continue;
                }
                Err(mpsc::TryRecvError::Disconnected) => break,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if self.state.iter().any(|s| s.asking.is_some()) {
                self.listen();
            }
            let current = sleep_offset();
            if current - offset > 2 {
                for state in &mut self.state {
                    state.soon();
                }
            }
            offset = current;
            // Asking for a second account must not pause the one that is already connected.
            let next = Service::ALL
                .into_iter()
                .filter(|s| self.saved[*s as usize].login.is_some())
                .map(|s| (self.state[s as usize].due(self.near), s))
                .min();
            if let Some((Duration::ZERO, service)) = next {
                self.read(service);
                continue;
            }
            let wait = if self.state.iter().any(|s| s.asking.is_some()) {
                Some(Duration::from_millis(80))
            } else {
                next.map(|(time, _)| time.min(Duration::from_secs(30)))
            };
            let wish = if let Some(wait) = wait {
                match receive.recv_timeout(wait) {
                    Ok(wish) => wish,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                }
            } else {
                let Ok(wish) = receive.recv() else { break };
                wish
            };
            self.act(wish);
        }
    }

    fn act(&mut self, wish: Wish) {
        match wish {
            Wish::Keys(service, keys) => {
                let index = service as usize;
                self.state[index].asking = None;
                self.state[index].trouble = None;
                if self.saved[index].keys != keys {
                    self.saved[index] = Saved { keys, login: None };
                }
                self.publish(service, true, false);
            }
            Wish::Connect(service) => self.connect(service),
            Wish::Cancel(service) => {
                if self.state[service as usize].asking.take().is_some() {
                    self.publish(service, false, false);
                }
            }
            Wish::Disconnect(service) => {
                let index = service as usize;
                self.state[index].asking = None;
                let mut previous = Saved { keys: self.saved[index].keys.clone(), login: self.saved[index].login.take() };
                self.state[index].trouble = None;
                self.publish(service, true, false);
                if let Err(error) = sync::revoke(&mut self.http, service, &mut previous)
                    && error != Trouble::SignedOut
                {
                    self.state[index].trouble = Some(error);
                    self.publish(service, false, false);
                }
            }
            Wish::Show(service, calendar, shown) => {
                let index = service as usize;
                if let Some(login) = self.saved[index].login.as_mut()
                    && let Some(book) = login.books.iter_mut().find(|b| b.calendar.id == calendar)
                    && book.calendar.shown != shown
                {
                    book.calendar.shown = shown;
                    if shown {
                        self.state[index].soon();
                    }
                    self.publish(service, true, false);
                }
            }
            Wish::Attend(near) => self.near = near,
            Wish::Refresh => {
                for state in &mut self.state {
                    state.soon();
                    state.manual = true;
                    state.details = None;
                }
            }
            Wish::Month(date) => {
                let today = today();
                if Window::months(today, self.requested) != Window::months(today, Some(date)) {
                    for state in &mut self.state {
                        state.soon();
                    }
                }
                self.requested = Some(date);
            }
            Wish::Add(number, service, calendar, draft) => {
                let result = sync::add(&mut self.http, &mut self.saved[service as usize], service, calendar, &draft);
                self.finish(service, result.as_ref().err().copied(), false);
                self.tell(News::Added(number, result));
            }
            Wish::Change(id, draft) => self.edit(id, Some(draft)),
            Wish::Remove(id) => self.edit(id, None),
        }
    }

    fn edit(&mut self, id: EventId, draft: Option<Draft>) {
        let service = id.service;
        let result = sync::edit(&mut self.http, &mut self.saved[service as usize], &id, draft.as_ref());
        self.finish(service, result.err(), result.is_err());
        self.tell(if draft.is_some() { News::Changed(id, result) } else { News::Removed(id, result) });
    }

    fn connect(&mut self, service: Service) {
        let index = service as usize;
        let state = &mut self.state[index];
        if self.saved[index].login.is_some() {
            return;
        }
        let mut start = || {
            let keys = self.saved[index].keys.as_ref().ok_or(Trouble::WrongKeys)?;
            if keys.id.is_empty() || (service == Service::Google && keys.secret.is_empty()) {
                return Err(Trouble::WrongKeys);
            }
            if state.asking.is_none() {
                state.asking = Some(Asking::new(service, keys)?);
            }
            state.asking.as_ref().ok_or(Trouble::Other)?.open(&self.http.options)
        };
        state.trouble = start().err();
        if state.trouble.is_some() {
            state.asking = None;
        }
        self.publish(service, false, false);
    }

    fn listen(&mut self) {
        for service in Service::ALL {
            let index = service as usize;
            let state = &mut self.state[index];
            let Some(result) = state.asking.as_mut().and_then(Asking::poll) else { continue };
            let Some(asking) = state.asking.take() else { continue };
            let saved = &mut self.saved[index];
            let Some(keys) = saved.keys.as_ref() else { continue };
            let result = result.and_then(|code| api::login(&mut self.http, service, keys, &asking, &code));
            state.trouble = result.as_ref().err().copied();
            saved.login = result.ok();
            state.soon();
            state.failures = 0;
            state.details = None;
            self.publish(service, true, false);
        }
    }

    fn read(&mut self, service: Service) {
        let index = service as usize;
        let windows = Window::months(today(), self.requested);
        let state = &mut self.state[index];
        let details = state.details.is_none_or(|t| t.elapsed() >= Duration::from_secs(900));
        let result = sync::read(&mut self.http, &mut self.saved[index], service, &windows, details);
        state.checked = Some(Instant::now());
        if result.is_ok() {
            state.failures = 0;
            if details {
                state.details = state.checked;
            }
        } else {
            state.failures = state.failures.saturating_add(1);
        }
        self.finish(service, result.err(), false);
        self.state[index].manual = false;
    }

    fn finish(&mut self, service: Service, error: Option<Trouble>, restore: bool) {
        let index = service as usize;
        self.state[index].trouble = error;
        if matches!(error, Some(Trouble::SignedOut | Trouble::WrongKeys)) {
            self.saved[index].login = None;
        }
        self.publish(service, true, restore);
    }

    fn tell(&self, news: News) {
        if !self.http.stop.load(Ordering::Acquire) {
            (self.sink)(news);
        }
    }

    fn publish(&mut self, service: Service, save: bool, restore: bool) {
        // A late network answer must not replace a newer instance's file after the window closed.
        if self.http.stop.load(Ordering::Acquire) {
            return;
        }
        let index = service as usize;
        let state = &mut self.state[index];
        if save && store::write(&self.folder, &self.saved).is_err() {
            state.trouble = Some(Trouble::Other);
        }
        let saved = &self.saved[index];
        let events = saved.login.as_ref().map(|l| l.events(service)).unwrap_or_default();
        let changed = events != state.shown.as_ref();
        let status = if state.asking.is_some() {
            Status::Asking
        } else if let Some(login) = &saved.login {
            Status::On {
                account: login.account.clone(),
                calendars: login.books.iter().map(|b| b.calendar.clone()).collect(),
                heard: login.heard,
            }
        } else {
            Status::Off
        };
        let account = Account { has_keys: saved.keys.is_some(), status, trouble: state.trouble };
        let mut previous = state.sent.clone();
        // A new timestamp alone is not a reason to wake a window.
        if !changed
            && !state.manual
            && let Some(last) = &mut previous
            && let (Status::On { heard: before, .. }, Status::On { heard, .. }) = (&mut last.status, &account.status)
            && before.is_some()
        {
            *before = *heard;
        }
        if previous.as_ref() != Some(&account) {
            state.sent = Some(account.clone());
            self.tell(News::Account(service, account));
        }
        if changed || restore {
            let items = Arc::<[Event]>::from(events);
            self.state[index].shown = items.clone();
            self.tell(News::Events(service, items));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_slows_when_closed_or_after_failures() {
        let mut state = State::default();
        assert!(state.due(true).is_zero());
        state.checked = Some(Instant::now());
        assert!((59..=60).contains(&state.due(true).as_secs()));
        assert!((899..=900).contains(&state.due(false).as_secs()));
        state.failures = 2;
        assert!((239..=240).contains(&state.due(true).as_secs()));
        state.soon();
        assert!(state.due(false).is_zero());
    }

    #[test]
    fn automatic_timestamps_are_silent_until_manually_requested() {
        let (send, receive) = mpsc::channel();
        let saved = Saved {
            keys: Some(Keys::default()),
            login: Some(store::Login {
                account: String::new(),
                books: Vec::new(),
                heard: Some(1),
                tokens: store::Tokens { access: String::new(), refresh: String::new(), until: 0 },
            }),
        };
        let mut worker = Worker {
            folder: PathBuf::new(),
            sink: Arc::new(move |news| {
                let _ = send.send(news);
            }),
            saved: [saved, Saved::default()],
            state: Default::default(),
            near: true,
            requested: None,
            http: Http::new(Options::default(), Arc::new(AtomicBool::new(false))),
        };
        worker.publish(Service::Google, false, false);
        assert!(matches!(receive.try_recv(), Ok(News::Account(..))));
        worker.saved[0].login.as_mut().unwrap().heard = Some(2);
        worker.publish(Service::Google, false, false);
        assert!(receive.try_recv().is_err());
        worker.act(Wish::Refresh);
        worker.publish(Service::Google, false, false);
        assert!(matches!(receive.try_recv(), Ok(News::Account(_, Account { status: Status::On { heard: Some(2), .. }, .. }))));
        assert!(receive.try_recv().is_err());
    }
}
