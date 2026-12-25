//! One worker owns the WLAN handle, radio subscriptions and device watchers.
//! Only explicit wishes change Windows. Neither secrets nor names go into Debug.
mod bluetooth;
mod wifi;
use crate::counts::Woke;
use crate::courier::{Courier, Reader, Teller};
use crate::{Event, Sink};
use std::{fmt, time::Duration};
use windows::core::GUID;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Links {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Network>,
    pub paired: Vec<Device>,
    pub nearby: Vec<Device>,
    pub discovering: bool,
    pub location: bool,
    pub problem: Option<(Target, Problem)>,
    pub waiting: Option<Target>,
    pub challenge: Option<Challenge>,
}

impl Links {
    pub fn connected(&self) -> bool {
        self.bluetooth == Some(true) && self.paired.iter().any(|d| d.connected)
    }
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct NetworkId {
    pub card: GUID,
    pub ssid: Vec<u8>,
    pub profile: String,
    pub auth: i32,
    pub cipher: i32,
}
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Network {
    pub id: NetworkId,
    pub name: String,
    pub connected: bool,
    pub saved: bool,
    pub auto: bool,
    pub strength: u32,
    pub band: &'static str,
    pub secure: bool,
    pub settings: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub connected: bool,
    pub battery: Option<u8>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Keyboard,
    Mouse,
    Phone,
    Computer,
    #[default]
    Other,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    Wifi,
    Bluetooth,
    Network(NetworkId),
    Device(String),
}

#[derive(Clone, PartialEq, Eq)]
pub enum Challenge {
    Compare(String),
    Display(String),
    Enter,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Denied,
    Password,
    Missing,
    TimedOut,
    Wifi(u32),
    System(u32),
    Audio,
    Pair,
    Save,
    Radio,
    Discovery,
    Unavailable,
}

#[derive(Clone)]
pub enum Wish {
    Open(bool),
    Wifi(bool),
    Bluetooth(bool),
    Connect(NetworkId, bool, String),
    Disconnect(NetworkId),
    Forget(NetworkId),
    Auto(NetworkId, bool),
    Discover(bool),
    Audio(String, bool),
    Pair(String),
    Respond(String, Option<String>),
    Unpair(String),
    Timeout(Target),
}

impl fmt::Debug for Wish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Link request")
    }
}
impl fmt::Debug for Links {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Links")
            .field("wifi", &self.wifi)
            .field("bluetooth", &self.bluetooth)
            .finish_non_exhaustive()
    }
}

pub(crate) struct Service(Courier<News>);
enum News {
    Wish(Wish),
    Wifi(wifi::Change),
    Bluetooth(bluetooth::Change),
}
impl Service {
    pub(crate) fn start(sink: Sink) -> std::io::Result<Self> {
        Courier::start(
            "connections",
            move |tell| {
                let wifi = wifi::Wifi::new(tell.clone());
                let bt = bluetooth::Bluetooth::new(tell.clone());
                tell.tell(News::Bluetooth(bluetooth::Change::Radios));
                Ok(Worker {
                    wifi,
                    bt,
                    sink,
                    open: false,
                    state: Links::default(),
                })
            },
            Box::new(|_| {}),
        )
        .map(Self)
    }
    pub(crate) fn send(&self, wish: Wish) {
        self.0.tell(News::Wish(wish));
    }
}

struct Worker {
    sink: Sink,
    open: bool,
    state: Links,
    wifi: Option<wifi::Wifi>,
    bt: bluetooth::Bluetooth,
}
impl Reader for Worker {
    type News = News;
    const KIND: Woke = Woke::Network;
    fn pause(item: &News) -> Duration {
        if matches!(item, News::Wish(_)) {
            Duration::ZERO
        } else {
            Duration::from_millis(50)
        }
    }
    fn read(&mut self, items: Vec<News>) {
        let before = self.state.clone();
        let mut refresh = false;
        let mut scan = false;
        let mut opening = false;
        let mut devices = false;
        for item in items {
            match item {
                News::Wish(Wish::Open(on)) => {
                    self.open = on;
                    opening = on;
                    devices = true;
                    refresh = on;
                    scan = on;
                    self.state.problem = None;
                    if !on {
                        self.bt.close(&mut self.state);
                        self.state.networks.clear();
                        self.state.location = false;
                    }
                }
                News::Wish(Wish::Timeout(target)) => {
                    if self.state.waiting.as_ref() == Some(&target) {
                        self.bt.cancel(&mut self.state);
                        self.state.waiting = None;
                        self.state.problem = Some((target, Problem::TimedOut));
                    }
                }
                // A second click can race the first progress snapshot.
                News::Wish(wish)
                    if self.state.waiting.is_some()
                        && !matches!(wish, Wish::Respond(..) | Wish::Discover(false)) => {}
                News::Wish(wish) if self.open => {
                    self.state.problem = None;
                    if matches!(
                        wish,
                        Wish::Connect(..)
                            | Wish::Disconnect(_)
                            | Wish::Forget(_)
                            | Wish::Auto(..)
                            | Wish::Wifi(_)
                    ) {
                        if let Some(w) = self.wifi.as_mut() {
                            scan |= matches!(wish, Wish::Wifi(true));
                            w.act(wish, &mut self.state);
                            refresh = true;
                        }
                    } else {
                        devices = true;
                        self.bt.act(wish, &mut self.state);
                    }
                }
                News::Wish(_) => {}
                News::Wifi(change) => {
                    if let Some(w) = self.wifi.as_mut() {
                        w.changed(change, &mut self.state);
                        refresh = true;
                    }
                }
                News::Bluetooth(change) => {
                    devices = true;
                    self.bt.changed(change, &mut self.state);
                }
            }
        }
        if refresh
            && self.open
            && let Some(w) = self.wifi.as_mut()
        {
            w.refresh(scan, &mut self.state);
        }
        if devices {
            self.bt.snapshot(&mut self.state);
        }
        if opening || self.state != before {
            (self.sink)(Event::Links(Box::new(self.state.clone())))
        }
    }
}
