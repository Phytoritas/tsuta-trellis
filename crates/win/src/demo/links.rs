//! Every transition here is local to the capture, including pairing.
use tsuta_shell::system::links::*;

pub(super) fn demo_link(s: &mut Links, wish: Wish) {
    s.problem = None;
    match wish {
        Wish::Open(false) | Wish::Discover(false) => {
            s.challenge = None;
            s.waiting = None;
            s.discovering = false;
            s.nearby.clear();
        }
        Wish::Open(true) => {}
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
