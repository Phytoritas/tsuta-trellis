//! Bluetooth audio commands go to the adapter's KS filter. Endpoint names
//! are user editable and can collide, so match only the address or container.
use std::collections::HashSet;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_ContainerId,
    Media::{Audio::*, KernelStreaming::*},
    System::Com::*,
};
use windows::core::{GUID, Interface, Result};

fn matches_driver(
    path: &str,
    address: &str,
    container: Option<GUID>,
    endpoint: Option<GUID>,
) -> bool {
    let path = path.to_ascii_uppercase();
    if !["BTHENUM", "BTHHFENUM", "BTHLE", "BTHA2DP"]
        .iter()
        .any(|k| path.contains(k))
    {
        return false;
    }
    (address.len() == 12
        && address.bytes().all(|c| c.is_ascii_hexdigit())
        && path.contains(address))
        || (container.is_some() && container == endpoint)
}

fn filter(
    all: &IMMDeviceEnumerator,
    end: &IMMDevice,
    address: &str,
    container: Option<GUID>,
) -> Result<Option<(String, IKsControl)>> {
    unsafe {
        let topo: IDeviceTopology = end.Activate(CLSCTX_ALL, None)?;
        let part: IPart = topo.GetConnector(0)?.GetConnectedTo()?.cast()?;
        let raw = part.GetTopologyObject()?.GetDeviceId()?;
        let path = raw.to_string().unwrap_or_default();
        let cid = end
            .OpenPropertyStore(STGM_READ)
            .and_then(|p| p.GetValue(&PKEY_Device_ContainerId))
            .ok()
            .and_then(|v| StructuredStorage::PropVariantToGUID(&v).ok());
        let driver = matches_driver(&path, address, container, cid).then(|| all.GetDevice(raw));
        CoTaskMemFree(Some(raw.0.cast()));
        driver
            .map(|d| Ok((path, d?.Activate(CLSCTX_ALL, None)?)))
            .transpose()
    }
}
pub(super) fn command(address: &str, container: Option<GUID>, on: bool) -> Result<bool> {
    let action = if on {
        KSPROPERTY_ONESHOT_RECONNECT
    } else {
        KSPROPERTY_ONESHOT_DISCONNECT
    };
    let mut request = KSIDENTIFIER::default();
    request.Anonymous.Anonymous = KSIDENTIFIER_0_0 {
        Set: KSPROPSETID_BtAudio,
        Id: action.0 as u32,
        Flags: KSPROPERTY_TYPE_GET,
    };
    let mut visited = HashSet::new();
    let mut ok = false;
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = all.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATEMASK_ALL))?;
        for index in 0..devices.GetCount()? {
            if let Ok(Some((path, ks))) = devices
                .Item(index)
                .and_then(|d| filter(&all, &d, address, container))
                && visited.insert(path)
            {
                ok |= ks
                    .KsProperty(
                        &request,
                        size_of::<KSIDENTIFIER>() as u32,
                        std::ptr::null_mut(),
                        0,
                        &mut 0,
                    )
                    .is_ok();
            }
        }
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_address_an_endpoint_by_its_display_name() {
        let id = Some(GUID::from_u128(42));
        assert!(matches_driver(
            "BTHENUM_DEV_112233445566",
            "112233445566",
            None,
            None
        ));
        assert!(matches_driver("BTHHFENUM_MIC", "", id, id));
        assert!(!matches_driver("BTHHFENUM_MIC", "", None, None));
        assert!(!matches_driver("USB_MIC", "", id, id));
    }
}
