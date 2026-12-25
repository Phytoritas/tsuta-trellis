//! A folder like people have them, the same on every run. Prose, tables, code and pictures.
use std::{fmt::Write, fs, path::Path};

pub struct Dice(u64);
impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0xd15e_a5e5_abad_1dea)
    }
    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, end: usize) -> usize {
        (self.roll() >> 11) as usize % end
    }
}

const WORDS: &[&str] = &[
    "the",
    "leaf",
    "of",
    "tomato",
    "and",
    "stem",
    "water",
    "in",
    "light",
    "measured",
    "growth",
    "a",
    "root",
    "during",
    "which",
    "temperature",
    "day",
    "night",
    "truss",
    "fruit",
    "with",
    "sensor",
    "greenhouse",
    "each",
    "plant",
    "was",
    "higher",
    "than",
    "control",
    "week",
    "after",
    "이",
    "온실",
    "잎의",
    "온도를",
    "매일",
    "기록한",
    "뒤",
    "줄기",
    "지름과",
    "함께",
    "비교하였다",
    "토마토",
    "수확량은",
    "빛의",
    "세기에",
    "따라",
    "달라졌다",
];

fn prose(dice: &mut Dice, size: usize) -> Vec<u8> {
    let mut text = String::with_capacity(size + 32);
    while text.len() < size {
        // Common words come more often, as in a language.
        let pick = dice.below(WORDS.len()).min(dice.below(WORDS.len()));
        text.push_str(WORDS[pick]);
        text.push_str(match dice.below(14) {
            0 => ". ",
            1 => ", ",
            2 => ".\r\n",
            _ => " ",
        });
    }
    text.into_bytes()
}

fn table(dice: &mut Dice, size: usize) -> Vec<u8> {
    let mut text = String::from("time,leaf_temperature,vpd,par,sap_flow\r\n");
    let mut minute = dice.below(1440);
    while text.len() < size {
        minute += 10;
        let _ = write!(
            text,
            "2026-12-{:02} {:02}:{:02},{}.{:02},{}.{:03},{},{}.{:02}\r\n",
            minute / 1440 % 28 + 1,
            minute / 60 % 24,
            minute % 60,
            18 + dice.below(12),
            dice.below(100),
            dice.below(3),
            dice.below(1000),
            dice.below(1200),
            dice.below(90),
            dice.below(100)
        );
    }
    text.into_bytes()
}

fn code(dice: &mut Dice, size: usize) -> Vec<u8> {
    let mut text = String::new();
    while text.len() < size {
        let name = WORDS[dice.below(31)];
        let other = WORDS[dice.below(31)];
        let _ = write!(
            text,
            "  \"{name}_{}\": {{\n    \"value\": {},\n    \"unit\": \"{other}\",\n    \"valid\": {}\n  }},\n",
            dice.below(900),
            dice.below(1_000_000),
            dice.below(2) == 0
        );
    }
    text.into_bytes()
}

fn picture(dice: &mut Dice, size: usize) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0];
    while bytes.len() < size {
        bytes.extend_from_slice(&dice.roll().to_le_bytes());
    }
    bytes
}

/// About `count` × 32 KiB in 50 folders, a quarter of the files being pictures.
pub fn fill(root: &Path, count: usize) -> u64 {
    let mut dice = Dice::new(1);
    let mut total = 0;
    for index in 0..count {
        let folder = root.join(format!("{:02} 관찰 기록", index % 50));
        fs::create_dir_all(&folder).unwrap();
        // Many small ones and a few up to 200 KiB, 32 KiB on average.
        let size = match dice.below(10) {
            0..4 => 1024 + dice.below(8 * 1024),
            4..9 => 16 * 1024 + dice.below(32 * 1024),
            _ => 80 * 1024 + dice.below(128 * 1024),
        };
        let (bytes, ending) = match dice.below(20) {
            0..7 => (prose(&mut dice, size), "txt"),
            7..12 => (table(&mut dice, size), "csv"),
            12..15 => (code(&mut dice, size), "json"),
            _ => (picture(&mut dice, size), "jpg"),
        };
        total += bytes.len() as u64;
        fs::write(folder.join(format!("{index:05}.{ending}")), bytes).unwrap();
    }
    total
}
