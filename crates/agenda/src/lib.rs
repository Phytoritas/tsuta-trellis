//! The calendars of Google and KakaoTalk beside the appointments of this PC.
//!
//! [Agenda] signs in through the browser of the user, keeps the events of the months that are shown and carries
//! every change to the service. All of that happens on a thread of its own. The program only sends wishes and
//! hears [News].

mod api;
mod browser;
mod clock;
mod google;
mod http;
mod kakao;
mod store;
mod sync;
mod worker;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use tsuta_index::Date;
use worker::Wish;

type Answer<T> = Result<T, Trouble>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Service {
    Google,
    Kakao,
}

impl Service {
    pub const ALL: [Service; 2] = [Service::Google, Service::Kakao];
}

/// What a service calls the program, from the page where its developer registered it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    /// The client ID of Google, or the REST API key of Kakao.
    pub id: String,
    /// Empty when the service asks for none.
    pub secret: String,
}

/// Where Kakao sends the browser back to. The developer enters exactly this address there.
pub const KAKAO_RETURN: &str = "http://localhost:47632/kakao";

/// One event. When it repeats, this is a single occurrence.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct EventId {
    pub service: Service,
    pub calendar: String,
    pub id: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Event {
    pub id: EventId,
    /// None when the service only tells that the time is taken, as Kakao does for events of other programs.
    pub title: Option<String>,
    pub memo: String,
    pub time: Time,
    /// Can be changed and removed from here.
    pub editable: bool,
    pub repeats: bool,
}

/// When something is, in the time zone of this PC.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Time {
    /// The first day and how many days it takes, at least one.
    Days { first: Date, count: u16 },
    /// The minutes since midnight at which it begins, and how many minutes it takes. It may go on after midnight.
    Hours { date: Date, begin: u16, length: u32 },
}

/// An event as the user wrote it.
#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub memo: String,
    pub time: Time,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calendar {
    /// The usual one of an account is called "primary".
    pub id: String,
    pub name: String,
    /// Red, green and blue, as the service shows it.
    pub colour: Option<[u8; 3]>,
    /// New events can be put here.
    pub writable: bool,
    /// Its events are shown.
    pub shown: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    /// The browser is open and waits for the user.
    Asking,
    On {
        /// The address or name of the account, when the service tells it.
        account: String,
        calendars: Vec<Calendar>,
        /// Seconds since 1970 of the last answer.
        heard: Option<i64>,
    },
}

/// The state of one service.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// The program is registered there, so the user can sign in.
    pub has_keys: bool,
    pub status: Status,
    /// What went wrong last, until something works again.
    pub trouble: Option<Trouble>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Offline,
    /// The user closed the page or refused.
    Refused,
    /// The service does not know the program with these keys, or the return address is not registered.
    WrongKeys,
    /// The sign-in ended. The user has to connect again.
    SignedOut,
    /// The service does not let the program do this, for example because an API is not turned on there.
    NotAllowed,
    /// The event is gone or was changed elsewhere at the same time.
    Gone,
    /// Too many questions. The agenda asks again later by itself.
    Busy,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Account(Service, Account),
    /// All events of a service that are known now, in the order of time. They replace the ones before.
    Events(Service, Arc<[Event]>),
    /// The answer to [Agenda::add] with the same number.
    Added(u64, Result<EventId, Trouble>),
    /// The answer to [Agenda::change]. After a failure the events are told again as the service has them.
    Changed(EventId, Result<(), Trouble>),
    /// The answer to [Agenda::remove]. After a failure the events are told again as the service has them.
    Removed(EventId, Result<(), Trouble>),
}

pub type Sink = Arc<dyn Fn(News) + Send + Sync>;

// Neither a diagnostic nor a failed assertion should reveal a person's appointments or account.
macro_rules! private {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    )*};
}
private!(EventId, Event, Draft, Time, Calendar, Status);

/// Dropping it ends its thread and keeps the sign-in for the next start.
pub struct Agenda {
    send: mpsc::Sender<Wish>,
    stop: Arc<AtomicBool>,
}

impl Drop for Agenda {
    fn drop(&mut self) {
        // WinHTTP can be waiting on the network. The window must not wait for it.
        self.stop.store(true, Ordering::Release);
    }
}

impl Agenda {
    /// Reads what is kept in the folder and tells it at once, also without a network. Then it asks the services.
    pub fn start(folder: PathBuf, sink: Sink) -> Agenda {
        worker::start(folder, sink, http::Options::default())
    }

    /// None forgets them, together with the sign-in.
    pub fn set_keys(&self, service: Service, keys: Option<Keys>) {
        let _ = self.send.send(Wish::Keys(service, keys));
    }

    /// Opens the browser. A second call while it waits opens the page again.
    pub fn connect(&self, service: Service) {
        let _ = self.send.send(Wish::Connect(service));
    }

    /// Stops waiting for the browser.
    pub fn cancel(&self, service: Service) {
        let _ = self.send.send(Wish::Cancel(service));
    }

    /// Takes the permission back at the service and forgets the account and its events here.
    pub fn disconnect(&self, service: Service) {
        let _ = self.send.send(Wish::Disconnect(service));
    }

    pub fn show_calendar(&self, service: Service, calendar: String, shown: bool) {
        let _ = self.send.send(Wish::Show(service, calendar, shown));
    }

    /// Somebody looks at the appointments now, or no longer. While somebody does, news come sooner.
    pub fn attend(&self, near: bool) {
        let _ = self.send.send(Wish::Attend(near));
    }

    /// Asks the services now.
    pub fn refresh(&self) {
        let _ = self.send.send(Wish::Refresh);
    }

    /// The events of this month are needed too.
    pub fn show_month(&self, date: Date) {
        let _ = self.send.send(Wish::Month(date));
    }

    /// The number comes back in [News::Added].
    pub fn add(&self, number: u64, service: Service, calendar: String, draft: Draft) {
        let _ = self.send.send(Wish::Add(number, service, calendar, draft));
    }

    /// Changes a single occurrence when the event repeats.
    pub fn change(&self, id: EventId, draft: Draft) {
        let _ = self.send.send(Wish::Change(id, draft));
    }

    /// Removes a single occurrence when the event repeats.
    pub fn remove(&self, id: EventId) {
        let _ = self.send.send(Wish::Remove(id));
    }
}
