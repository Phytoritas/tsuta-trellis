//! Every transition here is local to the capture, including pairing.
use super::{State, either, tidy_monitors};
use tsuta_shell::system::links::*;

pub fn connections(state: &mut State, which: &str) {
    if which == "empty" {
        state.links = Links::default();
        state.network = Default::default();
        return;
    }
    tidy_monitors(state, if which == "mixed" { "mixed" } else { "three" }, (3840, 2160), 2.);
    let s = &mut state.links;
    s.airplane = Some(false);
    s.brightness = [54, 70, 56]
        .into_iter()
        .enumerate()
        .map(|(i, percent)| Level { id: DisplayId { handle: i as isize + 1, slot: 0 }, percent })
        .collect();
    s.hotspot =
        Some(Hotspot { on: matches!(which, "hotspot" | "crowded"), name: "Greenhouse 5G".into(), clients: 3, password: None });
    s.vpns = vec![
        Vpn { id: VpnId { name: either("연구실", "Lab").into(), ..Default::default() }, state: VpnState::Disconnected },
        Vpn { id: VpnId { name: either("도서관", "Library").into(), ..Default::default() }, state: VpnState::Disconnected },
    ];
    if which == "crowded" {
        let long = "식물생리학 연구실과 온실에서 함께 사용하는 무선 네트워크";
        s.vpns[0].id.name = long.into();
        s.vpns[0].state = VpnState::Connected;
        s.hotspot.as_mut().unwrap().name = long.into();
        s.paired[0].name = long.into();
        s.networks[0].name = long.into();
        for number in 1..=12 {
            let name = format!("{long} {number}");
            s.networks.push(Network {
                id: NetworkId { ssid: name.as_bytes().to_vec(), ..Default::default() },
                name,
                strength: 45,
                secure: true,
                ..Default::default()
            });
        }
    }
}

pub(super) fn demo_link(s: &mut Links, radios: &mut Option<(Option<bool>, Option<bool>)>, wish: Wish) {
    s.problem = None;
    match wish {
        Wish::Open(false) | Wish::Discover(false) => {
            if let Some(spot) = &mut s.hotspot {
                spot.password = None;
            }
            s.challenge = None;
            s.waiting = None;
            s.discovering = false;
            s.nearby.clear();
        }
        Wish::Open(true) => {}
        Wish::Settings(_) | Wish::Clients => {}
        Wish::Brightness(id, value) => {
            for level in &mut s.brightness {
                if id.is_none_or(|id| id == level.id) {
                    level.percent = value.min(100);
                }
            }
        }
        Wish::Airplane(on) => {
            s.airplane = Some(on);
            if on {
                radios.get_or_insert((s.wifi, s.bluetooth));
                s.wifi = s.wifi.map(|_| false);
                s.bluetooth = s.bluetooth.map(|_| false);
            } else if let Some(original) = radios.take() {
                (s.wifi, s.bluetooth) = original;
            }
        }
        Wish::Hotspot(on) => {
            if let Some(spot) = &mut s.hotspot {
                spot.on = on;
                spot.clients = 0;
                spot.password = None;
            }
        }
        Wish::Reveal(show) => {
            if let Some(spot) = &mut s.hotspot {
                spot.password = (show && spot.on).then(|| "Example-4321".into());
            }
        }
        Wish::Vpn(id, on) => {
            if let Some(vpn) = s.vpns.iter_mut().find(|v| v.id == id) {
                vpn.state = if on { VpnState::Connected } else { VpnState::Disconnected };
            }
        }
        Wish::Wifi(on) => s.wifi = Some(on),
        Wish::Bluetooth(on) => s.bluetooth = Some(on),
        Wish::Connect(id, auto, key) => {
            if s.networks.iter().any(|n| n.id == id && n.secure && !n.saved) && key.len() < 8 {
                s.problem = Some((Target::Network(id), Problem::Password));
                return;
            }
            for n in &mut s.networks {
                n.connected = n.id == id;
                if n.connected {
                    n.saved = true;
                    n.auto = auto;
                }
            }
        }
        Wish::Disconnect(ref id) | Wish::Forget(ref id) | Wish::Auto(ref id, _) => {
            if let Some(n) = s.networks.iter_mut().find(|n| &n.id == id) {
                match wish {
                    Wish::Auto(_, on) => n.auto = on,
                    Wish::Forget(_) => {
                        n.saved = false;
                        n.auto = false;
                        n.connected = false;
                    }
                    _ => n.connected = false,
                }
            }
        }
        Wish::Discover(true) => {
            s.discovering = true;
            s.nearby = vec![Device { id: "cloud".into(), name: "Cloud 86".into(), kind: Kind::Keyboard, ..Default::default() }];
        }
        Wish::Audio(id, on) => {
            if let Some(d) = s.paired.iter_mut().find(|d| d.id == id) {
                d.connected = on;
            }
        }
        Wish::Pair(id) => {
            s.waiting = Some(Target::Device(id));
            s.challenge = Some(Challenge::Compare("381 724".into()));
        }
        Wish::Respond(id, response) => {
            if response.is_some()
                && let Some(index) = s.nearby.iter().position(|d| d.id == id)
            {
                s.paired.push(s.nearby.remove(index));
            }
            s.challenge = None;
            s.waiting = None;
        }
        Wish::Unpair(id) => s.paired.retain(|d| d.id != id),
        Wish::Timeout(t) => {
            s.waiting = None;
            s.challenge = None;
            s.problem = Some((t, Problem::TimedOut));
        }
    }
    s.networks.sort_by_key(|n| (!n.connected, !n.saved, std::cmp::Reverse(n.strength)));
    s.paired.sort_by_key(|d| !d.connected);
}
