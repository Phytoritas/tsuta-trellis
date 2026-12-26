//! Each physical display owns a blocking lane. The connections thread only passes
//! wishes and remembers replies, including which display each reply came from.
mod ddc;
mod wmi;

use super::{Links, News, Problem, Target, Teller};
use crate::pump::Apartment;
use std::sync::mpsc::{Sender, channel};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct DisplayId {
    pub handle: isize,
    pub slot: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub id: DisplayId,
    pub percent: u8,
}

trait Panel {
    fn read(&mut self) -> Option<u8>;
    fn set(&mut self, percent: u8) -> Option<u8>;
}

#[derive(Clone, Copy)]
pub(super) struct Request {
    serial: u64,
    percent: Option<u8>,
}

pub(super) enum Report {
    Found(u64, Vec<Sender<Request>>),
    Answer(u64, usize, Request, Option<u8>),
}

struct Control {
    send: Sender<Request>,
    last: Request,
    value: Option<u8>,
    pending: bool,
}

struct Group {
    ticket: u64,
    name: String,
    handle: isize,
    controls: Option<Vec<Control>>,
    wanted: Option<u8>,
}

#[derive(Default)]
pub(super) struct Displays {
    groups: Vec<Group>,
    next: u64,
    awaiting_first: bool,
}

fn latest(first: Request, rest: impl Iterator<Item = Request>) -> Request {
    rest.last().unwrap_or(first)
}

fn lane(
    ticket: u64,
    index: usize,
    make: impl FnOnce() -> Box<dyn Panel> + Send + 'static,
    tell: Teller<News>,
) -> Option<Sender<Request>> {
    let (send, get) = channel();
    std::thread::Builder::new()
        .name("brightness".into())
        .spawn(move || {
            let _apartment = Apartment::many();
            let mut panel = make();
            while let Ok(first) = get.recv() {
                let request = latest(first, get.try_iter());
                let result = match request.percent {
                    Some(value) => panel.set(value),
                    None => panel.read(),
                };
                tell.tell(News::Brightness(Report::Answer(
                    ticket, index, request, result,
                )));
            }
        })
        .ok()?;
    Some(send)
}

fn discover(ticket: u64, handle: isize, name: String, tell: Teller<News>) -> bool {
    std::thread::Builder::new()
        .name("display controls".into())
        .spawn(move || {
            let mut lanes = vec![];
            if ddc::built_in(&name) {
                lanes.extend(lane(
                    ticket,
                    0,
                    move || Box::new(wmi::BuiltIn::new(name)),
                    tell.clone(),
                ));
            } else {
                for monitor in ddc::physical(handle) {
                    lanes.extend(lane(
                        ticket,
                        lanes.len(),
                        move || Box::new(monitor),
                        tell.clone(),
                    ));
                }
            }
            tell.tell(News::Brightness(Report::Found(ticket, lanes)));
        })
        .is_ok()
}

impl Control {
    fn ask(&mut self, percent: Option<u8>) {
        // Never let reopening overtake a pending write.
        if percent.is_none() && self.pending {
            return;
        }
        self.last = Request {
            serial: self.last.serial.wrapping_add(1),
            percent,
        };
        self.pending = self.send.send(self.last).is_ok();
        if !self.pending {
            self.last.percent = None;
            self.value = None;
        }
    }

    fn answer(&mut self, request: Request, value: Option<u8>) -> bool {
        if request.serial != self.last.serial {
            return false;
        }
        self.pending = false;
        let failed = request.percent.is_some() && value.is_none() && self.value.is_some();
        self.last.percent = None;
        if value.is_some() || request.percent.is_none() {
            self.value = value;
        }
        failed
    }
}

impl Displays {
    /// Reconcile handles on each visit. A handle may have been reused since the last one.
    pub fn open(&mut self, tell: &Teller<News>, state: &mut Links, wish: Option<u8>) {
        let mut screens = crate::monitors();
        self.awaiting_first |= wish.is_some();
        screens.sort_by_key(|m| (m.area.left, m.area.top));
        let mut previous = std::mem::take(&mut self.groups);
        for m in screens {
            if let Some(index) = previous
                .iter()
                .position(|g| g.name == m.name && g.handle == m.handle)
            {
                let mut group = previous.swap_remove(index);
                if let Some(controls) = &mut group.controls {
                    for control in controls {
                        control.ask(wish);
                    }
                    self.groups.push(group);
                    continue;
                }
                if wish.is_some() {
                    group.wanted = wish;
                }
                self.groups.push(group);
                continue;
            }
            self.next += 1;
            if discover(self.next, m.handle, m.name.clone(), tell.clone()) {
                self.groups.push(Group {
                    ticket: self.next,
                    name: m.name,
                    handle: m.handle,
                    controls: None,
                    wanted: wish,
                });
            }
        }
        self.snapshot(state);
    }

    pub fn set(&mut self, id: Option<DisplayId>, value: u8, state: &mut Links) {
        let mut sent = false;
        for group in &mut self.groups {
            if let Some(controls) = &mut group.controls {
                for (slot, control) in controls.iter_mut().enumerate() {
                    let here = DisplayId {
                        handle: group.handle,
                        slot,
                    };
                    if id.is_none_or(|id| id == here)
                        && (control.value.is_some() || control.pending)
                    {
                        control.ask(Some(value));
                        sent = true;
                    }
                }
            } else if id.is_none() {
                group.wanted = Some(value);
                sent = true;
            }
        }
        if !sent {
            state.problem = Some((Target::Brightness, Problem::Brightness));
        }
        self.snapshot(state);
    }

    pub fn heard(&mut self, report: Report, state: &mut Links) {
        match report {
            Report::Found(ticket, senders) => {
                let Some(group) = self.groups.iter_mut().find(|g| g.ticket == ticket) else {
                    return;
                };
                let mut controls = vec![];
                for send in senders {
                    let mut control = Control {
                        send,
                        last: Request {
                            serial: 0,
                            percent: None,
                        },
                        value: None,
                        pending: false,
                    };
                    control.ask(group.wanted);
                    controls.push(control);
                }
                if controls.is_empty() {
                    self.groups.retain(|g| g.ticket != ticket);
                } else {
                    group.controls = Some(controls);
                }
            }
            Report::Answer(ticket, slot, request, value) => {
                let Some(control) = self
                    .groups
                    .iter_mut()
                    .find(|g| g.ticket == ticket)
                    .and_then(|g| g.controls.as_mut())
                    .and_then(|all| all.get_mut(slot))
                else {
                    return;
                };
                if control.answer(request, value) {
                    state.problem = Some((Target::Brightness, Problem::Brightness));
                }
            }
        }
        self.snapshot(state);
    }

    fn snapshot(&mut self, state: &mut Links) {
        // An invalidated handle must be discovered anew on the next visit.
        self.groups.retain(|g| {
            g.controls
                .as_ref()
                .is_none_or(|controls| controls.iter().any(|c| c.pending || c.value.is_some()))
        });
        if self.awaiting_first && self.groups.is_empty() {
            state.problem = Some((Target::Brightness, Problem::Brightness));
            self.awaiting_first = false;
        }
        state.brightness.clear();
        for group in &self.groups {
            if let Some(controls) = &group.controls {
                for (slot, control) in controls.iter().enumerate() {
                    if let Some(value) = control.value {
                        self.awaiting_first = false;
                        state.brightness.push(Level {
                            id: DisplayId {
                                handle: group.handle,
                                slot,
                            },
                            percent: control.last.percent.unwrap_or(value),
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_missing_reply_does_not_hold_up_a_second_display() {
        let mut displays = Displays::default();
        let mut state = Links::default();
        let mut requests = vec![];
        for ticket in 1..=2 {
            let (send, get) = channel();
            displays.groups.push(Group {
                ticket,
                handle: ticket as isize,
                name: ticket.to_string(),
                wanted: None,
                controls: None,
            });
            displays.heard(Report::Found(ticket, vec![send]), &mut state);
            requests.push(get);
        }
        let read = requests[1].try_recv().unwrap();
        displays.heard(Report::Answer(2, 0, read, Some(35)), &mut state);
        assert_eq!(state.brightness.len(), 1);
        assert_eq!(state.brightness[0].id.handle, 2);
        displays.set(None, 74, &mut state);
        let set = requests[1].try_recv().unwrap();
        displays.heard(Report::Answer(2, 0, set, Some(74)), &mut state);
        assert_eq!(state.brightness[0].percent, 74);
        let slow = requests[0].try_recv().unwrap();
        displays.heard(Report::Answer(1, 0, slow, Some(80)), &mut state);
        assert_eq!(state.brightness.len(), 1);
        let last = requests[0].try_recv().unwrap();
        assert_eq!(last.percent, Some(74));
        displays.heard(Report::Answer(1, 0, last, None), &mut state);
        assert_eq!(state.brightness.len(), 1);
        assert_eq!(state.brightness[0].percent, 74);
    }

    #[test]
    fn a_drag_keeps_only_the_newest_wish_and_ignores_an_old_failure() {
        let (send, get) = channel();
        let mut c = Control {
            send,
            last: Request {
                serial: 0,
                percent: None,
            },
            value: Some(30),
            pending: false,
        };
        for value in 31..=90 {
            c.ask(Some(value));
        }
        c.ask(None);
        let first = get.recv().unwrap();
        let last = latest(first, get.try_iter());
        assert_eq!(last.percent, Some(90));
        assert!(!c.answer(first, None));
        assert_eq!(c.last.percent, Some(90));
        assert!(!c.answer(last, Some(90)));
        assert_eq!(c.value, Some(90));
        c.ask(Some(42));
        assert!(c.answer(c.last, None));
        assert_eq!(c.value, Some(90));
    }
}
