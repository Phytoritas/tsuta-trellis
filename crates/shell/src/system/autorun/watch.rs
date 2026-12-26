use super::*;
use crate::pump::Apartment;
use crate::workspace::link::{Owned, event};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindCloseChangeNotification,
    FindFirstChangeNotificationW,
};
use windows::Win32::System::Threading::{
    INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

pub struct Watch(Arc<Owned>);

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.0.0) };
    }
}

struct Directory(HANDLE);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = unsafe { FindCloseChangeNotification(self.0) };
    }
}

impl Watch {
    pub fn start(tell: impl Fn(Vec<Entry>, bool) + Send + 'static) -> Option<Self> {
        let leave = Arc::new(event().ok()?);
        let watch = Self(leave.clone());
        std::thread::Builder::new()
            .name("sign-in programs".into())
            .spawn(move || {
                let _apartment = Apartment::many();
                let mut packages = packages::Packages::default();
                let closed = || unsafe { WaitForSingleObject(leave.0, 0) } != WAIT_TIMEOUT;
                let mut first = true;
                loop {
                    let Ok(changed) = event() else {
                        return;
                    };
                    let mut signals = vec![leave.0, changed.0];
                    let mut keys = vec![];
                    let mut directories = vec![];
                    let mut listen = |root, path: &str, tree: bool| {
                        // A fresh account may not have its first Run or
                        // StartupApproved key yet. Watch its creation too.
                        let mut parent = path;
                        let open = loop {
                            if let Some(open) = Open::key(root, &HSTRING::from(parent), KEY_NOTIFY)
                            {
                                break open;
                            }
                            let Some((next, _)) = parent.rsplit_once('\\') else {
                                return;
                            };
                            parent = next;
                        };
                        let filter = if path == parent {
                            REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET
                        } else {
                            REG_NOTIFY_CHANGE_NAME
                        };
                        if unsafe {
                            RegNotifyChangeKeyValue(
                                open.0,
                                path == parent && tree,
                                filter,
                                Some(changed.0),
                                true,
                            )
                        }
                        .is_ok()
                        {
                            keys.push(open);
                        }
                    };
                    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                        listen(root, RUN, false);
                        listen(root, APPROVED, true);
                        if let Some(path) = folder(root == HKEY_LOCAL_MACHINE)
                            && let Ok(signal) = unsafe {
                                FindFirstChangeNotificationW(
                                    &HSTRING::from(path.as_os_str()),
                                    false,
                                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                                )
                            }
                        {
                            signals.push(signal);
                            directories.push(Directory(signal));
                        }
                    }
                    listen(
                        HKEY_LOCAL_MACHINE,
                        r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
                        false,
                    );
                    listen(HKEY_CURRENT_USER, packages::DATA, true);
                    let mut entries = classic();
                    entries.sort_by_cached_key(|entry| entry.label.to_lowercase());
                    // Show shortcuts and Run entries while reading manifests.
                    // Append package tasks below so no switch moves under a hand.
                    let count = entries.len();
                    if first && count > 0 {
                        tell(entries.clone(), true);
                    }
                    first = false;
                    let complete = packages.append(&mut entries, &closed).is_ok();
                    if closed() {
                        return;
                    }
                    entries[count..].sort_by_cached_key(|entry| entry.label.to_lowercase());
                    tell(entries, complete);
                    let signal = unsafe { WaitForMultipleObjects(&signals, false, INFINITE) };
                    if signal == WAIT_OBJECT_0 || signal.0 as usize >= signals.len() {
                        return;
                    }
                    // Coalesce an installer's series of changes, then arm the new
                    // watches before looking so no edit can fall between scans.
                    if unsafe { WaitForSingleObject(leave.0, 150) } != WAIT_TIMEOUT {
                        return;
                    }
                }
            })
            .ok()?;
        Some(watch)
    }
}
