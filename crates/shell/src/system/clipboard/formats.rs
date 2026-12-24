//! The bytes behind the formats of the clipboard.

use std::path::PathBuf;

/// Pictures come without the head of a file. With it the decoder of Windows can read them.
pub(super) fn bitmap_file(bitmap: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(u32::from_le_bytes(bitmap.get(at..at + 4)?.try_into().ok()?));
    let half = |at: usize| Some(u16::from_le_bytes(bitmap.get(at..at + 2)?.try_into().ok()?));
    const PLAIN_HEAD: u32 = 40;
    const MASKS: u32 = 3;
    let head = number(0)?;
    if head < PLAIN_HEAD {
        return None;
    }
    let (bits, packed, colours) = (half(14)?, number(16)?, number(32)?);
    let masks = if head == PLAIN_HEAD && packed == MASKS {
        12
    } else {
        0
    };
    let palette = match (colours, bits) {
        (0, 1..=8) => 4 << bits,
        (0, _) => 0,
        (colours, _) => colours.checked_mul(4)?,
    };
    let start = 14 + head.checked_add(masks)?.checked_add(palette)?;
    let size = 14 + u32::try_from(bitmap.len()).ok()?;
    if start >= size {
        return None;
    }
    let mut file = Vec::with_capacity(size as usize);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&size.to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&start.to_le_bytes());
    file.extend_from_slice(bitmap);
    Some(file)
}

/// The picture on white, for programs that know nothing of transparency.
pub(super) fn plain_bitmap(picture: &crate::Picture) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(40 + picture.pixels.len());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&picture.width.to_le_bytes());
    bytes.extend_from_slice(&picture.height.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 24]);
    for row in picture
        .pixels
        .chunks_exact(picture.width as usize * 4)
        .rev()
    {
        for pixel in row.as_chunks::<4>().0 {
            let white = 255 - pixel[3];
            bytes.extend(pixel[..3].iter().map(|part| part.saturating_add(white)));
            bytes.push(0);
        }
    }
    bytes
}

/// The list Explorer and all other programs use for files.
pub(super) fn file_list(files: &[PathBuf]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    const HEAD: u32 = 20;
    let mut bytes = HEAD.to_le_bytes().to_vec();
    bytes.extend_from_slice(&[0; 12]);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    let letters = files
        .iter()
        .flat_map(|file| file.as_os_str().encode_wide().chain([0]))
        .chain([0]);
    bytes.extend(letters.flat_map(u16::to_le_bytes));
    bytes
}

pub(super) fn files_in(bytes: &[u8]) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let number = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    };
    let (Some(start), Some(1..)) = (number(0), number(16)) else {
        return Vec::new();
    };
    let letters: Vec<u16> = bytes
        .get(start as usize..)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|two| u16::from_le_bytes([two[0], two[1]]))
        .collect();
    let names = letters
        .split(|letter| *letter == 0)
        .take_while(|name| !name.is_empty());
    names
        .map(|name| std::ffi::OsString::from_wide(name).into())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Picture;
    use crate::pump::Apartment;

    #[test]
    fn files_survive_the_way_through_the_clipboard() {
        let files = [
            PathBuf::from(r"C:\관찰 기록\토마토 잎.jpg"),
            PathBuf::from(r"D:\b"),
        ];
        assert_eq!(files_in(&file_list(&files)), files);
        assert!(files_in(&[]).is_empty());
        assert!(files_in(&[255; 24]).is_empty());
    }

    #[test]
    fn a_picture_survives_the_way_through_the_clipboard() {
        let _com = Apartment::many();
        let pixels: Vec<u8> = (0..24u8)
            .map(|index| if index % 4 == 3 { 255 } else { index * 9 })
            .collect();
        let picture = Picture {
            width: 3,
            height: 2,
            pixels: pixels.into(),
        };
        let file = bitmap_file(&plain_bitmap(&picture)).unwrap();
        assert_eq!(Picture::decode(&file, 100).unwrap(), picture);
    }

    #[test]
    fn transparent_places_become_white() {
        let picture = Picture {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 0].into(),
        };
        assert_eq!(plain_bitmap(&picture)[40..43], [255, 255, 255]);
    }

    #[test]
    fn broken_pictures_are_refused() {
        assert!(bitmap_file(&[]).is_none());
        assert!(bitmap_file(&[40, 0, 0, 0]).is_none());
        assert!(bitmap_file(&[255; 60]).is_none());
        let mut endless = vec![0u8; 60];
        endless[0] = 40;
        endless[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(bitmap_file(&endless).is_none());
    }
}
