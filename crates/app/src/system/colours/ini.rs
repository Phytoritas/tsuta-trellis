//! Edit only the icon keys of .ShellClassInfo. Keep comments, line endings,
//! other sections and subsequent edits by Windows or the owner of the folder.
use std::io::{Error, ErrorKind, Result};
use windows::Win32::Globalization::{CP_ACP, MB_ERR_INVALID_CHARS, MultiByteToWideChar};

const SHELL: &str = "[.ShellClassInfo]";

fn invalid() -> Error {
    ErrorKind::InvalidData.into()
}

pub fn text(bytes: &[u8]) -> Result<String> {
    let text = if let Some(bytes) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let (pairs, tail) = bytes.as_chunks::<2>();
        if !tail.is_empty() {
            return Err(invalid());
        }
        let units: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16(&units).map_err(|_| invalid())?
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        text.trim_start_matches('\u{feff}').to_owned()
    } else {
        let mut units = vec![0; bytes.len()];
        let n = unsafe { MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes, Some(&mut units)) };
        if n <= 0 {
            return Err(invalid());
        }
        String::from_utf16(&units[..n as usize]).map_err(|_| invalid())?
    };
    if text.contains('\0') {
        return Err(invalid());
    }
    Ok(text)
}

fn unicode(text: &str) -> Vec<u8> {
    std::iter::once(0xfeff).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
}

struct Section<'a> {
    before: &'a str,
    header: &'a str,
    body: &'a str,
    after: &'a str,
}

fn section(text: &str) -> Result<Section<'_>> {
    let mut start = None;
    let mut end = text.len();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim().starts_with('[') {
            if line.trim().eq_ignore_ascii_case(SHELL) {
                if start.is_some() {
                    return Err(invalid());
                }
                start = Some((at, line));
            } else if start.is_some() {
                end = end.min(at);
            }
        }
        at += line.len();
    }
    let (at, header) = start.unwrap_or((text.len(), ""));
    Ok(Section { before: &text[..at], header, body: &text[at + header.len()..end], after: &text[end..] })
}

fn icon_key(line: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(key, _)| ["IconResource", "IconFile", "IconIndex"].iter().any(|k| key.trim().eq_ignore_ascii_case(k)))
}

pub fn icon(text: &str) -> Option<&str> {
    let mut entries = section(text).ok()?.body.lines().filter(|line| icon_key(line));
    let (key, value) = entries.next()?.split_once('=')?;
    (key.trim().eq_ignore_ascii_case("IconResource") && entries.next().is_none()).then(|| value.trim())
}

fn change(current: &str, keys: &str, remove_empty: bool) -> Result<Vec<u8>> {
    let part = section(current)?;
    let body: String = part.body.split_inclusive('\n').filter(|line| !icon_key(line)).collect();
    let mut next = part.before.to_owned();
    if !remove_empty || !body.is_empty() {
        if !next.is_empty() && !next.ends_with('\n') {
            next.push_str("\r\n");
        }
        next.push_str(if part.header.is_empty() { SHELL } else { part.header });
        if !next.ends_with('\n') {
            next.push_str("\r\n");
        }
        next.push_str(keys);
        if !next.ends_with('\n') {
            next.push_str("\r\n");
        }
        next.push_str(&body);
    }
    next.push_str(part.after);
    Ok(unicode(&next))
}

pub fn paint(current: &str, resource: &str) -> Result<Vec<u8>> {
    change(current, &format!("IconResource={resource}\r\n"), false)
}

pub fn restore(current: &str, resource: &str, before: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
    if icon(current) != Some(resource) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let original = text(before.unwrap_or_default())?;
    if current == text(&paint(&original, resource)?)? {
        // No other changes. Return the exact original bytes or remove our new file.
        return Ok(before.map(<[u8]>::to_vec));
    }
    let old = section(&original)?;
    let keys: String = old.body.split_inclusive('\n').filter(|line| icon_key(line)).collect();
    change(current, &keys, old.header.is_empty()).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_round_trip_or_keep_later_edits() {
        let file =
            "; the owner\n[.SHELLclassInfo]\nInfoTip=여름\nIconFile=old.dll\nIconIndex=7\n[ViewState]\nIconResource=unrelated";
        let resource = r"C:\어느 폴더\jade.ico,0";
        for before in [None, Some(vec![]), Some(file.as_bytes().to_vec()), Some(unicode(file)), Some(b"; end".to_vec())] {
            let original = text(before.as_deref().unwrap_or_default()).unwrap();
            let painted = text(&paint(&original, resource).unwrap()).unwrap();
            assert_eq!(icon(&painted), Some(resource));
            assert_eq!(restore(&painted, resource, before.as_deref()).unwrap(), before);
        }
        let painted = text(&paint(file, resource).unwrap()).unwrap();
        assert!(painted.contains("InfoTip=여름\n[ViewState]\nIconResource=unrelated"));
        let changed = painted.replace("여름", "가을");
        let restored = text(&restore(&changed, resource, Some(file.as_bytes())).unwrap().unwrap()).unwrap();
        assert!(restored.contains("InfoTip=가을"));
        assert!(restored.contains("IconFile=old.dll\nIconIndex=7"));
        assert!(restore(&painted.replace(resource, "someone.ico,0"), resource, None).is_err());
        assert!(restore(&painted.replace("InfoTip=", "IconFile="), resource, None).is_err());
        assert!(text(&[0xff, 0xfe, 1]).is_err());
        assert!(paint("[.ShellClassInfo]\n[.ShellClassInfo]", resource).is_err());
    }
}
