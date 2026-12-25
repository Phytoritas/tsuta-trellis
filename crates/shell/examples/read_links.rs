//! Read-only check of the same service as the flyout. No window, no pairing,
//! names, identifiers, credentials, profile changes or radio changes.
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use tsuta_shell::{
    Event, Service, Shell,
    system::links::{Kind, Wish},
};

fn main() {
    let (tx, rx) = mpsc::channel();
    let mut shell = Shell::new(
        &std::env::temp_dir(),
        Default::default(),
        Arc::new(move |e| {
            if let Event::Links(links) = e {
                let _ = tx.send(links);
            }
        }),
    );
    shell.start(Service::Network);
    shell.link(Wish::Open(true));
    let end = Instant::now() + Duration::from_secs(6);
    let mut latest = None;
    while let Ok(links) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        latest = Some(links);
    }
    shell.link(Wish::Open(false));
    shell.stop(Service::Network);
    let Some(s) = latest else {
        println!("No snapshot");
        return;
    };
    println!(
        "Wi-Fi {:?}, location required {}, visible {}, saved {}, connected {}",
        s.wifi,
        s.location,
        s.networks.len(),
        s.networks.iter().filter(|n| n.saved).count(),
        s.networks.iter().filter(|n| n.connected).count()
    );
    println!(
        "Bluetooth {:?}, paired {}, connected {}, audio {}, battery known {}",
        s.bluetooth,
        s.paired.len(),
        s.paired.iter().filter(|d| d.connected).count(),
        s.paired.iter().filter(|d| d.kind == Kind::Audio).count(),
        s.paired.iter().filter(|d| d.battery.is_some()).count()
    );
}
