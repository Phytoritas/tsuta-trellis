//! Paired association endpoints are watched even when only the sign is visible.
//! Unpaired devices have separate, short-lived watchers for each discovery.
mod audio;
use super::*;
use std::collections::BTreeMap;
use windows::Devices::{
    Bluetooth::{BluetoothDevice, BluetoothLEDevice},
    Enumeration::*,
    Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
};
use windows::Foundation::{Deferral, IPropertyValue, TypedEventHandler};
use windows::core::{HSTRING, Interface, Result};
use windows_collections::IIterable;

const ADDRESS: &str = "System.Devices.Aep.DeviceAddress";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const CONTAINER: &str = "System.Devices.Aep.ContainerId";
const NODE: &str = "System.Devices.ContainerId";
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const MAJOR: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const MINOR: &str = "System.Devices.Aep.Bluetooth.Cod.Minor";
const APPEARANCE: &str = "System.Devices.Aep.Bluetooth.Le.Appearance.Subcategory";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum List {
    Radios,
    Paired,
    Nearby(u64),
    Batteries,
}
pub(super) enum Change {
    Radios,
    Power,
    Add(List, DeviceInformation),
    Update(List, DeviceInformationUpdate),
    Remove(List, String),
    Prompt(u64, Question),
    Finished(u64, bool),
}

struct Watch(DeviceWatcher);
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}
impl Watch {
    fn start(list: List, query: HSTRING, tell: &Teller<News>) -> Result<Self> {
        let watcher = match list {
            List::Radios => DeviceInformation::CreateWatcherAqsFilter(&query)?,
            _ => {
                let (kind, props) = if list == List::Batteries {
                    (DeviceInformationKind::Device, vec![NODE, BATTERY])
                } else {
                    (
                        DeviceInformationKind::AssociationEndpoint,
                        vec![
                            ADDRESS,
                            CONNECTED,
                            CONTAINER,
                            MAJOR,
                            MINOR,
                            APPEARANCE,
                            "System.Devices.Aep.CanPair",
                        ],
                    )
                };
                let properties: IIterable<HSTRING> = props
                    .into_iter()
                    .map(HSTRING::from)
                    .collect::<Vec<_>>()
                    .into();
                DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
                    &query,
                    &properties,
                    kind,
                )?
            }
        };
        let tx = tell.clone();
        watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            move |_, d| {
                tx.tell(News::Bluetooth(Change::Add(list, d.ok()?.clone())));
                Ok(())
            },
        ))?;
        let tx = tell.clone();
        watcher.Updated(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, d| {
                tx.tell(News::Bluetooth(Change::Update(list, d.ok()?.clone())));
                Ok(())
            }),
        )?;
        let tx = tell.clone();
        watcher.Removed(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, d| {
                tx.tell(News::Bluetooth(Change::Remove(
                    list,
                    d.ok()?.Id()?.to_string_lossy(),
                )));
                Ok(())
            }),
        )?;
        watcher.Start()?;
        Ok(Self(watcher))
    }
    fn devices(list: List, tell: &Teller<News>) -> Vec<Self> {
        let paired = list == List::Paired;
        [
            BluetoothDevice::GetDeviceSelectorFromPairingState(paired),
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(paired),
        ]
        .into_iter()
        .flatten()
        .filter_map(|q| Self::start(list, q, tell).ok())
        .collect()
    }
}
struct Adapter(Radio, i64);
impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = self.0.RemoveStateChanged(self.1);
    }
}

pub(super) struct Question {
    args: DevicePairingRequestedEventArgs,
    defer: Deferral,
}
impl Drop for Question {
    fn drop(&mut self) {
        let _ = self.defer.Complete();
    }
}
struct Pairing {
    custom: DeviceInformationCustomPairing,
    token: i64,
    question: Option<Question>,
}
impl Drop for Pairing {
    fn drop(&mut self) {
        let _ = self.custom.RemovePairingRequested(self.token);
    }
}
impl Pairing {
    fn start(info: &DeviceInformation, serial: u64, tell: &Teller<News>) -> Result<Self> {
        let custom = info.Pairing()?.Custom()?;
        let tx = tell.clone();
        let token = custom.PairingRequested(&TypedEventHandler::<
            DeviceInformationCustomPairing,
            DevicePairingRequestedEventArgs,
        >::new(move |_, args| {
            let args = args.ok()?.clone();
            if args.PairingKind()? == DevicePairingKinds::ConfirmOnly {
                // The user explicitly pressed Pair on this device.
                args.Accept()?;
            } else {
                let defer = args.GetDeferral()?;
                tx.tell(News::Bluetooth(Change::Prompt(
                    serial,
                    Question { args, defer },
                )));
            }
            Ok(())
        }))?;
        let pair = Self {
            custom,
            token,
            question: None,
        };
        let kinds = DevicePairingKinds::ConfirmOnly
            | DevicePairingKinds::DisplayPin
            | DevicePairingKinds::ConfirmPinMatch
            | DevicePairingKinds::ProvidePin;
        let tx = tell.clone();
        pair.custom.PairAsync(kinds)?.when(move |r| {
            let ok = matches!(
                r.and_then(|p| p.Status()),
                Ok(DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired)
            );
            tx.tell(News::Bluetooth(Change::Finished(serial, ok)));
        })?;
        Ok(pair)
    }
}

fn property(d: &DeviceInformation, key: &str) -> Option<IPropertyValue> {
    d.Properties()
        .ok()?
        .Lookup(&HSTRING::from(key))
        .ok()?
        .cast()
        .ok()
}
fn number(d: &DeviceInformation, key: &str) -> Option<u32> {
    let v = property(d, key)?;
    v.GetUInt32()
        .or_else(|_| v.GetUInt16().map(u32::from))
        .or_else(|_| v.GetUInt8().map(u32::from))
        .ok()
}
fn container(d: &DeviceInformation, key: &str) -> Option<GUID> {
    let id = property(d, key)?.GetGuid().ok()?;
    (id != GUID::zeroed() && id != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff))
        .then_some(id)
}
fn address(d: &DeviceInformation) -> String {
    property(d, ADDRESS)
        .and_then(|p| p.GetString().ok())
        .map(|s| {
            s.to_string_lossy()
                .replace([':', '-'], "")
                .to_ascii_uppercase()
        })
        .unwrap_or_default()
}
fn kind(d: &DeviceInformation) -> Kind {
    match number(d, MAJOR) {
        Some(4) => Kind::Audio,
        Some(1) => Kind::Computer,
        Some(2) => Kind::Phone,
        Some(5) => match number(d, MINOR).unwrap_or_default() & 0x30 {
            0x10 => Kind::Keyboard,
            0x20 => Kind::Mouse,
            _ => Kind::Other,
        },
        _ => match number(d, APPEARANCE) {
            Some(1) => Kind::Keyboard,
            Some(2) => Kind::Mouse,
            _ => Kind::Other,
        },
    }
}

type Inventory = BTreeMap<String, DeviceInformation>;

/// A phone or a headset can have a classic and a low energy endpoint, and Windows keeps both in one container.
/// The classic one comes first, its id sorts before the other, and it is the one that carries sound.
fn joined(rows: impl IntoIterator<Item = (Option<GUID>, Device)>) -> Vec<Device> {
    let mut homes: Vec<(Option<GUID>, Device)> = Vec::new();
    for (home, device) in rows {
        let same = homes
            .iter_mut()
            .find(|(known, row)| home.is_some() && *known == home && row.name == device.name);
        let Some((_, row)) = same else {
            homes.push((home, device));
            continue;
        };
        if row.kind == Kind::Other {
            row.kind = device.kind;
        }
        // Sound needs the classic link, whatever the other endpoint does.
        row.connected |= device.connected && row.kind != Kind::Audio;
        row.battery = row.battery.or(device.battery);
    }
    homes.into_iter().map(|(_, device)| device).collect()
}

fn linked(d: &DeviceInformation) -> bool {
    property(d, CONNECTED)
        .and_then(|p| p.GetBoolean().ok())
        .unwrap_or(false)
}

fn unpair(d: &DeviceInformation) -> bool {
    let status = d
        .Pairing()
        .and_then(|p| p.UnpairAsync())
        .and_then(|a| a.join())
        .and_then(|r| r.Status());
    matches!(
        status,
        Ok(DeviceUnpairingResultStatus::Unpaired | DeviceUnpairingResultStatus::AlreadyUnpaired)
    )
}

pub(super) struct Bluetooth {
    tell: Teller<News>,
    radios: Vec<Adapter>,
    _watches: Vec<Watch>,
    discovery: Vec<Watch>,
    session: u64,
    serial: u64,
    paired: Inventory,
    nearby: Inventory,
    nodes: Inventory,
    pairing: Option<Pairing>,
    audio: Option<(String, bool)>,
}
impl Bluetooth {
    pub(super) fn new(tell: Teller<News>) -> Self {
        let mut watches = Watch::devices(List::Paired, &tell);
        watches.extend(
            Radio::GetDeviceSelector().and_then(|query| Watch::start(List::Radios, query, &tell)),
        );
        watches.extend(Watch::start(
            List::Batteries,
            HSTRING::from(r#"System.Devices.DeviceInstanceId:~<"BTH""#),
            &tell,
        ));
        Self {
            tell,
            radios: vec![],
            _watches: watches,
            discovery: vec![],
            session: 0,
            serial: 0,
            paired: Inventory::new(),
            nearby: Inventory::new(),
            nodes: Inventory::new(),
            pairing: None,
            audio: None,
        }
    }
    fn radios(&mut self) {
        if let Ok(all) = Radio::GetRadiosAsync().and_then(|a| a.join()) {
            self.radios = all
                .into_iter()
                .filter(|r| r.Kind().ok() == Some(RadioKind::Bluetooth))
                .filter_map(|r| {
                    let tx = self.tell.clone();
                    let token = r
                        .StateChanged(&TypedEventHandler::new(move |_, _| {
                            tx.tell(News::Bluetooth(Change::Power));
                            Ok(())
                        }))
                        .ok()?;
                    Some(Adapter(r, token))
                })
                .collect();
        }
    }
    fn switch(&self, on: bool) -> Result<bool> {
        if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
            return Ok(false);
        }
        for adapter in &self.radios {
            let state = if on { RadioState::On } else { RadioState::Off };
            if adapter.0.SetStateAsync(state)?.join()? != RadioAccessStatus::Allowed {
                return Ok(false);
            }
        }
        Ok(!self.radios.is_empty())
    }
    fn list(&mut self, list: List) -> Option<&mut Inventory> {
        match list {
            List::Paired => Some(&mut self.paired),
            List::Nearby(n) if n == self.session && !self.discovery.is_empty() => {
                Some(&mut self.nearby)
            }
            List::Batteries => Some(&mut self.nodes),
            _ => None,
        }
    }
    pub(super) fn close(&mut self, s: &mut Links) {
        self.cancel(s);
        self.session += 1;
        self.discovery.clear();
        self.nearby.clear();
        s.discovering = false;
    }
    pub(super) fn cancel(&mut self, s: &mut Links) {
        self.serial += 1;
        self.pairing = None;
        self.audio = None;
        if matches!(s.waiting, Some(Target::Device(_))) {
            s.waiting = None;
        }
        s.challenge = None;
    }
    pub(super) fn changed(&mut self, event: Change, s: &mut Links) {
        match event {
            Change::Radios | Change::Add(List::Radios, _) | Change::Remove(List::Radios, _) => {
                self.radios()
            }
            Change::Add(list, d) => {
                if let Some(all) = self.list(list)
                    && let Ok(id) = d.Id()
                {
                    all.insert(id.to_string_lossy(), d);
                }
            }
            Change::Update(list, d) => {
                if let Some(all) = self.list(list)
                    && let Ok(id) = d.Id()
                    && let Some(info) = all.get(&id.to_string_lossy())
                {
                    let _ = info.Update(&d);
                }
            }
            Change::Remove(list, id) => {
                if let Some(all) = self.list(list) {
                    all.remove(&id);
                }
            }
            Change::Prompt(serial, question) if self.serial == serial => {
                if let Some(pair) = &mut self.pairing {
                    let pin = question.args.Pin().unwrap_or_default().to_string_lossy();
                    s.challenge = match question.args.PairingKind().ok() {
                        Some(DevicePairingKinds::ConfirmPinMatch) => Some(Challenge::Compare(pin)),
                        Some(DevicePairingKinds::ProvidePin) => Some(Challenge::Enter),
                        Some(DevicePairingKinds::DisplayPin) => {
                            let _ = question.args.Accept();
                            s.challenge = Some(Challenge::Display(pin));
                            return;
                        }
                        _ => return,
                    };
                    pair.question = Some(question);
                }
            }
            Change::Finished(serial, ok) if self.serial == serial => {
                if !ok && let Some(device) = s.waiting.clone() {
                    s.problem = Some((device, Problem::Pair));
                }
                self.cancel(s);
            }
            _ => {}
        }
    }
    pub(super) fn act(&mut self, wish: Wish, s: &mut Links) {
        match wish {
            Wish::Bluetooth(on) => {
                if !self.switch(on).unwrap_or(false) {
                    s.problem = Some((Target::Bluetooth, Problem::Radio));
                }
            }
            Wish::Discover(on) => {
                self.close(s);
                if on {
                    self.discovery = Watch::devices(List::Nearby(self.session), &self.tell);
                    s.discovering = !self.discovery.is_empty();
                    if !s.discovering {
                        s.problem = Some((Target::Bluetooth, Problem::Discovery));
                    }
                }
            }
            Wish::Pair(id) => {
                self.serial += 1;
                self.pairing = self
                    .nearby
                    .get(&id)
                    .and_then(|i| Pairing::start(i, self.serial, &self.tell).ok());
                if self.pairing.is_some() {
                    s.waiting = Some(Target::Device(id));
                } else {
                    s.problem = Some((Target::Device(id), Problem::Pair));
                }
            }
            Wish::Respond(id, answer) if s.waiting == Some(Target::Device(id.clone())) => {
                if let Some(q) = self.pairing.as_mut().and_then(|p| p.question.take())
                    && let Some(answer) = answer
                {
                    let result = if s.challenge == Some(Challenge::Enter) {
                        q.args.AcceptWithPin(&answer.into())
                    } else {
                        q.args.Accept()
                    };
                    if result.is_err() {
                        s.problem = Some((Target::Device(id), Problem::Pair));
                    }
                    s.challenge = None;
                } else {
                    self.cancel(s);
                }
            }
            Wish::Unpair(id) => {
                let ends = self.endpoints(&id);
                // Try every endpoint, also after one of them failed.
                let failed = ends.iter().filter(|d| !unpair(d)).count();
                if ends.is_empty() || failed > 0 {
                    s.problem = Some((Target::Device(id), Problem::Pair));
                }
            }
            Wish::Audio(id, on) => {
                let sent = self.paired.get(&id).is_some_and(|d| {
                    audio::command(&address(d), container(d, CONTAINER), on).unwrap_or(false)
                });
                if sent {
                    self.audio = Some((id.clone(), on));
                    s.waiting = Some(Target::Device(id));
                } else {
                    s.problem = Some((Target::Device(id), Problem::Audio));
                }
            }
            _ => {}
        }
    }
    /// Everything that is shown as the one device with this id.
    fn endpoints(&self, id: &str) -> Vec<DeviceInformation> {
        let Some(device) = self.paired.get(id) else {
            return Vec::new();
        };
        let home = |d: &DeviceInformation| Some((container(d, CONTAINER)?, d.Name().ok()?));
        let own = home(device);
        let twins = self
            .paired
            .iter()
            .filter(|(known, d)| *known != id && own.is_some() && home(d) == own)
            .map(|(_, d)| d.clone());
        std::iter::once(device.clone()).chain(twins).collect()
    }
    fn device(&self, id: &str, d: &DeviceInformation) -> Option<Device> {
        let name = d.Name().ok()?.to_string_lossy();
        if name.trim().is_empty() {
            return None;
        }
        let battery = container(d, CONTAINER).and_then(|c| {
            self.nodes
                .values()
                .filter(|n| container(n, NODE) == Some(c))
                .find_map(|n| number(n, BATTERY).filter(|v| *v <= 100).map(|v| v as u8))
        });
        Some(Device {
            id: id.into(),
            name,
            kind: kind(d),
            connected: linked(d),
            battery,
        })
    }
    pub(super) fn snapshot(&mut self, s: &mut Links) {
        s.bluetooth = (!self.radios.is_empty()).then(|| {
            self.radios
                .iter()
                .any(|a| a.0.State().ok() == Some(RadioState::On))
        });
        if s.bluetooth != Some(true) && s.discovering {
            self.close(s);
        }
        s.paired = joined(
            self.paired
                .iter()
                .filter_map(|(id, d)| Some((container(d, CONTAINER), self.device(id, d)?))),
        );
        s.paired
            .sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
        // Some drivers remove an endpoint from the CanPair query as
        // soon as negotiation starts, before asking for a confirmation.
        let pending = s
            .nearby
            .iter()
            .find(|d| s.waiting == Some(Target::Device(d.id.clone())))
            .cloned();
        s.nearby = self
            .nearby
            .iter()
            .filter(|(id, d)| {
                !self.paired.contains_key(*id)
                    && d.Pairing().and_then(|p| p.CanPair()).unwrap_or(false)
            })
            .filter_map(|(id, d)| self.device(id, d))
            .collect();
        if let Some(d) = pending
            && !s.paired.iter().chain(&s.nearby).any(|row| row.id == d.id)
        {
            s.nearby.push(d);
        }
        if let Some((id, on)) = &self.audio
            && self.paired.get(id).is_some_and(|d| linked(d) == *on)
        {
            self.audio = None;
            s.waiting = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_endpoints_of_a_phone_are_one_row_and_different_devices_stay_apart() {
        let device = |id: &str, name: &str, kind, connected, battery| Device {
            id: id.into(),
            name: name.into(),
            kind,
            connected,
            battery,
        };
        let home = |n| Some(GUID::from_u128(n));
        let rows = joined([
            (
                home(1),
                device("Bluetooth#1", "Phone", Kind::Phone, false, None),
            ),
            (
                home(2),
                device("Bluetooth#2", "Buds", Kind::Audio, false, Some(64)),
            ),
            (
                home(1),
                device("BluetoothLE#1", "Phone", Kind::Other, true, Some(80)),
            ),
            (
                home(2),
                device("BluetoothLE#2", "Buds", Kind::Other, true, None),
            ),
            (
                home(3),
                device("BluetoothLE#3", "Buds", Kind::Other, false, None),
            ),
            (
                None,
                device("BluetoothLE#4", "Tag", Kind::Other, false, None),
            ),
            (
                None,
                device("BluetoothLE#5", "Tag", Kind::Other, false, None),
            ),
        ]);
        assert_eq!(rows.len(), 5);
        assert!(rows[0] == device("Bluetooth#1", "Phone", Kind::Phone, true, Some(80)));
        assert!(rows[1] == device("Bluetooth#2", "Buds", Kind::Audio, false, Some(64)));
    }
}
