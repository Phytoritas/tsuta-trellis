//! Keep potentially long VPN and hotspot operations away from the radios,
//! Bluetooth prompts and sliders. Listen only for the lifetime of the pane.
use super::*;
use windows::Networking::{
    Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler},
    NetworkOperators::{
        NetworkOperatorTetheringManager as Manager, TetheringCapability,
        TetheringOperationStatus as Status, TetheringOperationalState as Power,
    },
};

#[derive(Clone, PartialEq, Eq)]
pub struct Hotspot {
    pub on: bool,
    pub name: String,
    pub clients: u32,
    pub password: Option<String>,
}

fn manager() -> Option<Manager> {
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    if Manager::GetTetheringCapabilityFromConnectionProfile(&profile).ok()?
        != TetheringCapability::Enabled
    {
        return None;
    }
    Manager::CreateFromConnectionProfile(&profile).ok()
}

fn hotspot() -> Option<Hotspot> {
    let manager = manager()?;
    let on = match manager.TetheringOperationalState().ok()? {
        Power::On => true,
        Power::Off => false,
        _ => return None,
    };
    let settings = manager.GetCurrentAccessPointConfiguration().ok()?;
    Some(Hotspot {
        on,
        name: settings.Ssid().ok()?.to_string_lossy(),
        clients: manager.ClientCount().unwrap_or_default(),
        password: None,
    })
}

fn switch(on: bool) -> Result<(), Problem> {
    let manager = manager().ok_or(Problem::Hotspot)?;
    let operation = if on {
        manager.StartTetheringAsync()
    } else {
        manager.StopTetheringAsync()
    };
    if operation
        .and_then(|a| a.join())
        .and_then(|result| result.Status())
        .ok()
        == Some(Status::Success)
    {
        Ok(())
    } else {
        Err(Problem::Hotspot)
    }
}

fn password(name: &str) -> Option<String> {
    let manager = manager()?;
    let settings = manager.GetCurrentAccessPointConfiguration().ok()?;
    if manager.TetheringOperationalState().ok()? != Power::On
        || settings.Ssid().ok()?.to_string_lossy() != name
    {
        return None;
    }
    Some(settings.Passphrase().ok()?.to_string_lossy())
}

enum Task {
    Visit(u64, bool),
    Network,
    Wish(u64, Wish),
    Show(u64, String),
}

pub(super) enum Answer {
    List(u64, Vec<Vpn>, Option<Hotspot>),
    Clients(u64, Option<Hotspot>),
    Finished(u64, Target, Option<Problem>),
    Password(u64, String, Option<String>),
}

struct Work {
    visit: u64,
    open: bool,
    token: Option<i64>,
    callback: Teller<Task>,
    parent: Teller<News>,
}
impl Work {
    fn stop(&mut self) {
        if let Some(token) = self.token.take() {
            let _ = NetworkInformation::RemoveNetworkStatusChanged(token);
        }
    }
    fn send(&self, answer: Answer) {
        self.parent.tell(News::Sharing(answer));
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Reader for Work {
    type News = Task;
    const KIND: Woke = Woke::Network;
    fn pause(item: &Task) -> Duration {
        if matches!(item, Task::Network) {
            Duration::from_millis(180)
        } else {
            Duration::ZERO
        }
    }
    fn read(&mut self, tasks: Vec<Task>) {
        let mut refresh = false;
        for task in tasks {
            match task {
                Task::Visit(visit, open) => {
                    self.stop();
                    self.open = open;
                    self.visit = visit;
                    if open {
                        let tx = self.callback.clone();
                        self.token = NetworkInformation::NetworkStatusChanged(
                            &NetworkStatusChangedEventHandler::new(move |_| {
                                tx.tell(Task::Network);
                                Ok(())
                            }),
                        )
                        .ok();
                        refresh = true;
                    }
                }
                _ if !self.open => {}
                Task::Network => refresh = true,
                Task::Show(serial, name) => {
                    let secret = password(&name);
                    self.send(Answer::Password(serial, name, secret));
                }
                Task::Wish(_, Wish::Clients) => self.send(Answer::Clients(self.visit, hotspot())),
                Task::Wish(serial, wish) => {
                    let (target, result) = match wish {
                        Wish::Vpn(id, on) => {
                            let result = vpn::change(&id, on);
                            (Target::Vpn(id), result)
                        }
                        Wish::Hotspot(on) => (Target::Hotspot, switch(on)),
                        _ => continue,
                    };
                    self.send(Answer::Finished(serial, target, result.err()));
                    refresh = true;
                }
            }
        }
        if self.open && refresh {
            self.send(Answer::List(self.visit, vpn::list(), hotspot()));
        }
    }
}

#[derive(Default)]
pub(super) struct Sharing {
    runner: Option<Courier<Task>>,
    visit: u64,
    serial: u64,
    reveal: u64,
}
impl Sharing {
    pub fn visit(&mut self, open: bool, parent: &Teller<News>, s: &mut Links) {
        self.visit += 1;
        self.serial += 1;
        self.reveal += 1;
        if open && self.runner.is_none() {
            let parent = parent.clone();
            self.runner = Courier::start(
                "network sharing",
                move |callback| {
                    Ok(Work {
                        visit: 0,
                        open: false,
                        token: None,
                        callback,
                        parent,
                    })
                },
                Box::new(|_| {}),
            )
            .ok();
        }
        if let Some(runner) = &self.runner {
            runner.tell(Task::Visit(self.visit, open));
        }
        if !open {
            s.vpns.clear();
            s.hotspot = None;
            if matches!(s.waiting, Some(Target::Vpn(_) | Target::Hotspot)) {
                s.waiting = None;
            }
        }
    }
    pub fn act(&mut self, wish: Wish, s: &mut Links) {
        let Some(runner) = &self.runner else { return };
        let target = match &wish {
            Wish::Vpn(id, _) => Target::Vpn(id.clone()),
            Wish::Hotspot(_) => Target::Hotspot,
            Wish::Clients => return runner.tell(Task::Wish(self.serial, wish)),
            Wish::Reveal(show) => {
                self.reveal += 1;
                if matches!(s.problem, Some((Target::Hotspot, _))) {
                    s.problem = None;
                }
                if let Some(spot) = &mut s.hotspot {
                    spot.password = None;
                    if *show && spot.on {
                        runner.tell(Task::Show(self.reveal, spot.name.clone()));
                    }
                }
                return;
            }
            _ => return,
        };
        s.problem = None;
        s.waiting = Some(target);
        self.serial += 1;
        runner.tell(Task::Wish(self.serial, wish));
    }

    fn update(&mut self, s: &mut Links, mut new: Option<Hotspot>) {
        if let (Some(old), Some(next)) = (&mut s.hotspot, &mut new)
            && old.on
            && next.on
            && old.name == next.name
        {
            next.password = old.password.take();
        } else {
            self.reveal += 1;
        }
        s.hotspot = new;
    }
    pub fn heard(&mut self, answer: Answer, s: &mut Links) {
        match answer {
            Answer::List(visit, profiles, spot) if self.visit == visit => {
                s.vpns = profiles;
                self.update(s, spot);
            }
            Answer::Clients(visit, spot) if self.visit == visit => self.update(s, spot),
            Answer::Finished(serial, target, result)
                if self.serial == serial && s.waiting.as_ref() == Some(&target) =>
            {
                s.waiting = None;
                s.problem = result.map(|e| (target, e));
            }
            Answer::Password(serial, name, secret) if serial == self.reveal => {
                if let Some(spot) = &mut s.hotspot
                    && spot.on
                    && spot.name == name
                {
                    if secret.is_none() {
                        s.problem = Some((Target::Hotspot, Problem::Hotspot));
                    }
                    spot.password = secret;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timed_out_action_cannot_complete_its_retry() {
        let mut work = Sharing {
            serial: 2,
            ..Default::default()
        };
        let mut s = Links {
            waiting: Some(Target::Hotspot),
            ..Default::default()
        };
        work.heard(
            Answer::Finished(1, Target::Hotspot, Some(Problem::Hotspot)),
            &mut s,
        );
        assert!(s.waiting.is_some() && s.problem.is_none());
        work.heard(Answer::Finished(2, Target::Hotspot, None), &mut s);
        assert!(s.waiting.is_none() && s.problem.is_none());
    }

    #[test]
    fn a_password_never_follows_a_new_name_or_a_closed_panel() {
        let mut work = Sharing::default();
        let mut s = Links::default();
        let spot = |value: &str| {
            Some(Hotspot {
                name: value.into(),
                on: true,
                clients: 2,
                password: None,
            })
        };
        work.update(&mut s, spot("A"));
        let old = work.reveal;
        work.update(&mut s, spot("B"));
        work.heard(
            Answer::Password(old, "A".into(), Some("test".into())),
            &mut s,
        );
        assert!(s.hotspot.as_ref().unwrap().password.is_none());
        work.heard(
            Answer::Password(work.reveal, "B".into(), Some("example".into())),
            &mut s,
        );
        assert!(!format!("{s:?}").contains("example"));
        work.update(&mut s, None);
        work.update(&mut s, spot("B"));
        assert!(s.hotspot.unwrap().password.is_none());
    }
}
