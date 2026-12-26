//! Drives and other devices that Windows wants to be told about before they are unplugged.
//! Every call here waits for the disk or the driver, so it belongs on a worker.

use crate::pump::Apartment;
use crate::text::until_end;
use crate::windows::Process;
use std::time::Duration;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::{DEVPROPKEY, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::EventLog::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::core::{HSTRING, Owned, PCWSTR, w};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// What Windows calls it as long as it is plugged in.
    pub id: String,
    pub name: String,
    pub drives: Vec<Drive>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub letter: char,
    pub label: String,
}

/// Why a device has to stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Busy {
    /// The program that still uses it, when Windows tells.
    pub program: Option<String>,
}

pub fn devices() -> Vec<Device> {
    let nodes: Vec<(u32, String)> = present()
        .into_iter()
        .filter_map(|id| Some((node(&id)?, id)))
        .filter(|(node, _)| flag(*node, &DEVPKEY_Device_SafeRemovalRequired))
        .collect();
    if nodes.is_empty() {
        return Vec::new();
    }
    let known = |node: u32| nodes.iter().position(|(other, _)| *other == node);
    let mut devices: Vec<_> = nodes
        .iter()
        .map(|(node, id)| {
            let name = [&DEVPKEY_Device_BusReportedDeviceDesc, &DEVPKEY_NAME]
                .into_iter()
                .find_map(|key| words(*node, key));
            Device {
                id: id.clone(),
                name: name.unwrap_or_default(),
                drives: Vec::new(),
            }
        })
        .collect();
    let disks: Vec<(u32, usize)> = disks()
        .into_iter()
        .filter_map(|(number, disk)| Some((number, above(disk).find_map(known)?)))
        .collect();
    if !disks.is_empty() {
        let letters = unsafe { GetLogicalDrives() };
        for letter in ('A'..='Z').filter(|letter| letters & 1 << (*letter as u32 - 65) != 0) {
            let root = HSTRING::from(format!("{letter}:\\"));
            if !matches!(unsafe { GetDriveTypeW(&root) }, 2 | 3) {
                continue;
            }
            let number = number(&format!(r"\\.\{letter}:"));
            if let Some((_, device)) = disks.iter().find(|(disk, _)| Some(*disk) == number) {
                let label = label(&root);
                devices[*device].drives.push(Drive { letter, label });
            }
        }
    }
    // A device within another one leaves together with it.
    let mut inner = nodes
        .iter()
        .map(|(node, _)| above(*node).skip(1).any(|node| known(node).is_some()));
    devices.retain(|_| !inner.next().unwrap_or_default());
    devices
}

/// Prepares a device for being unplugged. Windows may ask programs for a few seconds.
pub fn eject(id: &str) -> Result<(), Busy> {
    let Some(node) = node(id) else {
        // Somebody was faster and pulled it out.
        return Ok(());
    };
    let mut veto = PNP_VETO_TYPE::default();
    let mut name = [0u16; 260];
    // Asked for the reason, Windows does not open a window of its own.
    let answer = unsafe { CM_Request_Device_EjectW(node, Some(&mut veto), Some(&mut name), 0) };
    if answer == CR_SUCCESS {
        return Ok(());
    }
    // Windows writes down who refused a moment after it has answered.
    let program = (0..4).find_map(|round| {
        if round > 0 {
            std::thread::sleep(Duration::from_millis(150));
        }
        refused_by()
    });
    Err(Busy { program })
}

/// The instance names of everything that is plugged in.
fn present() -> Vec<String> {
    let mut letters = Vec::new();
    unsafe {
        let mut length = 0;
        let filter = CM_GETIDLIST_FILTER_PRESENT;
        if CM_Get_Device_ID_List_SizeW(&mut length, PCWSTR::null(), filter) != CR_SUCCESS {
            return Vec::new();
        }
        // Something can be plugged in between the two calls.
        letters.resize(length as usize + 1024, 0);
        if CM_Get_Device_ID_ListW(PCWSTR::null(), &mut letters, filter) != CR_SUCCESS {
            return Vec::new();
        }
    }
    listed(&letters)
}

fn listed(letters: &[u16]) -> Vec<String> {
    letters
        .split(|letter| *letter == 0)
        .take_while(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn node(id: &str) -> Option<u32> {
    let mut node = 0;
    let id = HSTRING::from(id);
    (unsafe { CM_Locate_DevNodeW(&mut node, &id, CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS)
        .then_some(node)
}

/// The device itself and everything it is plugged into.
fn above(node: u32) -> impl Iterator<Item = u32> {
    std::iter::successors(Some(node), |node| {
        let mut parent = 0;
        (unsafe { CM_Get_Parent(&mut parent, *node, 0) } == CR_SUCCESS).then_some(parent)
    })
}

fn flag(node: u32, key: &DEVPROPKEY) -> bool {
    let mut value = 0u8;
    let (mut kind, mut size) = (DEVPROPTYPE::default(), 1);
    let answer =
        unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(&mut value), &mut size, 0) };
    answer == CR_SUCCESS && value != 0
}

fn words(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut letters = [0u16; 256];
    let (mut kind, mut size) = (DEVPROPTYPE::default(), size_of_val(&letters) as u32);
    let place = letters.as_mut_ptr().cast();
    let answer =
        unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(place), &mut size, 0) };
    let words = until_end(&letters).trim().to_owned();
    (answer == CR_SUCCESS && kind == DEVPROP_TYPE_STRING && !words.is_empty()).then_some(words)
}

/// The number and the device of every disk.
fn disks() -> Vec<(u32, u32)> {
    let mut letters = Vec::new();
    unsafe {
        let (class, all) = (
            &GUID_DEVINTERFACE_DISK,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        );
        let mut length = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut length, class, PCWSTR::null(), all) != CR_SUCCESS
        {
            return Vec::new();
        }
        letters.resize(length as usize + 1024, 0);
        if CM_Get_Device_Interface_ListW(class, PCWSTR::null(), &mut letters, all) != CR_SUCCESS {
            return Vec::new();
        }
    }
    let device = |path: &str| {
        let mut letters = [0u16; 256];
        let (mut kind, mut size) = (DEVPROPTYPE::default(), size_of_val(&letters) as u32);
        let place = letters.as_mut_ptr().cast();
        let (path, key) = (HSTRING::from(path), &DEVPKEY_Device_InstanceId);
        let answer = unsafe {
            CM_Get_Device_Interface_PropertyW(&path, key, &mut kind, Some(place), &mut size, 0)
        };
        (answer == CR_SUCCESS)
            .then(|| until_end(&letters))
            .and_then(|id| node(&id))
    };
    listed(&letters)
        .iter()
        .filter_map(|path| Some((number(path)?, device(path)?)))
        .collect()
}

/// The number of the disk behind a path. Asking for no access neither wakes a disk nor holds it.
fn number(path: &str) -> Option<u32> {
    let mut found = STORAGE_DEVICE_NUMBER::default();
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let path = HSTRING::from(path);
        let flags = FILE_FLAGS_AND_ATTRIBUTES::default();
        let file: Owned<HANDLE> =
            Owned::new(CreateFileW(&path, 0, share, None, OPEN_EXISTING, flags, None).ok()?);
        let size = size_of_val(&found) as u32;
        let answer = Some((&raw mut found).cast());
        let mut told = 0;
        let ask = IOCTL_STORAGE_GET_DEVICE_NUMBER;
        DeviceIoControl(*file, ask, None, 0, answer, size, Some(&mut told), None).ok()?;
    }
    Some(found.DeviceNumber)
}

fn label(root: &HSTRING) -> String {
    let mut name = [0u16; 261];
    match unsafe { GetVolumeInformationW(root, Some(&mut name), None, None, None, None) } {
        Ok(()) => until_end(&name).trim().to_owned(),
        Err(_) => String::new(),
    }
}

struct Event(EVT_HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { EvtClose(self.0) };
    }
}

/// Windows notes in its own log which program kept a device from leaving.
fn refused_by() -> Option<String> {
    let _apartment = Apartment::many();
    let query = w!(
        "*[System[Provider[@Name='Microsoft-Windows-Kernel-PnP'] and EventID=225 and TimeCreated[timediff(@SystemTime) <= 10000]]]"
    );
    let flags = EvtQueryChannelPath.0 | EvtQueryReverseDirection.0;
    let events = unsafe { EvtQuery(None, w!("System"), query, flags) }
        .ok()
        .map(Event)?;
    let mut found = [0isize; 1];
    let mut count = 0;
    unsafe { EvtNext(events.0, &mut found, 500, 0, &mut count) }.ok()?;
    let event = Event(EVT_HANDLE(found[0]));
    let mut letters = vec![0u16; 8192];
    let (mut size, mut parts) = (0, 0);
    let room = size_of_val(&letters[..]) as u32;
    let place = Some(letters.as_mut_ptr().cast());
    let kind = EvtRenderEventXml.0;
    unsafe { EvtRender(None, event.0, kind, room, place, &mut size, &mut parts) }.ok()?;
    let (process, file) = refusal(&until_end(&letters))?;
    let path = Process::open(process).and_then(|process| process.path());
    let name = path.and_then(|path| crate::windows::described(&path));
    name.or(file)
}

/// The process and its file in what Windows wrote down.
fn refusal(xml: &str) -> Option<(u32, Option<String>)> {
    let field = |name: &str| {
        let start = xml.find(&format!("Name='{name}'>"))? + name.len() + 8;
        let rest = &xml[start..];
        Some(rest[..rest.find('<')?].trim())
    };
    let process = field("ProcessId")?.parse().ok()?;
    let file = field("ProcessName").and_then(|path| path.rsplit('\\').next());
    let file = file.map(|file| file.strip_suffix(".exe").unwrap_or(file).to_owned());
    // The kernel itself is no program that could be closed.
    (process > 4).then_some((process, file.filter(|file| !file.is_empty())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_tells_which_program_still_uses_a_drive() {
        let xml = r"<Event><System><EventID>225</EventID></System><EventData><Data Name='ProcessId'>4242</Data><Data Name='ProcessNameLength'>40</Data><Data Name='ProcessName'>\Device\HarddiskVolume3\Tools\Editor.exe</Data><Data Name='DeviceInstance'>USB\VID_1</Data></EventData></Event>";
        assert_eq!(refusal(xml), Some((4242, Some("Editor".into()))));
        assert_eq!(refusal(&xml.replace("4242", "4")), None);
        assert_eq!(refusal("<Event/>"), None);
    }

    #[test]
    fn lists_of_names_end_at_the_empty_one() {
        let letters: Vec<u16> = "A\\1\0B\\2\0\0rest\0".encode_utf16().collect();
        assert_eq!(listed(&letters), [r"A\1", r"B\2"]);
    }

    #[test]
    #[ignore = "prints the devices of this computer"]
    fn devices_of_this_computer() {
        let started = std::time::Instant::now();
        let found = devices();
        println!("{found:#?} in {:?}", started.elapsed());
    }
}
