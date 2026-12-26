//! Split outgoing changes before the regular notes handler sees them. A new appointment stays
//! visible until its answer, and becomes a local appointment on failure or an early exit.

use super::*;
use crate::engine::Reply;
use crate::notes::Notes;
use crate::state::{Command, What};
use tsuta_agenda::{Draft, News};

pub(crate) enum Delivery {
    Add(u64, Destination, Draft),
    Change(EventId, Draft),
    Remove(EventId),
    Handled,
}

fn draft(plan: &Plan, old: Option<Time>) -> Draft {
    let time = match (old, plan.begin) {
        (Some(Time::Days { count, .. }), None) => Time::Days { first: plan.date, count },
        (Some(Time::Days { .. }), Some(begin)) => Time::Hours { date: plan.date, begin, length: 60 },
        (Some(Time::Hours { length, .. }), Some(begin)) => Time::Hours { date: plan.date, begin, length },
        _ => local_time(plan),
    };
    Draft { title: plan.title.clone(), memo: plan.memo.clone(), time }
}

fn wrong_step(service: Service, time: Time) -> bool {
    service == Service::Kakao && matches!(time, Time::Hours { begin, length, .. } if begin % 5 != 0 || length % 5 != 0)
}

impl State {
    /// None lets the ordinary handler keep a local appointment.
    pub(crate) fn delivery(&mut self, command: &Command, reply: &mut Reply) -> Option<Delivery> {
        let book = &mut self.calendars;
        match command {
            Command::AddAppointment { date, begin, length, title, .. } | Command::AddPlan { date, begin, length, title } => {
                let choice = self.settings.calendar.as_ref()?;
                if title.trim().is_empty() || begin.is_some_and(|minute| minute >= 1440) {
                    return Some(Delivery::Handled);
                }
                let Some((service, _)) = book.selected(choice) else {
                    reply.say(words::kept_here());
                    return None;
                };
                let memo = match command {
                    Command::AddAppointment { memo, .. } => memo.clone(),
                    _ => String::new(),
                };
                let mut plan = Plan { id: 0, date: *date, begin: *begin, length: *length, title: title.trim().to_owned(), memo };
                let draft = draft(&plan, None);
                if wrong_step(service, draft.time) {
                    reply.say(either(
                        "톡캘린더는 5분 단위라 이 PC에 저장했어요",
                        "KakaoTalk uses five-minute intervals. Saved on this PC.",
                    ));
                    return None;
                }
                let id = self.notes.number();
                plan.id = id;
                book.pending.insert(id, (choice.clone(), plan));
                book.order();
                reply.change(What::Notes);
                Some(Delivery::Add(id, choice.clone(), draft))
            }
            Command::RemovePlan(id) | Command::ChangePlan(Plan { id, .. }) => {
                if !book.editable(*id) {
                    return Some(Delivery::Handled);
                }
                let event = book.event(*id)?;
                let key = event.id.clone();
                let delivery = if let Command::ChangePlan(plan) = command {
                    let change = draft(plan, Some(event.time));
                    if wrong_step(key.service, change.time) {
                        reply.say(words::five_minutes());
                        return Some(Delivery::Handled);
                    }
                    Delivery::Change(key.clone(), change)
                } else {
                    Delivery::Remove(key.clone())
                };
                book.sending.insert(key);
                reply.change(What::Notes);
                Some(delivery)
            }
            _ => None,
        }
    }

    /// Only this path can turn a calendar event into a local note.
    pub(crate) fn calendar_news(&mut self, news: News, reply: &mut Reply) -> bool {
        let book = &mut self.calendars;
        match news {
            News::Account(service, account) => {
                if book.account(service) == &account {
                    return false;
                }
                let on = matches!(account.status, Status::On { .. });
                let before = matches!(book.account(service).status, Status::On { .. });
                let new_list = match &account.status {
                    Status::On { calendars, .. } => calendars.as_slice(),
                    _ => &[],
                };
                let changed = on != before || book.list(service) != new_list;
                if changed {
                    reply.change(What::Notes);
                }
                if !on {
                    book.entries.retain(|_, e| e.event.id.service != service);
                }
                book.accounts[service as usize] = account;
                if changed {
                    book.order();
                    // A replacement account can have a calendar with the same ID, notably “primary”.
                    if self.settings.calendar.as_ref().is_some_and(|d| d.parts().0 == service && book.selected(d).is_none()) {
                        self.settings.calendar = None;
                        reply.change(What::Settings);
                    }
                }
                reply.change(What::Calendars);
            }
            News::Events(service, events) => {
                if book.replace(service, &events) {
                    book.order();
                    reply.change(What::Notes);
                }
            }
            News::Added(id, result) => {
                let Some((_, plan)) = book.pending.remove(&id) else { return false };
                reply.change(What::Notes);
                match result {
                    Ok(key) => {
                        // The new snapshot arrives first. Keep selection on the row just written.
                        let number = book.entries.iter().find(|(_, entry)| entry.event.id == key).map(|(&n, _)| n);
                        if let Some(n) = number
                            && let Some(entry) = book.entries.remove(&n)
                        {
                            book.entries.insert(id, Entry { plan: Plan { id, ..entry.plan }, ..entry });
                        }
                        book.order();
                    }
                    Err(_) => {
                        book.order();
                        self.notes.plans.push(plan);
                        self.notes.plans.sort_by_key(|p| (p.date, p.begin));
                        reply.say(words::kept_here());
                        return true;
                    }
                }
            }
            News::Changed(key, result) | News::Removed(key, result) => {
                if book.sending.remove(&key) {
                    reply.change(What::Notes);
                }
                if let Err(problem) = result {
                    reply.say(words::calendar_trouble(problem));
                }
            }
        }
        false
    }

    pub(crate) fn unfinished(&self) -> Option<Notes> {
        if self.calendars.pending.is_empty() {
            return None;
        }
        let mut notes = self.notes.clone();
        notes.plans.extend(self.calendars.pending.values().map(|(_, p)| p.clone()));
        notes.plans.sort_by_key(|p| (p.date, p.begin));
        Some(notes)
    }
}

impl Calendars {
    fn replace(&mut self, service: Service, events: &[Event]) -> bool {
        if !matches!(self.account(service).status, Status::On { .. }) {
            return false;
        }
        let mut known: HashMap<_, _> =
            self.entries.iter().filter(|(_, e)| e.event.id.service == service).map(|(n, e)| (e.event.id.clone(), *n)).collect();
        let mut changed = false;
        for event in events {
            let id = known.remove(&event.id).unwrap_or_else(|| {
                self.issued += 1;
                u64::MAX - self.issued
            });
            if self.entries.get(&id).is_some_and(|e| &e.event == event) {
                continue;
            }
            let (date, begin, length) = match event.time {
                Time::Days { first, .. } => (first, None, 60),
                Time::Hours { date, begin, length } => (date, Some(begin), u16::try_from(length).unwrap_or(u16::MAX)),
            };
            let title = event.title.clone().unwrap_or_else(|| hidden_title(service).into());
            let plan = Plan { id, date, begin, length, title, memo: event.memo.clone() };
            self.entries.insert(id, Entry { plan, event: event.clone() });
            changed = true;
        }
        changed |= !known.is_empty();
        for id in known.values() {
            self.entries.remove(id);
        }
        changed
    }

    pub fn translate(&mut self) {
        for entry in self.entries.values_mut().filter(|e| e.event.title.is_none()) {
            entry.plan.title = hidden_title(entry.event.id.service).into();
        }
    }
}

fn hidden_title(service: Service) -> &'static str {
    match service {
        Service::Kakao => either("톡캘린더 일정", "KakaoTalk event"),
        Service::Google => either("일정", "Event"),
    }
}
