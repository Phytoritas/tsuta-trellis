//! The programs of the Start menu as a source.

use crate::{
    folders::known_folder,
    index::Wide,
    keys,
    source::{App, Delivery, Desk, Root, Source},
    watch::{FIRST_KEY, Port, Reach, Wake, Watch},
};
use std::{
    collections::HashMap,
    ffi::OsString,
    hash::{Hash, Hasher},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Globalization::GetUserDefaultUILanguage,
        Storage::EnhancedStorage::PKEY_Link_TargetParsingPath,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::*,
    },
    core::{HSTRING, Interface, PWSTR},
};

/// Every packaged and ordinary app of the Start menu lies in this folder of the shell.
const APPS: &str = "shell:AppsFolder";
/// An installer is given time to finish.
const SETTLE: Duration = Duration::from_secs(3);

pub struct Apps;

impl Source for Apps {
    fn run(self: Box<Self>, desk: Desk) {
        let Ok(port) = Port::new() else { return };
        let bell = port.clone();
        desk.on_ring(move || bell.ring());
        let root = Root {
            path: PathBuf::from(APPS),
            names: Vec::new(),
            distance: 0,
        };
        if !desk.deliver(Delivery::Roots(vec![root])) {
            return;
        }
        let mut places: Vec<(PathBuf, Reach)> = menus()
            .into_iter()
            .map(|menu| (menu, Reach::Below))
            .collect();
        places.extend(packages().map(|packages| (packages, Reach::Here)));
        let mut watches = Vec::new();
        for (index, (place, reach)) in places.iter().enumerate() {
            let path: Wide = place.as_os_str().encode_wide().collect();
            watches.push(Watch::new(&port, FIRST_KEY + index, &path, *reach).ok());
        }
        let mut known = desk.bookmark().map(<[u8]>::to_vec);
        let mut stale = known.is_none() || known != Some(fingerprint());
        if !stale {
            // Reading every shortcut takes seconds of processor time, and nothing would be new.
            complete(&desk);
        }
        loop {
            match port.wait(stale.then_some(if desk.is_fresh() {
                Duration::ZERO
            } else {
                SETTLE
            })) {
                Wake::Folder(key, bytes, fine) => {
                    let watch = &mut watches[key - FIRST_KEY];
                    if let Some(open) = watch {
                        let _ = open.take(bytes);
                        if !fine || open.listen().is_err() {
                            *watch = None;
                        }
                    }
                    stale = true;
                }
                Wake::Nothing if stale => {
                    stale = false;
                    // Taken first, so that a change while reading is seen as one.
                    let print = fingerprint();
                    if known.as_ref() != Some(&print) {
                        known = None;
                        if let Some((apps, whole)) = read(&desk) {
                            desk.deliver(Delivery::Apps(PathBuf::from(APPS), apps));
                            if whole {
                                desk.deliver(Delivery::Bookmark(print.clone()));
                                known = Some(print);
                            }
                        }
                    }
                    if desk.closed() {
                        return;
                    }
                    complete(&desk);
                }
                _ => {}
            }
            if desk.closed() {
                return;
            }
        }
    }
}

/// Tells that there is nothing left to read.
fn complete(desk: &Desk) {
    desk.deliver(Delivery::Begin(Vec::new()));
    desk.deliver(Delivery::End);
}

/// Raised when names or nicknames are made in another way, so that everything is read again.
const MAKING: u32 = 1;

/// Stands for all shortcuts with their times, the packages and the language of Windows. While it
/// stays the same, so do the apps.
fn fingerprint() -> Vec<u8> {
    let mut links = Vec::new();
    for menu in menus() {
        find_links(&menu, 0, &mut links);
    }
    let packages = packages().and_then(|folder| std::fs::read_dir(folder).ok());
    let mut packages: Vec<OsString> = packages
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    links.sort();
    packages.sort();
    let language = unsafe { GetUserDefaultUILanguage() };
    let mut hasher = std::hash::DefaultHasher::new();
    (MAKING, links, packages, language).hash(&mut hasher);
    hasher.finish().to_le_bytes().to_vec()
}

/// Every packaged app has a folder of its own in here.
fn packages() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|local| Path::new(&local).join("Packages"))
}

fn menus() -> Vec<PathBuf> {
    [&FOLDERID_Programs, &FOLDERID_CommonPrograms]
        .into_iter()
        .filter_map(known_folder)
        .collect()
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

/// All apps, and whether none of them can be missing.
fn read(desk: &Desk) -> Option<(Vec<App>, bool)> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .ok()?;
    let _apartment = Apartment;
    let mut apps = Found::default();
    // The folder of apps has the names in the language of Windows.
    let complete = shell_apps(&mut apps, desk).is_ok();
    if desk.closed() {
        return None;
    }
    let mut links = Vec::new();
    for menu in menus() {
        find_links(&menu, 0, &mut links);
    }
    for (link, _) in links {
        if !desk.can_scan() {
            return None;
        }
        apps.add_link(&link);
    }
    (complete || !apps.list.is_empty()).then_some((apps.list, complete))
}

#[derive(Default)]
struct Found {
    list: Vec<App>,
    by_name: HashMap<Vec<u8>, usize>,
}

impl Found {
    fn add(&mut self, name: String, opens: OsString, target: Option<&Path>) {
        if is_uninstaller(&name) {
            return;
        }
        let index = *self.by_name.entry(keys::keys_of(&name)).or_insert_with(|| {
            self.list.push(App {
                names: vec![name],
                opens,
            });
            self.list.len() - 1
        });
        let app = &mut self.list[index];
        let program = target
            .and_then(Path::file_stem)
            .map(|stem| stem.to_string_lossy().into_owned());
        let nickname = nickname(&app.names[0], program.as_deref());
        for other in program.into_iter().chain(nickname.map(str::to_owned)) {
            if !app
                .names
                .iter()
                .any(|name| keys::keys_of(name) == keys::keys_of(&other))
            {
                app.names.push(other);
            }
        }
    }

    fn add_link(&mut self, link: &Path) {
        let Some(name) = shown_name(link) else { return };
        let target = link_target(link);
        self.add(name, link.as_os_str().to_owned(), target.as_deref());
    }
}

fn is_uninstaller(name: &str) -> bool {
    let name = name.to_lowercase();
    ["uninstall", "제거", "readme"]
        .iter()
        .any(|word| name.contains(word))
}

fn taken(text: PWSTR) -> OsString {
    unsafe {
        let copy = OsString::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        copy
    }
}

fn shell_apps(apps: &mut Found, desk: &Desk) -> windows::core::Result<()> {
    unsafe {
        let folder: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DONT_VERIFY, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            if !desk.can_scan() {
                return Err(windows::core::Error::empty());
            }
            let mut next = [None];
            // The end of the list is a success that brings nothing.
            if items.Next(&mut next, None).is_err() {
                return Ok(());
            }
            let [Some(item)] = next else { return Ok(()) };
            let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY) else {
                continue;
            };
            let name = taken(name).to_string_lossy().into_owned();
            let Ok(id) = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            let mut opens = OsString::from(APPS);
            opens.push("\\");
            opens.push(taken(id));
            let target = target_of(&item, &PKEY_Link_TargetParsingPath);
            apps.add(name, opens, target.as_deref());
        }
    }
}

fn target_of(item: &IShellItem, key: &PROPERTYKEY) -> Option<PathBuf> {
    let item: IShellItem2 = item.cast().ok()?;
    let path = unsafe { item.GetString(key) }.ok()?;
    Some(PathBuf::from(taken(path)))
}

/// Shortcuts with the times of their last change.
fn find_links(folder: &Path, depth: usize, links: &mut Vec<(PathBuf, Option<SystemTime>)>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && depth < 8 {
            find_links(&path, depth + 1, links);
        } else if path
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("lnk"))
        {
            links.push((
                path,
                entry.metadata().and_then(|about| about.modified()).ok(),
            ));
        }
    }
}

/// The name Explorer shows, which can differ from the file name in other languages.
fn shown_name(link: &Path) -> Option<String> {
    let mut info = SHFILEINFOW::default();
    let done = unsafe {
        SHGetFileInfoW(
            &HSTRING::from(link),
            Default::default(),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        )
    };
    let length = info
        .szDisplayName
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(0);
    if done == 0 || length == 0 {
        return Some(link.file_stem()?.to_string_lossy().into_owned());
    }
    Some(String::from_utf16_lossy(&info.szDisplayName[..length]))
}

/// Where a shortcut leads, as it is written in it. Nothing is searched for or repaired.
fn link_target(link: &Path) -> Option<PathBuf> {
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = shell.cast().ok()?;
        file.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut path = [0; 1024];
        shell
            .GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let length = path.iter().position(|&unit| unit == 0).unwrap_or(0);
        (length > 0).then(|| PathBuf::from(OsString::from_wide(&path[..length])))
    }
}

/// What people call well-known programs in the other language.
fn nickname(name: &str, program: Option<&str>) -> Option<&'static str> {
    const BY_PROGRAM: [(&str, &str); 24] = [
        ("winword", "워드"),
        ("excel", "엑셀"),
        ("powerpnt", "파워포인트"),
        ("outlook", "아웃룩"),
        ("onenote", "원노트"),
        ("chrome", "크롬"),
        ("msedge", "엣지"),
        ("firefox", "파이어폭스"),
        ("hwp", "한글"),
        ("code", "비주얼 스튜디오 코드"),
        ("photoshop", "포토샵"),
        ("illustrator", "일러스트레이터"),
        ("kakaotalk", "카톡"),
        ("discord", "디스코드"),
        ("slack", "슬랙"),
        ("zoom", "줌"),
        ("notion", "노션"),
        ("zotero", "조테로"),
        ("obsidian", "옵시디언"),
        ("steam", "스팀"),
        ("telegram", "텔레그램"),
        ("blender", "블렌더"),
        ("explorer", "탐색기"),
        ("acrobat", "아크로뱃"),
    ];
    const BY_NAME: [(&str, &str); 20] = [
        ("word", "워드"),
        ("excel", "엑셀"),
        ("powerpoint", "파워포인트"),
        ("outlook", "아웃룩"),
        ("slack", "슬랙"),
        ("계산기", "calculator"),
        ("calculator", "계산기"),
        ("메모장", "notepad"),
        ("notepad", "메모장"),
        ("그림판", "paint"),
        ("paint", "그림판"),
        ("설정", "settings"),
        ("settings", "설정"),
        ("터미널", "terminal"),
        ("terminal", "터미널"),
        ("사진", "photos"),
        ("photos", "사진"),
        ("캡처 도구", "snipping tool"),
        ("snipping tool", "캡처 도구"),
        ("작업 관리자", "task manager"),
    ];
    let find = |list: &[(&str, &'static str)], text: &str| {
        list.iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(text))
            .map(|&(_, other)| other)
    };
    program
        .and_then(|program| find(&BY_PROGRAM, program))
        .or_else(|| find(&BY_NAME, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_app_is_listed_once_with_all_its_names() {
        let mut apps = Found::default();
        let target = Path::new("C:\\Office\\WINWORD.EXE");
        apps.add("Word".into(), "shell:AppsFolder\\Word".into(), Some(target));
        apps.add("Word".into(), "C:\\Menu\\Word.lnk".into(), Some(target));
        apps.add("Uninstall Word".into(), "x".into(), None);
        apps.add(
            "계산기".into(),
            "shell:AppsFolder\\Calculator!App".into(),
            None,
        );
        assert_eq!(apps.list.len(), 2);
        assert_eq!(apps.list[0].names, ["Word", "WINWORD", "워드"]);
        assert_eq!(apps.list[0].opens, "shell:AppsFolder\\Word");
        assert_eq!(apps.list[1].names, ["계산기", "calculator"]);
    }
}
