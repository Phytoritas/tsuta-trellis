//! What was opened from the line lately and how often.

use crate::index::{Wide, same_path};

/// A use counts half after two weeks.
const HALF: f32 = 14.0 * 86_400.0;
const KEPT: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Use {
    pub path: Wide,
    pub weight: f32,
    pub time: u32,
}

#[derive(Debug, Default)]
pub(crate) struct Recent {
    pub uses: Vec<Use>,
}

impl Use {
    pub fn weight_at(&self, now: u32) -> f32 {
        self.weight * 0.5f32.powf(now.saturating_sub(self.time) as f32 / HALF)
    }
}

impl Recent {
    pub fn add(&mut self, path: &[u16], now: u32) {
        match self
            .uses
            .iter_mut()
            .find(|known| same_path(&known.path, path))
        {
            Some(known) => {
                known.weight = known.weight_at(now) + 1.0;
                known.time = now;
            }
            None => self.uses.push(Use {
                path: path.to_vec(),
                weight: 1.0,
                time: now,
            }),
        }
        if self.uses.len() > KEPT {
            self.uses
                .sort_by(|a, b| b.weight_at(now).total_cmp(&a.weight_at(now)));
            self.uses.truncate(KEPT);
        }
    }

    pub fn write(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        for known in &self.uses {
            bytes.extend((known.path.len() as u32).to_le_bytes());
            bytes.extend(known.path.iter().flat_map(|unit| unit.to_le_bytes()));
            bytes.extend(known.weight.to_le_bytes());
            bytes.extend(known.time.to_le_bytes());
        }
        bytes
    }

    pub fn read(bytes: &[u8]) -> Option<Recent> {
        fn four(rest: &mut &[u8]) -> Option<[u8; 4]> {
            let (four, after) = rest.split_first_chunk::<4>()?;
            *rest = after;
            Some(*four)
        }
        let mut uses = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let length = u32::from_le_bytes(four(&mut rest)?) as usize * 2;
            let path = rest.get(..length)?;
            rest = &rest[length..];
            let path = path
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&two| u16::from_le_bytes(two))
                .collect();
            let weight = f32::from_le_bytes(four(&mut rest)?);
            uses.push(Use {
                path,
                weight,
                time: u32::from_le_bytes(four(&mut rest)?),
            });
        }
        Some(Recent { uses })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_fade_and_come_back_from_bytes() {
        let mut recent = Recent::default();
        let path = |name: &str| name.encode_utf16().collect::<Wide>();
        recent.add(&path("C:\\a"), 1000);
        recent.add(&path("c:\\A"), 1000);
        recent.add(&path("C:\\b"), 1000);
        assert_eq!(recent.uses.len(), 2);
        assert_eq!(recent.uses[0].weight, 2.0);
        assert!((recent.uses[0].weight_at(1000 + 14 * 86_400) - 1.0).abs() < 0.001);
        let bytes = recent.write();
        assert_eq!(
            Recent::read(&bytes).map(|read| read.uses),
            Some(recent.uses)
        );
        assert!(Recent::read(&bytes[..bytes.len() - 1]).is_none());
    }
}
