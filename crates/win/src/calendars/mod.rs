//! Appointments on this PC and the current view of the connected calendars.
//! Only an occurrence has a row number. The other days of a long event refer to that same row.

mod changes;
#[cfg(test)]
mod tests;

use crate::notes::Plan;
use crate::state::State;
use crate::words::{self, either};
pub(crate) use changes::Delivery;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tsuta_agenda::{Account, Calendar, Event, EventId, Keys, Service, Status, Time};
use tsuta_index::{Date, Moment};
use tsuta_ui::{geometry::Color, theme::Desk};

/// The setting stores only where to write. None means this PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Google(String),
    Kakao(String),
}

impl Destination {
    pub fn new(service: Service, id: &str) -> Self {
        match service {
            Service::Google => Self::Google(id.into()),
            Service::Kakao => Self::Kakao(id.into()),
        }
    }

    pub fn parts(&self) -> (Service, &str) {
        match self {
            Self::Google(id) => (Service::Google, id),
            Self::Kakao(id) => (Service::Kakao, id),
        }
    }
}

/// A command goes straight from the fields to the engine. Neither key may appear in command diagnostics.
#[derive(Clone)]
pub struct Private<T>(pub T);

impl<T> std::fmt::Debug for Private<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Private")
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    TakingKeys(bool),
    KeyPasted(Private<String>),
    Register(Service, Private<Keys>),
    Forget(Service),
    Connect(Service),
    Cancel(Service),
    Disconnect(Service),
    Show(Service, String, bool),
    Refresh,
    Month(Date),
}

#[derive(Default)]
pub struct Calendars {
    accounts: [Account; 2],
    // Remote numbers descend from the top. Numbers of new appointments are kept on the first acknowledgement.
    issued: u64,
    entries: HashMap<u64, Entry>,
    pending: HashMap<u64, (Destination, Plan)>,
    sending: HashSet<EventId>,
    // Mutations are rare compared to counting and painting rows.
    shown: Vec<u64>,
}

struct Entry {
    plan: Plan,
    event: Event,
}

pub fn name(service: Service, calendar: &Calendar) -> &str {
    if service == Service::Kakao && calendar.id == "primary" && matches!(calendar.name.as_str(), "" | "KakaoTalk") {
        words::provider(service)
    } else {
        &calendar.name
    }
}

pub fn caption(service: Service, calendar: &Calendar) -> String {
    let title = name(service, calendar);
    let provider = words::provider(service);
    if title == provider { title.into() } else { format!("{provider} · {title}") }
}

pub fn colour(desk: &Desk, colour: Option<[u8; 3]>) -> Color {
    let Some([r, g, b]) = colour else { return desk.accent };
    Color::rgb(u32::from_be_bytes([0, r, g, b])).mix(desk.ink, if desk.theme.dark { 0.26 } else { 0.2 })
}

impl Calendars {
    pub fn account(&self, service: Service) -> &Account {
        &self.accounts[service as usize]
    }

    pub fn list(&self, service: Service) -> &[Calendar] {
        match &self.account(service).status {
            Status::On { calendars, .. } => calendars,
            _ => &[],
        }
    }

    pub fn connected(&self) -> bool {
        self.accounts.iter().any(|a| matches!(a.status, Status::On { .. }))
    }

    pub fn choices(&self) -> impl Iterator<Item = (Service, &Calendar)> {
        Service::ALL
            .into_iter()
            .flat_map(|service| self.list(service).iter().filter(|c| c.writable && c.shown).map(move |c| (service, c)))
    }

    pub fn selected(&self, choice: &Destination) -> Option<(Service, &Calendar)> {
        self.choices().find(|(s, c)| (*s, c.id.as_str()) == choice.parts())
    }

    pub(crate) fn events_of(&self, service: Service) -> Vec<Event> {
        self.entries.values().filter(|e| e.event.id.service == service).map(|e| e.event.clone()).collect()
    }

    fn row(&self, id: u64) -> Option<&Plan> {
        self.entries.get(&id).map(|e| &e.plan).or_else(|| self.pending.get(&id).map(|(_, p)| p))
    }

    fn order(&mut self) {
        let mut shown: Vec<_> = self
            .entries
            .keys()
            .copied()
            .filter(|&id| self.owner(id).is_some_and(|(_, c)| c.shown))
            .chain(self.pending.keys().copied())
            .collect();
        shown.sort_unstable_by_key(|&id| self.row(id).map(|p| (p.date, p.begin, id)));
        self.shown = shown;
    }

    pub fn event(&self, id: u64) -> Option<&Event> {
        self.entries.get(&id).map(|entry| &entry.event)
    }

    pub fn is_waiting(&self, id: u64) -> bool {
        self.pending.contains_key(&id) || self.event(id).is_some_and(|event| self.sending.contains(&event.id))
    }

    pub fn editable(&self, id: u64) -> bool {
        !self.is_waiting(id) && self.event(id).is_none_or(|event| event.editable && event.title.is_some())
    }

    pub fn owner(&self, id: u64) -> Option<(Service, &Calendar)> {
        let (service, calendar) = if let Some(event) = self.event(id) {
            (event.id.service, event.id.calendar.as_str())
        } else {
            self.pending.get(&id)?.0.parts()
        };
        Some((service, self.list(service).iter().find(|c| c.id == calendar)?))
    }

    pub fn label(&self, id: u64) -> String {
        self.owner(id).map_or_else(|| words::this_pc().into(), |(s, c)| caption(s, c))
    }

    pub fn mark(&self, id: u64, desk: &Desk) -> Color {
        self.owner(id).map_or(desk.ink_faint, |(_, c)| colour(desk, c.colour))
    }

    pub fn explanation(&self, id: u64) -> Option<&'static str> {
        if self.is_waiting(id) {
            return Some(either("캘린더에 저장하고 있어요", "Saving to the calendar…"));
        }
        let event = self.event(id)?;
        if event.title.is_none() && event.id.service == Service::Kakao {
            Some(either("톡캘린더에서 시간만 알려 줘요", "KakaoTalk only shares the time"))
        } else if !self.editable(id) {
            Some(either("이 일정은 읽기만 할 수 있어요", "You have read-only access"))
        } else if event.repeats {
            Some(either("이날 일정만 바뀌거나 삭제돼요", "Only this occurrence will change or be removed"))
        } else {
            None
        }
    }

    pub fn time(&self, plan: &Plan) -> Time {
        self.event(plan.id).map_or_else(|| local_time(plan), |event| event.time)
    }

    pub fn last_day(&self, plan: &Plan) -> Date {
        match self.time(plan) {
            Time::Days { first, count } => first.plus(i64::from(count.saturating_sub(1))),
            Time::Hours { date, begin, length } => date.plus((i64::from(begin) + i64::from(length.max(1)) - 1) / 1440),
        }
    }

    pub fn includes(&self, plan: &Plan, date: Date) -> bool {
        plan.date == date || plan.date < date && self.last_day(plan) >= date
    }

    /// The end is exclusive, including an end right at midnight.
    pub fn in_progress(&self, plan: &Plan, now: Moment) -> bool {
        match self.time(plan) {
            Time::Days { first, count } => first < now.date && now.date.days() - first.days() < i64::from(count),
            Time::Hours { date, begin, length } => {
                let elapsed = (now.date.days() - date.days()) * 1440 + i64::from(now.minute) - i64::from(begin);
                elapsed > 0 && elapsed < i64::from(length)
            }
        }
    }

    // A day in search shows just the part between its two midnights.
    fn part(&self, plan: &Plan, date: Date) -> Plan {
        let mut part = Plan { date, ..plan.clone() };
        if let Time::Hours { date: start, begin, length } = self.time(plan) {
            let from = i64::from(begin) - (date.days() - start.days()) * 1440;
            part.begin = Some(from.max(0) as u16);
            part.length = ((from + i64::from(length)).min(1440) - from.max(0)).max(0) as u16;
        }
        part
    }
}

fn local_time(plan: &Plan) -> Time {
    match plan.begin {
        Some(begin) => Time::Hours { date: plan.date, begin, length: u32::from(plan.length) },
        None => Time::Days { first: plan.date, count: 1 },
    }
}

impl State {
    pub fn plan(&self, id: u64) -> Option<&Plan> {
        self.calendars.row(id).or_else(|| self.notes.plans.iter().find(|p| p.id == id))
    }

    pub fn plans(&self) -> impl Iterator<Item = &Plan> {
        let mut local = self.notes.plans.iter().peekable();
        let book = &self.calendars;
        let mut remote = book.shown.iter().filter_map(|&id| book.row(id)).peekable();
        std::iter::from_fn(move || match (local.peek(), remote.peek()) {
            (Some(a), Some(b)) if (b.date, b.begin) < (a.date, a.begin) => remote.next(),
            (Some(_), _) => local.next(),
            _ => remote.next(),
        })
    }

    pub fn day_plans(&self, date: Date) -> Vec<Plan> {
        self.plans().filter(|p| self.calendars.includes(p, date)).map(|p| self.calendars.part(p, date)).collect()
    }

    pub fn destination_label(&self) -> String {
        self.destination().map_or_else(|| words::this_pc().into(), |(s, c)| caption(s, c))
    }

    pub fn destination(&self) -> Option<(Service, &Calendar)> {
        self.calendars.selected(self.settings.calendar.as_ref()?)
    }
}
