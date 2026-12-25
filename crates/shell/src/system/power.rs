//! Battery, plug, saving mode and whether the screen is on.

use crate::counts::Woke;
use crate::courier::{Courier, Reader, Teller};
use crate::pump::lock;
use crate::{Event, Sink, Trouble};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};
use windows::core::{GUID, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    /// Only known while the machine runs on it, and only after a while.
    pub left: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerState {
    /// None for a machine without one.
    pub battery: Option<Battery>,
    pub plugged: bool,
    pub saving: bool,
    /// Nobody can see anything while this is false.
    pub screen_on: bool,
}

pub(crate) enum News {
    Changed,
    Screen(bool),
}

pub struct Power {
    _courier: Courier<News>,
}

impl Power {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<Power> {
        let courier = Courier::start("power", |teller| Meter::new(sink, teller), trouble)?;
        Ok(Power { _courier: courier })
    }
}

/// Windows may still be calling while we leave, so it only gets a number and never a place in memory.
static LISTENING: Mutex<Option<HashMap<usize, Teller<News>>>> = Mutex::new(None);
static NEXT: AtomicUsize = AtomicUsize::new(1);

struct Meter {
    sink: Sink,
    number: usize,
    registered: Vec<HPOWERNOTIFY>,
    _about: Box<DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
    screen_on: bool,
    state: Option<PowerState>,
}

impl Meter {
    fn new(sink: Sink, teller: Teller<News>) -> Result<Meter> {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(&LISTENING)
            .get_or_insert_default()
            .insert(number, teller.clone());
        let about = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(called),
            Context: std::ptr::without_provenance_mut(number),
        });
        let recipient = HANDLE((&raw const *about).cast_mut().cast());
        let mut meter = Meter {
            sink,
            number,
            registered: Vec::new(),
            _about: about,
            screen_on: true,
            state: None,
        };
        for setting in [
            GUID_ACDC_POWER_SOURCE,
            GUID_BATTERY_PERCENTAGE_REMAINING,
            GUID_POWER_SAVING_STATUS,
            GUID_CONSOLE_DISPLAY_STATE,
        ] {
            let mut place = std::ptr::null_mut();
            let how = DEVICE_NOTIFY_CALLBACK;
            unsafe { PowerSettingRegisterNotification(&setting, how, recipient, &mut place) }
                .ok()?;
            meter.registered.push(HPOWERNOTIFY(place as _));
        }
        teller.tell(News::Changed);
        Ok(meter)
    }
}

impl Reader for Meter {
    type News = News;
    const KIND: Woke = Woke::Power;

    fn pause(_: &News) -> Duration {
        Duration::from_millis(50)
    }

    fn read(&mut self, news: Vec<News>) {
        for news in news {
            if let News::Screen(on) = news {
                self.screen_on = on;
            }
        }
        let mut status = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
            return;
        }
        let state = read(&status, self.screen_on);
        if self.state != Some(state) {
            self.state = Some(state);
            (self.sink)(Event::Power(state));
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        if let Some(listening) = lock(&LISTENING).as_mut() {
            listening.remove(&self.number);
        }
        for registered in &self.registered {
            let _ = unsafe { PowerSettingUnregisterNotification(*registered) };
        }
    }
}

unsafe extern "system" fn called(context: *const c_void, kind: u32, setting: *const c_void) -> u32 {
    if kind == PBT_POWERSETTINGCHANGE
        && let Some(setting) = unsafe { setting.cast::<POWERBROADCAST_SETTING>().as_ref() }
        && let Some(teller) = lock(&LISTENING)
            .as_ref()
            .and_then(|all| all.get(&context.addr()))
    {
        // The screen is off, on or only dimmed.
        let screen: GUID = GUID_CONSOLE_DISPLAY_STATE;
        teller.tell(match setting.PowerSetting == screen {
            true => News::Screen(setting.Data[0] != 0),
            false => News::Changed,
        });
    }
    0
}

fn read(status: &SYSTEM_POWER_STATUS, screen_on: bool) -> PowerState {
    const NONE: u8 = 128;
    const CHARGING: u8 = 8;
    const UNKNOWN: u8 = 255;
    let known = status.BatteryFlag != UNKNOWN && status.BatteryFlag & NONE == 0;
    let battery = (known && status.BatteryLifePercent <= 100).then(|| Battery {
        percent: status.BatteryLifePercent,
        charging: status.BatteryFlag & CHARGING != 0,
        left: (status.BatteryLifeTime != u32::MAX)
            .then(|| Duration::from_secs(status.BatteryLifeTime.into())),
    });
    PowerState {
        battery,
        plugged: status.ACLineStatus == 1,
        saving: status.SystemStatusFlag == 1,
        screen_on,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_without_a_battery_has_none() {
        let desk = SYSTEM_POWER_STATUS {
            ACLineStatus: 1,
            BatteryFlag: 128,
            BatteryLifePercent: 255,
            BatteryLifeTime: u32::MAX,
            ..Default::default()
        };
        assert_eq!(read(&desk, true).battery, None);
        assert!(read(&desk, true).plugged);
        let lap = SYSTEM_POWER_STATUS {
            BatteryFlag: 9,
            BatteryLifePercent: 73,
            ..desk
        };
        assert_eq!(
            read(&lap, false).battery,
            Some(Battery {
                percent: 73,
                charging: true,
                left: None
            })
        );
        assert!(!read(&lap, false).screen_on);
    }
}
