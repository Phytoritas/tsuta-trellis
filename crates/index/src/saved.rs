//! The index as one file.
//!
//! A head with lengths and a check sum, then the columns of the index as they lie in memory, then a
//! tail with what was used lately and the bookmarks of the sources. A new file is written next to
//! the old one and takes its place at once. The small tail alone is written in place.

use crate::{index::Index, recent::Recent};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

/// Changes with every change of the layout or of how names become keys.
const VERSION: u32 = 2;
const MAGIC: [u8; 8] = *b"TsutaIdx";
const HEAD: usize = 48;
/// Length and check sum in front of the tail.
const TAIL_HEAD: usize = 16;
/// No sound file comes near this.
const LARGEST: u64 = 1 << 32;

/// Numbers without padding whose every pattern of bits is valid.
trait Plain: Copy + Default {}
impl Plain for u8 {}
impl Plain for u32 {}
impl Plain for u64 {}

fn bytes_of<T: Plain>(column: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(column.as_ptr().cast(), size_of_val(column)) }
}

fn bytes_of_mut<T: Plain>(column: &mut [T]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(column.as_mut_ptr().cast(), size_of_val(column)) }
}

/// A quick check sum over four lanes of eight bytes.
fn check(bytes: &[u8], seed: u64) -> u64 {
    const TURN: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut lanes = [seed, seed ^ TURN, seed.rotate_left(17), !seed];
    let (blocks, rest) = bytes.as_chunks::<32>();
    for block in blocks {
        for (lane, eight) in lanes.iter_mut().zip(block.as_chunks::<8>().0) {
            *lane = (lane.rotate_left(29) ^ u64::from_le_bytes(*eight)).wrapping_mul(TURN);
        }
    }
    let mut sum = bytes.len() as u64;
    for lane in lanes {
        sum = (sum.rotate_left(29) ^ lane).wrapping_mul(TURN);
    }
    for &byte in rest {
        sum = (sum.rotate_left(9) ^ u64::from(byte)).wrapping_mul(TURN);
    }
    sum ^ sum >> 31
}

fn columns(index: &Index) -> [&[u8]; 9] {
    [
        bytes_of(&index.names),
        bytes_of(&index.begin),
        bytes_of(&index.parent),
        bytes_of(&index.size),
        bytes_of(&index.time),
        bytes_of(&index.bits),
        bytes_of(&index.table),
        &index.length,
        &index.about,
    ]
}

/// Where a file ends its index, and the head by which it is known again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    head: [u8; HEAD],
    end: u64,
}

impl Place {
    fn number(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.head[at..at + 8].try_into().unwrap_or_default())
    }

    /// The sum over the index, which a tail has to fit as well.
    fn sum(&self) -> u64 {
        self.number(32)
    }
}

/// Uses and bookmarks as bytes.
pub(crate) fn tail(recent: &Recent, bookmarks: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let uses = recent.write();
    let mut tail = (uses.len() as u32).to_le_bytes().to_vec();
    tail.extend(uses);
    for (source, bookmark) in bookmarks {
        tail.extend(source.to_le_bytes());
        tail.extend((bookmark.len() as u32).to_le_bytes());
        tail.extend(bookmark);
    }
    tail
}

fn read_tail(tail: &[u8], loaded: &mut Loaded) -> Option<()> {
    fn four(rest: &mut &[u8]) -> Option<u32> {
        let (four, after) = rest.split_first_chunk::<4>()?;
        *rest = after;
        Some(u32::from_le_bytes(*four))
    }
    let mut rest = tail;
    let length = four(&mut rest)? as usize;
    let (uses, mut rest) = rest.split_at_checked(length)?;
    loaded.recent = Recent::read(uses)?;
    while !rest.is_empty() {
        let source = four(&mut rest)?;
        let length = four(&mut rest)? as usize;
        let (bookmark, after) = rest.split_at_checked(length)?;
        loaded.bookmarks.push((source, bookmark.to_vec()));
        rest = after;
    }
    Some(())
}

fn with_head(tail: &[u8], sum: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(TAIL_HEAD + tail.len());
    bytes.extend((tail.len() as u64).to_le_bytes());
    bytes.extend(check(tail, sum).to_le_bytes());
    bytes.extend(tail);
    bytes
}

/// Writes an index without gaps.
pub(crate) fn save(file: &Path, index: &Index, tail: &[u8]) -> std::io::Result<Place> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let fresh = file.with_extension("new");
    let mut out = File::create(&fresh)?;
    let columns = columns(index);
    let sum = columns.iter().fold(0, |sum, column| check(column, sum));
    let mut head = [0; HEAD];
    head[..8].copy_from_slice(&MAGIC);
    head[8..12].copy_from_slice(&VERSION.to_le_bytes());
    head[12..16].copy_from_slice(&(index.len() as u32).to_le_bytes());
    head[16..24].copy_from_slice(&(index.names.len() as u64).to_le_bytes());
    head[24..32].copy_from_slice(&(index.table.len() as u64).to_le_bytes());
    head[32..40].copy_from_slice(&sum.to_le_bytes());
    let own = check(&head[..40], 0);
    head[40..].copy_from_slice(&own.to_le_bytes());
    let end = (HEAD + columns.iter().map(|column| column.len()).sum::<usize>()) as u64;
    let written = (|| {
        out.write_all(&head)?;
        for column in columns {
            out.write_all(column)?;
        }
        out.write_all(&with_head(tail, sum))?;
        out.sync_data()
    })();
    drop(out);
    let result = written.and_then(|()| std::fs::rename(&fresh, file));
    if result.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    result.map(|()| Place { head, end })
}

/// Writes only the tail, for an index that has not changed since the file was made.
pub(crate) fn save_tail(file: &Path, place: &Place, tail: &[u8]) -> std::io::Result<()> {
    let mut file = File::options().read(true).write(true).open(file)?;
    let mut head = [0; HEAD];
    file.read_exact(&mut head)?;
    if head != place.head {
        // Somebody else has replaced the file.
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let bytes = with_head(tail, place.sum());
    file.seek(SeekFrom::Start(place.end))?;
    file.write_all(&bytes)?;
    file.set_len(place.end + bytes.len() as u64)?;
    file.sync_data()
}

/// What could be read. Uses outlive a damaged index, but bookmarks do not, because they stand for
/// what the index holds.
#[derive(Default)]
pub(crate) struct Loaded {
    pub index: Option<Index>,
    pub recent: Recent,
    pub bookmarks: Vec<(u32, Vec<u8>)>,
    pub place: Option<Place>,
}

pub(crate) fn load(file: &Path) -> Loaded {
    let mut loaded = Loaded::default();
    // Every failure means the same, that part has to be made again.
    let _ = read(file, &mut loaded);
    if loaded.index.is_none() {
        loaded.bookmarks.clear();
        loaded.place = None;
    }
    loaded
}

fn read(file: &Path, loaded: &mut Loaded) -> Option<()> {
    let mut file = File::open(file).ok()?;
    let size = file.metadata().ok()?.len();
    let mut place = Place {
        head: [0; HEAD],
        end: 0,
    };
    file.read_exact(&mut place.head).ok()?;
    if place.head[..8] != MAGIC
        || place.number(8) as u32 != VERSION
        || place.number(40) != check(&place.head[..40], 0)
    {
        return None;
    }
    let count = place.number(8) >> 32;
    let (names, table) = (place.number(16), place.number(24));
    place.end = HEAD as u64 + names + table * 4 + count * 26;
    if size < place.end || size > LARGEST {
        return None;
    }
    let mut sum = 0;
    let mut index = Index::new();
    column(&mut file, &mut index.names, names, &mut sum)?;
    column(&mut file, &mut index.begin, count, &mut sum)?;
    column(&mut file, &mut index.parent, count, &mut sum)?;
    column(&mut file, &mut index.size, count, &mut sum)?;
    column(&mut file, &mut index.time, count, &mut sum)?;
    column(&mut file, &mut index.bits, count, &mut sum)?;
    column(&mut file, &mut index.table, table, &mut sum)?;
    column(&mut file, &mut index.length, count, &mut sum)?;
    column(&mut file, &mut index.about, count, &mut sum)?;
    if sum == place.sum() && index.is_sound() {
        index.read_roots();
        loaded.index = Some(index);
        loaded.place = Some(place);
    }
    let mut rest = Vec::new();
    file.read_to_end(&mut rest).ok()?;
    let (head, tail) = rest.split_at_checked(TAIL_HEAD)?;
    let length = (tail.len() as u64).to_le_bytes();
    if head[..8] == length && head[8..] == check(tail, place.sum()).to_le_bytes() {
        read_tail(tail, loaded)?;
    }
    Some(())
}

fn column<T: Plain>(file: &mut File, column: &mut Vec<T>, count: u64, sum: &mut u64) -> Option<()> {
    *column = vec![T::default(); count as usize];
    file.read_exact(bytes_of_mut(column)).ok()?;
    *sum = check(bytes_of(column), *sum);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn damage_anywhere_is_noticed() {
        let folder = Folder::new("saved");
        let path = folder.path().join("index");
        let mut index = Index::new();
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let root = index.put_root(&["Home"], &wide("C:\\Home"), 0);
        for number in 0..500 {
            index.put(
                root,
                &wide(&format!("파일 Number {number}.txt")),
                false,
                number,
                7,
            );
        }
        let mut recent = Recent::default();
        recent.add(&wide("C:\\Home\\파일 Number 3.txt"), 5);
        let place = save(
            &path,
            &index.compact(),
            &tail(&Recent::default(), &[(2, vec![9])]),
        )
        .ok();
        let uses = tail(&recent, &[(0, vec![1, 2, 3]), (7, Vec::new())]);
        assert!(save_tail(&path, &place.expect("the saved index"), &uses).is_ok());
        let loaded = load(&path);
        assert_eq!(loaded.recent.uses, recent.uses);
        assert_eq!(loaded.bookmarks, [(0, vec![1, 2, 3]), (7, Vec::new())]);
        assert_eq!(loaded.place, place);
        let read = loaded.index.map(|index| (index.count(), index.path(77)));
        assert_eq!(read, Some((501, index.path(77))));

        let whole = std::fs::read(&path).unwrap_or_default();
        let end = place.map_or(0, |place| place.end as usize);
        for at in (0..whole.len())
            .step_by(whole.len() / 97)
            .chain(end..whole.len())
        {
            let mut bytes = whole.clone();
            bytes[at] ^= 0x10;
            assert!(std::fs::write(&path, &bytes).is_ok());
            let loaded = load(&path);
            assert_eq!(loaded.index.is_none(), at < end, "{at}");
            assert!(loaded.bookmarks.is_empty(), "{at}");
            assert_eq!(
                loaded.recent.uses.is_empty(),
                at < HEAD || at >= end,
                "{at}"
            );
        }
        let other = Index::new().compact();
        assert!(save(&path, &other, &uses).is_ok());
        assert!(place.is_some_and(|place| save_tail(&path, &place, &uses).is_err()));
        assert!(std::fs::write(&path, &whole[..whole.len() / 2]).is_ok());
        assert!(load(&path).index.is_none());
        assert!(load(&folder.path().join("missing")).index.is_none());
    }
}
