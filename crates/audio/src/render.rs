//! The render thread. It holds the device only while something sounds.

use crate::{
    desk::{Desk, Wake},
    mixer::Mixer,
};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

/// Why no device could be opened.
pub enum Refusal {
    /// There is none. A new one announces itself.
    Nothing,
    /// It is taken or broken. Nobody tells when that ends.
    Busy,
}

/// What ended a wait.
pub enum Woken {
    /// The device takes more sound.
    Room,
    /// Somebody changed the plan.
    Called,
    /// The device is gone, or another one is the default now.
    Lost,
}

/// A place where the sound goes.
pub trait Output {
    /// Opens the default device and returns its rate.
    fn open(&mut self) -> Result<u32, Refusal>;
    /// Plays what is left and lets go of the device, but goes on watching for others.
    fn close(&mut self);
    /// Ends the watch as well.
    fn rest(&mut self);
    fn wait(&mut self, wake: &Wake) -> Woken;
    /// Waits without an open device.
    fn pause(&mut self, wake: &Wake, time: Option<Duration>);
    /// Hands the free part of the device's buffer and its channels to the mixer.
    fn fill(&mut self, mix: &mut dyn FnMut(&mut [f32], usize)) -> Result<(), ()>;
}

pub fn run(desk: Arc<Desk>, mut output: impl Output) {
    let mut mixer = Mixer::new(desk.clone());
    let mut open = false;
    // Refusals in a row, and whether the open device has taken any sound.
    let mut refused = 0;
    let mut proven = false;
    loop {
        let active = mixer.active();
        if desk.quit.load(Ordering::Acquire) && !(active && open) {
            break;
        }
        let nap = desk.nap_left();
        if nap == Some(Duration::ZERO) && !active && !desk.slept.swap(true, Ordering::AcqRel) {
            desk.call_loader();
        }
        let nap = nap.filter(|left| !left.is_zero());

        let absent = desk.absent.load(Ordering::Acquire);
        if !active && !(absent && desk.sounding.load(Ordering::Acquire)) {
            if open {
                output.close();
                open = false;
            }
            output.rest();
            desk.absent.store(false, Ordering::Release);
            output.pause(&desk.wake, nap);
            continue;
        }
        if !open {
            match output.open() {
                Ok(rate) => {
                    mixer.start(rate);
                    (open, proven) = (true, false);
                    if desk.absent.swap(false, Ordering::AcqRel) {
                        desk.device_news.store(true, Ordering::Release);
                        desk.call_loader();
                    }
                }
                Err(refusal) => {
                    refused += 1;
                    let retry = match refusal {
                        Refusal::Nothing => None,
                        Refusal::Busy => Some(Duration::from_secs(1 << refused.min(5))),
                    };
                    if !desk.absent.swap(true, Ordering::AcqRel) {
                        desk.device_news.store(true, Ordering::Release);
                    }
                    mixer.clear();
                    desk.call_loader();
                    let time = [retry, nap].into_iter().flatten().min();
                    output.pause(&desk.wake, time);
                }
            }
            continue;
        }
        let lost = match output.wait(&desk.wake) {
            Woken::Room => {
                let mut mix =
                    |out: &mut [f32], channels: usize| mixer.render(out, channels, desk.now());
                let filled = output.fill(&mut mix).is_ok();
                if filled {
                    (proven, refused) = (true, 0);
                }
                !filled
            }
            Woken::Called => false,
            Woken::Lost => true,
        };
        if lost {
            output.close();
            open = false;
            if !proven {
                refused += 1;
                output.pause(
                    &desk.wake,
                    Some(Duration::from_millis(100 << refused.min(8))),
                );
            }
        }
    }
    if open {
        output.close();
    }
    output.rest();
}
