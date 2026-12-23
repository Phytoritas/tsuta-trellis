use crate::api::PreviewBody;
use std::{io::Read, path::Path};
use windows::Win32::{
    Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar},
    Storage::FileSystem::FILE_FLAG_SEQUENTIAL_SCAN,
};
const LIMIT: u64 = 256 * 1024;

pub(crate) fn read(path: &Path) -> Option<PreviewBody> {
    let mut file = crate::stream::file(path, FILE_FLAG_SEQUENTIAL_SCAN.0).ok()?;
    let size = file.metadata().ok()?.len();
    let mut buf = Vec::with_capacity(size.min(LIMIT) as usize);
    (&mut file).take(LIMIT).read_to_end(&mut buf).ok()?;
    let truncated = size > LIMIT;
    let text = decode(&buf, truncated)?;
    Some(PreviewBody::Text { text, truncated })
}

fn utf16(raw: &[u8], little: bool, cut: bool) -> Option<String> {
    if !cut && !raw.len().is_multiple_of(2) {
        return None;
    }
    let mut words: Vec<_> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|v| {
            if little {
                u16::from_le_bytes([v[0], v[1]])
            } else {
                u16::from_be_bytes([v[0], v[1]])
            }
        })
        .collect();
    if cut && matches!(words.last(), Some(0xd800..=0xdbff)) {
        words.pop();
    }
    String::from_utf16(&words).ok()
}

fn cp949(raw: &[u8]) -> Option<String> {
    let mut words = vec![0; raw.len()];
    let n = unsafe { MultiByteToWideChar(949, MB_ERR_INVALID_CHARS, raw, Some(&mut words)) };
    if n <= 0 {
        return None;
    }
    String::from_utf16(&words[..n as usize]).ok()
}

pub(super) fn utf16_order(raw: &[u8]) -> Option<bool> {
    // BOM-less UTF-16 usually includes ASCII spaces, punctuation or newlines.
    let pairs = raw.as_chunks::<2>().0.iter();
    let le = pairs.clone().filter(|p| p[1] == 0 && p[0] != 0).count();
    let be = pairs.filter(|p| p[0] == 0 && p[1] != 0).count();
    if le == be || le.max(be) * 16 < raw.len() {
        return None;
    }
    Some(le > be)
}

pub(super) fn decode(raw: &[u8], cut: bool) -> Option<String> {
    let text = if let Some(le) = raw.strip_prefix(&[255, 254]) {
        utf16(le, true, cut)?
    } else if let Some(be) = raw.strip_prefix(&[254, 255]) {
        utf16(be, false, cut)?
    } else if raw.contains(&0) {
        utf16(raw, utf16_order(raw)?, cut)?
    } else {
        let bytes = raw.strip_prefix(&[239, 187, 191]).unwrap_or(raw);
        match std::str::from_utf8(bytes) {
            Ok(s) => s.to_owned(),
            Err(e) if cut && e.error_len().is_none() => {
                std::str::from_utf8(&bytes[..e.valid_up_to()])
                    .ok()?
                    .to_owned()
            }
            Err(_) => cp949(bytes).or_else(|| {
                if cut {
                    cp949(&bytes[..bytes.len() - 1])
                } else {
                    None
                }
            })?,
        }
    };
    (!text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t' | '\x0c')))
    .then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn korean_encodings_and_cut_characters() {
        let cp = [0xc7, 0xd1, 0xb1, 0xdb];
        assert_eq!(decode(&cp, false).as_deref(), Some("한글"));
        assert_eq!(decode(&cp[..3], true).as_deref(), Some("한"));
        assert_eq!(decode(&"한글".as_bytes()[..5], true).as_deref(), Some("한"));
        for le in [true, false] {
            let bytes: Vec<_> = "\u{feff}한글"
                .encode_utf16()
                .flat_map(|v| if le { v.to_le_bytes() } else { v.to_be_bytes() })
                .collect();
            assert_eq!(decode(&bytes, false).as_deref(), Some("한글"));
        }
        assert_eq!(decode(&[1, 0, 2, 0, 3, 0], false), None);
    }
}
