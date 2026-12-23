//! The local Windows indexing filters are COM objects. Prefer memory streams
//! to IPersistFile so the filter never has to lock, reopen or hydrate a file.
use crate::api::Trouble;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
use windows::{
    Win32::{
        Storage::IndexServer::*,
        System::{Com::*, Registry::*},
        UI::Shell::{PropertiesSystem::IInitializeWithStream, SHCreateMemStream},
    },
    core::{GUID, HSTRING, Interface, PWSTR},
};
fn default_value(key: &str) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut bytes = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            &HSTRING::from(key),
            None,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    }
    .ok()
    .ok()?;
    Some(String::from_utf16_lossy(
        &buf[..buf.iter().position(|&v| v == 0)?],
    ))
}
fn registered(ext: &str) -> Option<GUID> {
    if ext.len() > 24 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let handler = default_value(&format!(r".{ext}\PersistentHandler")).or_else(|| {
        let class = default_value(&format!(".{ext}"))?;
        let id = default_value(&format!(r"{class}\CLSID"))?;
        default_value(&format!(r"CLSID\{id}\PersistentHandler"))
    })?;
    let filter = default_value(&format!(
        r"CLSID\{handler}\PersistentAddinsRegistered\{{89BCB740-6119-101A-BCB7-00DD010655AF}}"
    ))?;
    unsafe { CLSIDFromString(&HSTRING::from(filter)) }.ok()
}
fn id(ext: &str) -> Option<GUID> {
    static CACHE: LazyLock<Mutex<HashMap<String, Option<GUID>>>> = LazyLock::new(Default::default);
    if let Some(id) = CACHE.lock().unwrap().get(ext) {
        return *id;
    }
    let id = registered(ext);
    let mut cache = CACHE.lock().unwrap();
    if cache.len() < 2048 {
        cache.insert(ext.into(), id);
    }
    id
}
pub fn available(ext: &str) -> bool {
    !matches!(
        ext,
        "txt"
            | "log"
            | "ini"
            | "xml"
            | "json"
            | "rs"
            | "py"
            | "c"
            | "cpp"
            | "js"
            | "css"
            | "yaml"
            | "yml"
            | "toml"
    ) && id(ext).is_some()
}
fn load(ext: &str, bytes: &[u8]) -> Option<IFilter> {
    let class = id(ext)?;
    unsafe {
        use windows::Win32::System::Com::StructuredStorage::*;
        if bytes.starts_with(b"\xd0\xcf\x11\xe0") {
            let memory = CreateILockBytesOnHGlobal(None, true).ok()?;
            memory
                .WriteAt(0, bytes.as_ptr().cast(), bytes.len() as u32, None)
                .ok()?;
            if let Ok(storage) = StgOpenStorageOnILockBytes(
                &memory,
                None,
                STGM_READ | STGM_SHARE_EXCLUSIVE,
                None,
                None,
            ) {
                let mut raw = std::ptr::null_mut();
                if BindIFilterFromStorage(&storage, None, &mut raw).is_ok() && !raw.is_null() {
                    let unknown = windows::core::IUnknown::from_raw(raw);
                    if let Ok(filter) = unknown.cast::<IFilter>() {
                        return Some(filter);
                    }
                }
                if let Ok(f) = CoCreateInstance::<_, IFilter>(&class, None, CLSCTX_INPROC_SERVER)
                    && let Ok(init) = f.cast::<IPersistStorage>()
                    && init.Load(&storage).is_ok()
                {
                    return Some(f);
                }
            }
        }
        let stream = SHCreateMemStream(Some(bytes))?;
        let filter: IFilter = CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Ok(init) = filter.cast::<IInitializeWithStream>() {
            init.Initialize(&stream, STGM_READ.0).ok()?;
        } else {
            filter.cast::<IPersistStream>().ok()?.Load(&stream).ok()?;
        }
        Some(filter)
    }
}
pub fn text(path: &std::path::Path, bytes: &[u8]) -> Result<String, Trouble> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if let Some(filter) = load(&ext, bytes)
        && let Ok(text) = extract(filter)
    {
        return Ok(text);
    }
    // Older Office filters implement only IPersistFile. Never give them a placeholder.
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::*;
    let excluded = FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0
        | FILE_ATTRIBUTE_REPARSE_POINT.0;
    if !path.is_absolute()
        || !std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & excluded == 0)
    {
        return Err(Trouble::Unsupported);
    }
    let mut raw = std::ptr::null_mut();
    let filter = unsafe {
        LoadIFilterEx(&HSTRING::from(path.as_os_str()), 0, &IFilter::IID, &mut raw)
            .map_err(|_| Trouble::Unsupported)?;
        if raw.is_null() {
            return Err(Trouble::Unsupported);
        }
        IFilter::from_raw(raw)
    };
    extract(filter)
}
fn extract(filter: IFilter) -> Result<String, Trouble> {
    let mut s = String::new();
    let flags = IFILTER_INIT_APPLY_INDEX_ATTRIBUTES.0
        | IFILTER_INIT_CANON_PARAGRAPHS.0
        | IFILTER_INIT_CANON_HYPHENS.0
        | IFILTER_INIT_CANON_SPACES.0
        | IFILTER_INIT_DISABLE_EMBEDDED.0;
    let mut out = 0;
    let mut buffer = [0u16; 4096];
    unsafe {
        if filter.Init(flags as u32, &[], &mut out) < 0 {
            return Err(Trouble::Unsupported);
        }
        for _ in 0..200_000 {
            let mut chunk = STAT_CHUNK::default();
            if filter.GetChunk(&mut chunk) < 0 || s.len() >= 16 * 1024 * 1024 {
                break;
            }
            if chunk.flags.0 & CHUNK_TEXT.0 == 0 {
                continue;
            }
            if !s.is_empty() && chunk.breakType.0 != 0 {
                s.push(if chunk.breakType.0 >= 2 { '\n' } else { ' ' })
            }
            loop {
                let mut len = buffer.len() as u32;
                let status = filter.GetText(&mut len, PWSTR(buffer.as_mut_ptr()));
                if status < 0 || len == 0 || len as usize > buffer.len() {
                    break;
                }
                s.push_str(
                    String::from_utf16_lossy(&buffer[..len as usize]).trim_end_matches('\0'),
                );
                if status == FILTER_S_LAST_TEXT.0 || s.len() >= 16 * 1024 * 1024 {
                    break;
                }
            }
        }
    }
    if s.trim().is_empty() {
        Err(Trouble::Unsupported)
    } else {
        Ok(s)
    }
}
