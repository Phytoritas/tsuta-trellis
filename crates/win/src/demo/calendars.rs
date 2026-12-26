//! Invented accounts for pictures and tests. No key is kept, and no command leaves the demo.

use super::{DAY, Reply, State, either, when};
use crate::calendars::{Action, Delivery, Destination};
use tsuta_agenda::{Account, Calendar, Draft, Event, EventId, News, Service, Status, Time, Trouble};
use tsuta_index::Moment;

fn list(service: Service) -> Vec<Calendar> {
    let calendar = |id: &str, name: &str, colour, writable: bool, shown: bool| Calendar {
        id: id.into(),
        name: name.into(),
        colour: Some(colour),
        writable,
        shown,
    };
    match service {
        Service::Google => vec![
            calendar("primary", either("내 일정", "Personal"), [59, 129, 206], true, true),
            calendar("glass", either("온실 연구팀", "Greenhouse team"), [54, 157, 114], true, true),
            calendar("days", either("공휴일", "Holidays"), [182, 111, 181], false, false),
        ],
        Service::Kakao => vec![
            calendar("primary", "KakaoTalk", [227, 168, 49], true, true),
            calendar("walk", either("주말 산책 모임", "Walking club"), [201, 111, 76], false, true),
        ],
    }
}

fn sample(service: Service) -> Status {
    let account = match service {
        Service::Google => "mina@example.com",
        Service::Kakao => either("김민아", "Mina Kim"),
    };
    let heard = Some(when::seconds(Moment { date: DAY, minute: 14 * 60 + 21 }));
    Status::On { account: account.into(), calendars: list(service), heard }
}

fn events(service: Service) -> Vec<Event> {
    let event = |calendar: &str, id: &str, title: Option<&str>, time, repeats| Event {
        id: EventId { service, calendar: calendar.into(), id: id.into() },
        title: title.map(str::to_owned),
        memo: if repeats { either("온실 앞에서 만나요", "Meet by the greenhouse").into() } else { String::new() },
        time,
        editable: title.is_some(),
        repeats,
    };
    let today = |begin, length| Time::Hours { date: DAY, begin, length };
    match service {
        Service::Google => vec![
            event("primary", "trip", Some(either("출장", "Field trip")), Time::Days { first: DAY.plus(-1), count: 3 }, false),
            event(
                "glass",
                "visit",
                Some(either(
                    "겨울철 온실의 야간 온도와 습도 기록을 함께 검토하는 연구팀 정기 회의",
                    "Weekly review of overnight temperature and humidity records in the winter greenhouse",
                )),
                today(870, 30),
                true,
            ),
            event("primary", "late", Some(either("야간 관측", "Night observations")), today(1410, 90), false),
        ],
        Service::Kakao => vec![
            event("walk", "busy", None, today(810, 30), false),
            event("primary", "call", Some(either("산책 코스 정하기", "Plan the walk")), today(1010, 35), false),
        ],
    }
}

/// The account states accepted by capture_win with with=...
pub fn calendars(state: &mut State, which: &str) {
    let mut reply = Reply::default();
    state.now.minute = 864;
    for s in Service::ALL {
        let mut account = Account { has_keys: true, status: sample(s), trouble: None };
        match which {
            "ready" => account.status = Status::Off,
            "asking" => account.status = if s == Service::Google { Status::Asking } else { Status::Off },
            "trouble" => {
                if s == Service::Google {
                    account.trouble = Some(Trouble::Offline);
                } else {
                    account.status = Status::Off;
                    account.trouble = Some(Trouble::SignedOut);
                }
            }
            "busy-day" | "empty-day" | "connected" => {}
            _ => return,
        }
        state.calendar_news(News::Account(s, account), &mut reply);
        if which != "empty-day" {
            state.calendar_news(News::Events(s, events(s).into()), &mut reply);
        }
    }
    if which == "empty-day" {
        state.notes.plans.retain(|p| p.date != DAY);
    }
    state.settings.calendar = Some(Destination::Google("glass".into()));
}

pub(super) fn action(state: &mut State, action: Action, reply: &mut Reply) {
    let s = match &action {
        Action::Register(s, _)
        | Action::Forget(s)
        | Action::Connect(s)
        | Action::Cancel(s)
        | Action::Disconnect(s)
        | Action::Show(s, ..) => *s,
        _ => return,
    };
    let mut account = state.calendars.account(s).clone();
    account.trouble = None;
    match action {
        Action::Register(_, _) => account.has_keys = true,
        Action::Forget(_) => account = Account::default(),
        Action::Connect(_) if account.status == Status::Asking => account.status = sample(s),
        Action::Connect(_) => account.status = Status::Asking,
        Action::Cancel(_) | Action::Disconnect(_) => account.status = Status::Off,
        Action::Show(_, ref id, shown) => {
            if let Status::On { calendars, .. } = &mut account.status
                && let Some(calendar) = calendars.iter_mut().find(|c| &c.id == id)
            {
                calendar.shown = shown;
            }
        }
        _ => {}
    }
    let connected = matches!(action, Action::Connect(_)) && matches!(account.status, Status::On { .. });
    state.calendar_news(News::Account(s, account), reply);
    if connected {
        state.calendar_news(News::Events(s, events(s).into()), reply);
    }
}

pub(super) fn deliver(state: &mut State, delivery: Delivery, reply: &mut Reply) {
    let (key, change, answer) = match delivery {
        Delivery::Add(number, choice, draft) => {
            let (service, calendar) = choice.parts();
            let key = EventId { service, calendar: calendar.into(), id: format!("demo{number}") };
            (key.clone(), Some(draft), News::Added(number, Ok(key)))
        }
        Delivery::Change(key, draft) => (key.clone(), Some(draft), News::Changed(key, Ok(()))),
        Delivery::Remove(key) => (key.clone(), None, News::Removed(key, Ok(()))),
        Delivery::Handled => return,
    };
    let service = key.service;
    let mut list = state.calendars.events_of(service);
    let repeats = list.iter().any(|e| e.id == key && e.repeats);
    list.retain(|e| e.id != key);
    if let Some(Draft { title, memo, time }) = change {
        list.push(Event { id: key, title: Some(title), memo, time, editable: true, repeats });
    }
    state.calendar_news(News::Events(service, list.into()), reply);
    state.calendar_news(answer, reply);
}
