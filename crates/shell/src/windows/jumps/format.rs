//! Only the framing of the lists. Windows itself reads each complete Shell Link.
//! See the Jump lists format notes by Joachim Metz and [MS-SHLLINK] §2.

const LINK: [u8; 16] = [1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70];
pub(super) const MAX_LINK: usize = 256 * 1024;
const MAX_ENTRIES: u32 = 4096;

/// Windows uses the upper-case UTF-16 application ID, without a terminating zero.
pub(super) fn file_id(app: &str) -> String {
    let mut crc = u64::MAX;
    for byte in app.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        crc ^= u64::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1)
                ^ if crc & 1 == 1 {
                    0x92c6_4265_d321_39a4
                } else {
                    0
                };
        }
    }
    format!("{crc:x}")
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(part)
    }

    fn short(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize)
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    /// The link header, optional ID list, link information, strings and extra data
    /// run up to a zero-size terminal block. Never search for a signature inside a link.
    fn link(&mut self) -> Option<&'a [u8]> {
        let start = self.0;
        if self.number()? != 76 || self.take(16)? != LINK {
            return None;
        }
        let flags = self.number()?;
        self.take(76 - 24)?;
        if flags & 1 != 0 {
            let size = self.short()?;
            self.take(size)?;
        }
        if flags & 2 != 0 {
            let size = self.number()? as usize;
            if size < 28 {
                return None;
            }
            self.take(size - 4)?;
        }
        let unit = if flags & 128 != 0 { 2 } else { 1 };
        for flag in [4, 8, 16, 32, 64] {
            if flags & flag != 0 {
                let size = self.short()? * unit;
                self.take(size)?;
            }
        }
        for _ in 0..=64 {
            match self.number()? as usize {
                0 => {
                    let size = start.len() - self.0.len();
                    return (size <= MAX_LINK).then_some(&start[..size]);
                }
                1..=7 => return None,
                size => self.take(size - 4)?,
            };
        }
        None
    }
}

pub(super) fn standalone_link(bytes: &[u8]) -> Option<&[u8]> {
    let mut input = Bytes(bytes);
    let link = input.link()?;
    input.0.is_empty().then_some(link)
}

/// Stream numbers of pinned destinations, in the order the user chose.
pub(super) fn pins(bytes: &[u8]) -> Option<Vec<u32>> {
    let mut input = Bytes(bytes);
    let version = input.number()?;
    let count = input.number()?;
    let pinned = input.number()?;
    if !matches!(version, 1 | 3 | 4 | 6) || count > MAX_ENTRIES || pinned > count {
        return None;
    }
    input.take(20)?;
    let mut rows = Vec::new();
    for _ in 0..count {
        input.take(88)?;
        let stream = input.number()?;
        input.take(16)?;
        let position = input.number()?;
        if position != u32::MAX {
            if position >= MAX_ENTRIES || stream == 0 {
                return None;
            }
            rows.push((position, stream));
        }
        if version != 1 {
            input.take(16)?;
        }
        let letters = input.short()?;
        input.take(letters * 2)?;
        if version != 1 {
            // On newer lists a serialized property store can follow the path.
            let length = input.number()?;
            input.take(length as usize)?;
        }
    }
    rows.sort_unstable();
    if rows.len() != pinned as usize
        || !input.0.is_empty()
        || rows.windows(2).any(|pair| pair[0].0 == pair[1].0)
    {
        return None;
    }
    Some(rows.into_iter().map(|(_, stream)| stream).collect())
}

#[derive(Debug)]
pub(super) struct Category<'a> {
    /// The tasks of the program have no category name.
    pub name: Option<String>,
    pub links: Vec<&'a [u8]>,
}

pub(super) fn custom(bytes: &[u8]) -> Option<Vec<Category<'_>>> {
    let mut input = Bytes(bytes);
    if input.number()? != 2 {
        return None;
    }
    let count = input.number()?;
    if count > 32 || input.number()? != 0 {
        return None;
    }
    let mut groups = Vec::new();
    let mut remaining = 256u32;
    for _ in 0..count {
        let kind = input.number()?;
        if kind == 1 {
            // Recent and Frequent are references. IApplicationDocumentLists reads them.
            if !matches!(input.number()?, 1 | 2) {
                return None;
            }
        } else {
            let name = match kind {
                0 => {
                    let len = input.short()?;
                    if !(1..=256).contains(&len) {
                        return None;
                    }
                    let words: Vec<_> = input
                        .take(len * 2)?
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .copied()
                        .map(u16::from_le_bytes)
                        .collect();
                    let name = String::from_utf16(&words).ok()?;
                    if name.chars().any(char::is_control) {
                        return None;
                    }
                    Some(name)
                }
                2 => None,
                _ => return None,
            };
            let entries = input.number()?;
            remaining = remaining.checked_sub(entries)?;
            let mut links = Vec::new();
            for _ in 0..entries {
                if input.take(16)? != LINK {
                    return None;
                }
                links.push(input.link()?);
            }
            groups.push(Category { name, links });
        }
        if input.number()? != 0xbabf_fbab {
            return None;
        }
    }
    input.0.is_empty().then_some(groups)
}

#[cfg(test)]
mod tests;
