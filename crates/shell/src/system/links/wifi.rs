use super::*;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr::null_mut;
use windows::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, HANDLE},
    NetworkManagement::WiFi::*,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

pub(super) struct Wifi {
    handle: HANDLE,
    callback: Box<Teller<News>>,
}

pub(super) enum Change {
    Refresh,
    Finished(GUID, Vec<u8>, u32, bool),
}

// All lists returned by wlanapi have the same allocator.
struct Buffer<T>(*mut T);
impl<T> Drop for Buffer<T> {
    fn drop(&mut self) {
        unsafe { WlanFreeMemory(self.0.cast()) }
    }
}
impl<T> Buffer<T> {
    fn empty() -> Self {
        Self(null_mut())
    }
}

unsafe extern "system" fn heard(raw: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    let (Some(n), Some(tell)) = (unsafe { raw.as_ref() }, unsafe {
        context.cast::<Teller<News>>().as_ref()
    }) else {
        return;
    };
    let code = n.NotificationCode as i32;
    let change = if n.NotificationSource == WLAN_NOTIFICATION_SOURCE_ACM {
        // Windows may try several access points of one network. Only this one is the end, for good or bad.
        if code == wlan_notification_acm_connection_complete.0 {
            if n.dwDataSize
                < std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, strProfileXml) as u32
                || n.pData.is_null()
            {
                return;
            }
            // No profile XML escapes the callback. It can contain key material.
            let data = n.pData.cast::<WLAN_CONNECTION_NOTIFICATION_DATA>();
            unsafe {
                Change::Finished(
                    n.InterfaceGuid,
                    ssid(&(*data).dot11Ssid).to_vec(),
                    (*data).wlanReasonCode,
                    (*data).wlanConnectionMode == wlan_connection_mode_temporary_profile,
                )
            }
        } else {
            Change::Refresh
        }
    } else if n.NotificationSource == WLAN_NOTIFICATION_SOURCE_MSM
        && code == wlan_notification_msm_radio_state_change.0
    {
        Change::Refresh
    } else {
        return;
    };
    tell.tell(News::Wifi(change));
}
impl Drop for Wifi {
    fn drop(&mut self) {
        // The callback box outlives WlanCloseHandle, which waits for callbacks.
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}
type Done = Result<(), Problem>;
fn check(code: u32) -> Done {
    if code == 0 {
        Ok(())
    } else if code == ERROR_ACCESS_DENIED.0 {
        Err(Problem::Denied)
    } else {
        Err(Problem::System(code))
    }
}
fn reason(code: u32) -> Problem {
    match code {
        WLAN_REASON_CODE_KEY_MISMATCH
        | WLAN_REASON_CODE_MSMSEC_KEY_FORMAT
        | WLAN_REASON_CODE_MSMSEC_PROFILE_KEY_LENGTH => Problem::Password,
        WLAN_REASON_CODE_NETWORK_NOT_AVAILABLE => Problem::Missing,
        WLAN_REASON_CODE_ASSOCIATION_TIMEOUT | WLAN_REASON_CODE_SECURITY_TIMEOUT => {
            Problem::TimedOut
        }
        _ => Problem::Wifi(code),
    }
}
fn ssid(s: &DOT11_SSID) -> &[u8] {
    &s.ucSSID[..(s.uSSIDLength as usize).min(s.ucSSID.len())]
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn mode(auto: bool) -> &'static str {
    if auto { "auto" } else { "manual" }
}
fn profile(n: &Network, auto: bool, password: &str) -> Result<String, Problem> {
    let (auth, cipher) = match DOT11_AUTH_ALGORITHM(n.id.auth) {
        DOT11_AUTH_ALGO_80211_OPEN if !n.secure => ("open", "none"),
        DOT11_AUTH_ALGO_WPA_PSK => (
            "WPAPSK",
            if n.id.cipher == DOT11_CIPHER_ALGO_TKIP.0 {
                "TKIP"
            } else {
                "AES"
            },
        ),
        DOT11_AUTH_ALGO_RSNA_PSK => (
            "WPA2PSK",
            if n.id.cipher == DOT11_CIPHER_ALGO_TKIP.0 {
                "TKIP"
            } else {
                "AES"
            },
        ),
        DOT11_AUTH_ALGO_WPA3_SAE => ("WPA3SAE", "AES"),
        _ => return Err(Problem::Unavailable),
    };
    let key = if n.secure {
        let kind = if password.len() == 64
            && password.bytes().all(|b| b.is_ascii_hexdigit())
            && auth != "WPA3SAE"
        {
            "networkKey"
        } else if (8..=63).contains(&password.len())
            || (auth == "WPA3SAE" && (1..=63).contains(&password.len()))
        {
            "passPhrase"
        } else {
            return Err(Problem::Password);
        };
        format!(
            "<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            xml(password)
        )
    } else {
        String::new()
    };
    let hex: String = n.id.ssid.iter().map(|byte| format!("{byte:02X}")).collect();
    Ok(format!(
        r#"<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{}</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{}</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"#,
        xml(&n.name),
        mode(auto)
    ))
}
fn ordered(rows: &mut Vec<Network>) {
    rows.sort_by_key(|n| {
        (
            !n.connected,
            !n.saved,
            Reverse(n.strength),
            n.name.to_lowercase(),
        )
    });
    let mut seen = HashSet::new();
    rows.retain(|n| seen.insert(n.id.ssid.clone()));
}
fn band(khz: u32) -> &'static str {
    match khz {
        2_400_000..=2_500_000 => "2.4 GHz",
        4_900_000..5_925_000 => "5 GHz",
        5_925_000..=7_125_000 => "6 GHz",
        _ => "",
    }
}
impl Wifi {
    pub(super) fn new(tell: Teller<News>) -> Option<Self> {
        unsafe {
            let mut handle = HANDLE::default();
            check(WlanOpenHandle(2, None, &mut 0, &mut handle)).ok()?;
            let this = Self {
                handle,
                callback: Box::new(tell),
            };
            let context = std::ptr::from_ref(this.callback.as_ref()).cast();
            // On restricted installations MSM can itself need location
            // permission. Retain ACM and the ability to explain the denial.
            let register = |source| {
                WlanRegisterNotification(
                    handle,
                    source,
                    false,
                    Some(heard),
                    Some(context),
                    None,
                    None,
                )
            };
            if register(WLAN_NOTIFICATION_SOURCE_ACM | WLAN_NOTIFICATION_SOURCE_MSM) != 0 {
                register(WLAN_NOTIFICATION_SOURCE_ACM);
            }
            Some(this)
        }
    }
    fn cards(&self) -> Vec<GUID> {
        let mut data = Buffer::empty();
        unsafe {
            if WlanEnumInterfaces(self.handle, None, &mut data.0) != 0 || data.0.is_null() {
                return vec![];
            }
            let list = &*data.0;
            std::slice::from_raw_parts(list.InterfaceInfo.as_ptr(), list.dwNumberOfItems as usize)
                .iter()
                .map(|i| i.InterfaceGuid)
                .collect()
        }
    }
    fn radios(&self, card: &GUID) -> Result<Vec<WLAN_PHY_RADIO_STATE>, Problem> {
        let mut data = Buffer::empty();
        let mut len = 0;
        unsafe {
            check(WlanQueryInterface(
                self.handle,
                card,
                wlan_intf_opcode_radio_state,
                None,
                &mut len,
                &mut data.0,
                None,
            ))?;
            if data.0.is_null() || (len as usize) < size_of::<WLAN_RADIO_STATE>() {
                return Err(Problem::Radio);
            }
            let state = &*data.0.cast::<WLAN_RADIO_STATE>();
            Ok(state.PhyRadioState
                [..(state.dwNumberOfPhys as usize).min(state.PhyRadioState.len())]
                .to_vec())
        }
    }
    fn switch(&self, on: bool) -> Done {
        for card in self.cards() {
            for mut radio in self.radios(&card)? {
                radio.dot11SoftwareRadioState = if on {
                    dot11_radio_state_on
                } else {
                    dot11_radio_state_off
                };
                radio.dot11HardwareRadioState = dot11_radio_state_unknown;
                check(unsafe {
                    WlanSetInterface(
                        self.handle,
                        &card,
                        wlan_intf_opcode_radio_state,
                        size_of::<WLAN_PHY_RADIO_STATE>() as u32,
                        std::ptr::from_ref(&radio).cast(),
                        None,
                    )
                })?;
            }
        }
        Ok(())
    }
    fn bands(&self, card: &GUID) -> HashMap<Vec<u8>, (u32, &'static str)> {
        let mut result = HashMap::new();
        let mut data = Buffer::empty();
        unsafe {
            if WlanGetNetworkBssList(
                self.handle,
                card,
                None,
                dot11_BSS_type_any,
                false,
                None,
                &mut data.0,
            ) != 0
                || data.0.is_null()
            {
                return result;
            }
            let list = &*data.0;
            let mut current = Buffer::empty();
            let mut size = 0;
            let bssid = if WlanQueryInterface(
                self.handle,
                card,
                wlan_intf_opcode_current_connection,
                None,
                &mut size,
                &mut current.0,
                None,
            ) == 0
                && !current.0.is_null()
                && size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>()
            {
                Some(
                    (*current.0.cast::<WLAN_CONNECTION_ATTRIBUTES>())
                        .wlanAssociationAttributes
                        .dot11Bssid,
                )
            } else {
                None
            };
            for b in std::slice::from_raw_parts(
                list.wlanBssEntries.as_ptr(),
                list.dwNumberOfItems as usize,
            ) {
                let best = result.entry(ssid(&b.dot11Ssid).to_vec()).or_insert((0, ""));
                // A roaming client may use a weaker AP on a different band.
                let rank = if Some(b.dot11Bssid) == bssid {
                    u32::MAX
                } else {
                    b.uLinkQuality
                };
                if rank >= best.0 {
                    *best = (rank, band(b.ulChCenterFrequency));
                }
            }
        }
        result
    }
    fn saved(&self, id: &NetworkId) -> Result<(String, u32), Problem> {
        let mut raw = PWSTR::null();
        // Do not request the plaintext key. Keep the protected blob intact.
        let mut flags = 0;
        unsafe {
            check(WlanGetProfile(
                self.handle,
                &id.card,
                &HSTRING::from(&id.profile),
                None,
                &mut raw,
                Some(&mut flags),
                None,
            ))?;
            let _xml = Buffer(raw.0);
            Ok((raw.to_string().map_err(|_| Problem::Save)?, flags))
        }
    }
    fn set_auto(&self, id: &NetworkId, on: bool) -> Done {
        let (mut contents, flags) = self.saved(id)?;
        if flags & WLAN_PROFILE_GROUP_POLICY != 0 {
            return Err(Problem::Denied);
        }
        let Some((_, tail)) = contents.split_once("<connectionMode>") else {
            return Err(Problem::Save);
        };
        let Some((old, _)) = tail.split_once("</connectionMode>") else {
            return Err(Problem::Save);
        };
        if old == mode(on) {
            return Ok(());
        }
        let start = contents.len() - tail.len();
        contents.replace_range(start..start + old.len(), mode(on));
        let mut code = 0;
        check(unsafe {
            WlanSetProfile(
                self.handle,
                &id.card,
                flags & WLAN_PROFILE_USER,
                &HSTRING::from(contents),
                PCWSTR::null(),
                true,
                None,
                &mut code,
            )
        })
        .map_err(|e| if code != 0 { reason(code) } else { e })
    }
    fn available(&self, card: GUID, rows: &mut Vec<Network>) -> Done {
        let mut data = Buffer::empty();
        unsafe {
            check(WlanGetAvailableNetworkList(
                self.handle,
                &card,
                0,
                None,
                &mut data.0,
            ))?;
            if data.0.is_null() {
                return Err(Problem::Unavailable);
            }
            let list = &*data.0;
            let bands = self.bands(&card);
            for n in
                std::slice::from_raw_parts(list.Network.as_ptr(), list.dwNumberOfItems as usize)
            {
                let bytes = ssid(&n.dot11Ssid);
                if bytes.is_empty() || n.dot11BssType != dot11_BSS_type_infrastructure {
                    continue;
                }
                let name = String::from_utf8_lossy(bytes).replace(char::is_control, "�");
                let len = n
                    .strProfileName
                    .iter()
                    .position(|v| *v == 0)
                    .unwrap_or(n.strProfileName.len());
                let profile = String::from_utf16_lossy(&n.strProfileName[..len]);
                let saved =
                    n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && !profile.is_empty();
                let id = NetworkId {
                    card,
                    ssid: bytes.to_vec(),
                    profile,
                    auth: n.dot11DefaultAuthAlgorithm.0,
                    cipher: n.dot11DefaultCipherAlgorithm.0,
                };
                let secure = n.bSecurityEnabled.as_bool();
                let settings = match n.dot11DefaultAuthAlgorithm {
                    DOT11_AUTH_ALGO_80211_OPEN => secure,
                    DOT11_AUTH_ALGO_RSNA_PSK
                    | DOT11_AUTH_ALGO_WPA_PSK
                    | DOT11_AUTH_ALGO_WPA3_SAE => false,
                    _ => true,
                };
                let auto = saved
                    && self.saved(&id).is_ok_and(|(xml, _)| {
                        xml.contains("<connectionMode>auto</connectionMode>")
                    });
                rows.push(Network {
                    id,
                    name,
                    connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                    saved,
                    auto,
                    strength: n.wlanSignalQuality,
                    band: bands.get(bytes).map_or("", |v| v.1),
                    secure,
                    settings,
                });
            }
        }
        Ok(())
    }
    pub(super) fn refresh(&self, scan: bool, state: &mut Links) {
        let cards = self.cards();
        state.wifi = (!cards.is_empty()).then_some(false);
        state.location = false;
        state.networks.clear();
        for card in cards {
            if self.radios(&card).is_ok_and(|phys| {
                !phys.iter().any(|p| {
                    p.dot11HardwareRadioState == dot11_radio_state_on
                        && p.dot11SoftwareRadioState == dot11_radio_state_on
                })
            }) {
                continue;
            }
            state.wifi = Some(true);
            if scan {
                unsafe {
                    WlanScan(self.handle, &card, None, None, None);
                }
            }
            match self.available(card, &mut state.networks) {
                Err(Problem::Denied) => state.location = true,
                Err(e) => state.problem = Some((Target::Wifi, e)),
                Ok(()) => {}
            }
        }
        ordered(&mut state.networks);
    }
    fn connect(&self, n: &Network, auto: bool, password: &str) -> Done {
        if n.settings {
            return Err(Problem::Unavailable);
        }
        let (kind, contents) = if n.saved {
            if n.auto != auto {
                self.set_auto(&n.id, auto)?;
            }
            (wlan_connection_mode_profile, n.id.profile.clone())
        } else {
            (
                wlan_connection_mode_temporary_profile,
                profile(n, auto, password)?,
            )
        };
        let wide = HSTRING::from(contents);
        let p = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: kind,
            strProfile: PCWSTR(wide.as_ptr()),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        check(unsafe { WlanConnect(self.handle, &n.id.card, &p, None) })
    }
    pub(super) fn act(&self, wish: Wish, s: &mut Links) {
        let (target, result) = match wish {
            Wish::Wifi(on) => (Target::Wifi, self.switch(on)),
            Wish::Connect(id, auto, password) => {
                let result = s
                    .networks
                    .iter()
                    .find(|n| n.id == id && !n.connected)
                    .ok_or(Problem::Missing)
                    .and_then(|n| self.connect(n, auto, &password));
                if result.is_ok() {
                    s.waiting = Some(Target::Network(id.clone()));
                }
                (Target::Network(id), result)
            }
            Wish::Disconnect(id) => {
                let valid = s.networks.iter().any(|n| n.id == id && n.connected);
                let result = if valid {
                    check(unsafe { WlanDisconnect(self.handle, &id.card, None) })
                } else {
                    Err(Problem::Missing)
                };
                (Target::Network(id), result)
            }
            Wish::Forget(id) => {
                let result = check(unsafe {
                    WlanDeleteProfile(self.handle, &id.card, &HSTRING::from(&id.profile), None)
                });
                (Target::Network(id), result)
            }
            Wish::Auto(id, on) => {
                let result = self.set_auto(&id, on);
                (Target::Network(id), result)
            }
            _ => return,
        };
        if let Err(e) = result {
            s.problem = Some((target, e))
        }
    }
    pub(super) fn changed(&self, change: Change, s: &mut Links) {
        let Change::Finished(card, ssid, code, temporary) = change else {
            return;
        };
        let Some(Target::Network(id)) = &s.waiting else {
            return;
        };
        if card != id.card || ssid != id.ssid {
            return;
        }
        let id = id.clone();
        s.waiting = None;
        if code != 0 {
            s.problem = Some((Target::Network(id), reason(code)));
        } else if temporary && id.profile.is_empty() {
            // Save only our successful temporary connection. Never overwrite a profile.
            let name = HSTRING::from(String::from_utf8_lossy(&ssid).as_ref());
            if unsafe {
                WlanSaveTemporaryProfile(
                    self.handle,
                    &card,
                    &name,
                    PCWSTR::null(),
                    WLAN_PROFILE_USER,
                    false,
                    None,
                )
            } != 0
            {
                s.problem = Some((Target::Wifi, Problem::Save));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(name: &str, strength: u32, saved: bool, connected: bool) -> Network {
        Network {
            name: name.into(),
            strength,
            saved,
            connected,
            secure: true,
            id: NetworkId {
                auth: DOT11_AUTH_ALGO_RSNA_PSK.0,
                ssid: name.as_bytes().to_vec(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    #[test]
    fn merged_ssids_keep_connected_and_saved_profiles_before_signal_quality() {
        let mut rows = vec![
            row("A", 97, false, false),
            row("A", 34, true, false),
            row("B", 1, true, true),
            row("C", 40, false, false),
            row("D", 55, false, false),
        ];
        ordered(&mut rows);
        assert_eq!(
            rows.iter()
                .map(|n| (&*n.name, n.strength))
                .collect::<Vec<_>>(),
            [("B", 1), ("A", 34), ("D", 55), ("C", 40)]
        );
        assert_eq!(
            [band(2_437_000), band(5_240_000), band(6_105_000), band(0)],
            ["2.4 GHz", "5 GHz", "6 GHz", ""]
        );
    }
    #[test]
    fn only_personal_profiles_take_a_password_and_ssid_bytes_are_preserved() {
        let mut network = row("A&B", 10, false, false);
        assert!(matches!(
            profile(&network, false, "abc"),
            Err(Problem::Password)
        ));
        let xml = profile(&network, true, "abc<>d&e").ok().unwrap();
        assert!(xml.contains("<name>A&amp;B</name>"));
        assert!(xml.contains("<hex>412642</hex>"));
        assert!(xml.contains("abc&lt;&gt;d&amp;e"));
        assert!(xml.contains("<connectionMode>auto</connectionMode>"));
        network.id.auth = DOT11_AUTH_ALGO_RSNA.0;
        assert!(matches!(
            profile(&network, false, "abc<>d&e"),
            Err(Problem::Unavailable)
        ));
        network.id.auth = DOT11_AUTH_ALGO_80211_OPEN.0;
        network.secure = false;
        let xml = profile(&network, false, "ignored").ok().unwrap();
        assert!(!xml.contains("sharedKey") && !xml.contains("ignored"));
    }
}
