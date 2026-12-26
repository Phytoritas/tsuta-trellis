//! Match WMI instance names to the device path of the panel on this plug.
//! No script interpreter or administrator rights are needed.
use super::Panel;
use windows::Win32::System::{
    Com::*,
    Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
    Variant::VARIANT,
    Wmi::*,
};
use windows::core::{BSTR, PCWSTR, w};

pub(super) struct BuiltIn {
    name: String,
    session: Option<(IWbemServices, BSTR)>,
}

fn same_panel(path: &str, instance: &str) -> bool {
    let path = path.trim_start_matches(r"\\?\");
    let device = path.split("#{").next().unwrap_or(path).replace('#', r"\");
    let base = instance
        .rsplit_once('_')
        .filter(|(_, n)| n.parse::<u32>().is_ok())
        .map_or(instance, |(base, _)| base);
    base.eq_ignore_ascii_case(&device)
}

fn get(item: &IWbemClassObject, key: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    unsafe {
        item.Get(key, 0, &mut value, None, None).ok()?;
    }
    Some(value)
}

fn service() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let server = locator
            .ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &empty,
                &empty,
                &empty,
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &empty,
                None,
            )
            .ok()?;
        CoSetProxyBlanket(
            &server,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(server)
    }
}

fn find(server: &IWbemServices, class: &str, name: &str) -> Option<IWbemClassObject> {
    unsafe {
        let rows = server
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(format!("SELECT * FROM {class} WHERE Active=TRUE")),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_ENSURE_LOCATABLE,
                None,
            )
            .ok()?;
        loop {
            let mut row = [None];
            let mut count = 0;
            rows.Next(2000, &mut row, &mut count).ok().ok()?;
            let item = row[0].take()?;
            let instance = BSTR::try_from(&get(&item, w!("InstanceName"))?).ok()?;
            if same_panel(name, &String::from_utf16_lossy(&instance)) {
                return Some(item);
            }
        }
    }
}

impl BuiltIn {
    pub fn new(name: String) -> Self {
        Self {
            name,
            session: None,
        }
    }
}

impl Panel for BuiltIn {
    fn read(&mut self) -> Option<u8> {
        self.session = None;
        let server = service()?;
        let value = find(&server, "WmiMonitorBrightness", &self.name)?;
        let methods = find(&server, "WmiMonitorBrightnessMethods", &self.name)?;
        let path = BSTR::try_from(&get(&methods, w!("__RELPATH"))?).ok()?;
        let percent = u32::try_from(&get(&value, w!("CurrentBrightness"))?).ok()?;
        self.session = Some((server, path));
        Some(percent.min(100) as u8)
    }
    fn set(&mut self, percent: u8) -> Option<u8> {
        if self.session.is_none() {
            self.read()?;
        }
        let (server, path) = self.session.as_ref()?;
        unsafe {
            let (mut class, mut signature, mut output) = (None, None, None);
            let flags = WBEM_FLAG_RETURN_WBEM_COMPLETE;
            server
                .GetObject(
                    &BSTR::from("WmiMonitorBrightnessMethods"),
                    flags,
                    None,
                    Some(&mut class),
                    None,
                )
                .ok()?;
            class?
                .GetMethod(
                    w!("WmiSetBrightness"),
                    0,
                    &mut signature,
                    std::ptr::null_mut(),
                )
                .ok()?;
            let input = signature?.SpawnInstance(0).ok()?;
            input.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
            input
                .Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)
                .ok()?;
            server
                .ExecMethod(
                    path,
                    &BSTR::from("WmiSetBrightness"),
                    flags,
                    None,
                    &input,
                    Some(&mut output),
                    None,
                )
                .ok()?;
            let result = u32::try_from(&get(&output?, w!("ReturnValue"))?).ok()?;
            (result == 0).then_some(percent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_of_the_same_model_on_different_plugs_stay_distinct() {
        let path = r"\\?\DISPLAY#PANEL#5&123&0&UID1#{class}";
        assert!(same_panel(path, r"DISPLAY\Panel\5&123&0&UID1_0"));
        assert!(!same_panel(path, r"DISPLAY\PANEL\5&123&0&UID12_0"));
    }
}
