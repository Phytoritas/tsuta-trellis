//! The connection to the network, and how strong the Wi-Fi is.

use crate::counts::Woke;
use crate::courier::{Courier, Reader, Teller};
use crate::{Event, Sink, Trouble};
use std::ffi::c_void;
use std::time::Duration;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::core::Result;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    Nothing,
    /// Only machines nearby.
    Local,
    /// A page to sign in stands before the internet.
    SignIn,
    Internet,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Cable,
    Wifi,
    Mobile,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkState {
    pub reach: Reach,
    pub way: Way,
    /// The name of the connection, for Wi-Fi the name of the network.
    pub name: String,
    /// From 0 to 5 bars, None for a cable.
    pub bars: Option<u8>,
    /// Every megabyte may cost money.
    pub metered: bool,
}

pub struct Network {
    _courier: Courier<()>,
    pub(crate) links: super::links::Service,
}

impl Network {
    pub(crate) fn start(
        sink: Sink,
        trouble: Trouble,
        home: &std::path::Path,
    ) -> std::io::Result<Network> {
        let links = super::links::Service::start(sink.clone(), home.join("radios.json"))?;
        let courier = Courier::start("network", |teller| Line::new(sink, teller), trouble)?;
        Ok(Network {
            _courier: courier,
            links,
        })
    }
}

struct Line {
    sink: Sink,
    token: i64,
    state: Option<NetworkState>,
    _signal: Option<Signal>,
}

impl Line {
    fn new(sink: Sink, teller: Teller<()>) -> Result<Line> {
        let own = teller.clone();
        let changed = NetworkStatusChangedEventHandler::new(move |_| {
            own.tell(());
            Ok(())
        });
        let token = NetworkInformation::NetworkStatusChanged(&changed)?;
        teller.tell(());
        Ok(Line {
            sink,
            token,
            state: None,
            _signal: Signal::new(teller),
        })
    }
}

impl Reader for Line {
    type News = ();
    const KIND: Woke = Woke::Network;

    /// A cable that is pulled out causes a whole series of news.
    fn pause(_: &()) -> Duration {
        Duration::from_millis(200)
    }

    fn read(&mut self, _: Vec<()>) {
        let state = now().unwrap_or_default();
        if self.state.as_ref() != Some(&state) {
            self.state = Some(state.clone());
            (self.sink)(Event::Network(state));
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.token);
    }
}

fn now() -> Result<NetworkState> {
    let profile = NetworkInformation::GetInternetConnectionProfile()?;
    let reach = match profile.GetNetworkConnectivityLevel()? {
        NetworkConnectivityLevel::InternetAccess => Reach::Internet,
        NetworkConnectivityLevel::ConstrainedInternetAccess => Reach::SignIn,
        NetworkConnectivityLevel::LocalAccess => Reach::Local,
        _ => Reach::Nothing,
    };
    let way = match (
        profile.IsWlanConnectionProfile()?,
        profile.IsWwanConnectionProfile()?,
    ) {
        (true, _) => Way::Wifi,
        (_, true) => Way::Mobile,
        _ => Way::Cable,
    };
    let bars = match way {
        Way::Cable => None,
        _ => profile.GetSignalBars().and_then(|bars| bars.Value()).ok(),
    };
    let cost = profile
        .GetConnectionCost()
        .and_then(|cost| cost.NetworkCostType());
    let metered =
        cost.is_ok_and(|cost| matches!(cost, NetworkCostType::Fixed | NetworkCostType::Variable));
    Ok(NetworkState {
        reach,
        way,
        name: profile.ProfileName()?.to_string_lossy(),
        bars,
        metered,
    })
}

/// Tells when the Wi-Fi gets stronger or weaker. There is none without a Wi-Fi card.
struct Signal {
    client: HANDLE,
    teller: *mut Teller<()>,
}

impl Signal {
    fn new(teller: Teller<()>) -> Option<Signal> {
        unsafe {
            let (mut version, mut client) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut version, &mut client) != 0 {
                return None;
            }
            let signal = Signal {
                client,
                teller: Box::into_raw(Box::new(teller)),
            };
            let mut cards = std::ptr::null_mut();
            let known = WlanEnumInterfaces(client, None, &mut cards) == 0 && !cards.is_null();
            let count = if known { (*cards).dwNumberOfItems } else { 0 };
            WlanFreeMemory(cards.cast());
            let context = Some(signal.teller.cast_const().cast::<c_void>());
            let source = WLAN_NOTIFICATION_SOURCE_MSM;
            let heard =
                WlanRegisterNotification(client, source, true, Some(called), context, None, None);
            (count > 0 && heard == 0).then_some(signal)
        }
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        unsafe {
            // Closing waits for a call that is still running, so nobody uses the teller afterwards.
            WlanCloseHandle(self.client, None);
            drop(Box::from_raw(self.teller));
        }
    }
}

unsafe extern "system" fn called(about: *mut L2_NOTIFICATION_DATA, teller: *mut c_void) {
    let (about, teller) = unsafe { (about.as_ref(), teller.cast::<Teller<()>>().as_ref()) };
    if let (Some(about), Some(teller)) = (about, teller)
        && about.NotificationCode == wlan_notification_msm_signal_quality_change.0 as u32
    {
        teller.tell(());
    }
}
