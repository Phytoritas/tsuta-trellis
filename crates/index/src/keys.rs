//! Names as the keys that type them, one byte per key.
//!
//! A Korean syllable becomes its two to five keys, Latin letters become lower case and wide forms
//! become narrow. A half-typed syllable is then an ordinary part of the finished one, and a word
//! typed in the wrong keyboard layout differs by a fixed table. Most names can be put back together
//! from their keys, so the index stores the keys and, where needed, a short remainder.

use windows::Win32::Globalization::{NormalizationC, NormalizeString};

/// Stands between the names of an entry that has several.
pub(crate) const NEXT_NAME: u8 = 0x1f;

const LEADS: usize = 19;
const FIRST_LEAD: u8 = b'A';
const LAST_LEAD: u8 = FIRST_LEAD + LEADS as u8 - 1;
const LAST_VOWEL: u8 = 14;

/// The vowels that have a key, as numbers of the Unicode order.
const VOWEL_KEYS: [u8; 14] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 17, 18, 20];

/// Keys of the 21 vowels in Unicode order. The second is 0 for simple ones.
const VOWELS: [[u8; 2]; 21] = [
    [1, 0],
    [2, 0],
    [3, 0],
    [4, 0],
    [5, 0],
    [6, 0],
    [7, 0],
    [8, 0],
    [9, 0],
    [9, 1],
    [9, 2],
    [9, 14],
    [10, 0],
    [11, 0],
    [11, 5],
    [11, 6],
    [11, 14],
    [12, 0],
    [13, 0],
    [13, 14],
    [14, 0],
];

/// Keys of the 28 endings in Unicode order, A for ㄱ to S for ㅎ.
const ENDINGS: [&[u8]; 28] = [
    b"", b"A", b"B", b"AJ", b"C", b"CM", b"CS", b"D", b"F", b"FA", b"FG", b"FH", b"FJ", b"FQ",
    b"FR", b"FS", b"G", b"H", b"HJ", b"J", b"K", b"L", b"M", b"O", b"P", b"Q", b"R", b"S",
];

/// Keys of the letters U+3131 to U+314E that stand alone.
const ALONE: [&[u8]; 30] = [
    b"A", b"B", b"AJ", b"C", b"CM", b"CS", b"D", b"E", b"F", b"FA", b"FG", b"FH", b"FJ", b"FQ",
    b"FR", b"FS", b"G", b"H", b"I", b"HJ", b"J", b"K", b"L", b"M", b"N", b"O", b"P", b"Q", b"R",
    b"S",
];

/// The Korean key under each Latin letter, plain and with Shift.
const PLAIN: &[u8; 26] = b"G\x0cOLDFS\x09\x03\x05\x01\x0e\x0d\x0b\x02\x06HACJ\x07RMQ\x0aP";

pub(crate) fn is_lead(key: u8) -> bool {
    (FIRST_LEAD..=LAST_LEAD).contains(&key)
}

pub(crate) fn is_vowel(key: u8) -> bool {
    (1..=LAST_VOWEL).contains(&key)
}

/// What may be left out or added between words.
pub(crate) const GAPS: [u8; 3] = *b" _-";

pub(crate) fn is_gap(key: u8) -> bool {
    GAPS.contains(&key)
}

/// How a name is put back together from its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Rest {
    /// The keys are enough.
    Nothing,
    /// One bit for each Latin letter tells which were capitals.
    Capitals,
    /// The name itself follows.
    Name,
    /// The shown name, [`NEXT_NAME`] and what opens the entry follow.
    Label,
}

impl Rest {
    pub(crate) fn from_number(number: u8) -> Rest {
        match number & 3 {
            0 => Rest::Nothing,
            1 => Rest::Capitals,
            2 => Rest::Name,
            _ => Rest::Label,
        }
    }
}

/// Buffers that are used again for one name after the other.
#[derive(Default)]
pub(crate) struct Coded {
    pub keys: Vec<u8>,
    pub rest: Vec<u8>,
    pub how: Option<Rest>,
}

impl Coded {
    pub fn set(&mut self, name: &[u16]) -> Rest {
        self.keys.clear();
        self.rest.clear();
        let how = self.fold(name);
        match how {
            Rest::Capitals => {
                let mut letters = 0;
                for &unit in name {
                    if unit < 128 && (unit as u8).is_ascii_alphabetic() {
                        if letters % 8 == 0 {
                            self.rest.push(0);
                        }
                        if (unit as u8).is_ascii_uppercase()
                            && let Some(last) = self.rest.last_mut()
                        {
                            *last |= 1 << (letters % 8);
                        }
                        letters += 1;
                    }
                }
            }
            Rest::Name => push_wide(name, &mut self.rest),
            Rest::Nothing | Rest::Label => {}
        }
        self.how = Some(how);
        how
    }

    /// An entry with several names, of which the first is shown, and something else that opens it.
    pub fn set_label(&mut self, names: &[&str], opens: &[u16]) {
        self.keys.clear();
        self.rest.clear();
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                self.keys.push(NEXT_NAME);
            }
            self.fold(&name.encode_utf16().collect::<Vec<_>>());
        }
        self.rest.extend(names.first().unwrap_or(&"").bytes());
        self.rest.push(NEXT_NAME);
        push_wide(opens, &mut self.rest);
        self.how = Some(Rest::Label);
    }

    fn fold(&mut self, name: &[u16]) -> Rest {
        let mut how = Rest::Nothing;
        for (index, &unit) in name.iter().enumerate() {
            match unit {
                0x41..=0x5a => {
                    self.keys.push(unit as u8 + 32);
                    how = Rest::Capitals;
                }
                0x20..=0x7e => self.keys.push(unit as u8),
                0xac00..=0xd7a3 => push_syllable(unit, &mut self.keys),
                _ => {
                    if self.fold_rare(&name[index..]) {
                        how = Rest::Name;
                    } else if name[index..]
                        .iter()
                        .any(|&unit| matches!(unit, 0x41..=0x5a))
                    {
                        how = Rest::Capitals;
                    }
                    break;
                }
            }
        }
        how
    }

    /// Everything after the first letter that is neither ASCII nor a syllable. Tells whether the
    /// keys alone lose something.
    fn fold_rare(&mut self, name: &[u16]) -> bool {
        let composed;
        let mut lossy = false;
        let mut name = name;
        let in_pieces =
            |unit: &u16| matches!(unit, 0x300..=0x36f | 0x1100..=0x11ff | 0x3099 | 0x309a);
        if name.iter().any(in_pieces) {
            composed = compose_pieces(name);
            name = &composed;
            lossy = true;
        }
        let mut bytes = [0; 4];
        for letter in char::decode_utf16(name.iter().copied()) {
            let Ok(letter) = letter else {
                self.keys.push(b'?');
                lossy = true;
                continue;
            };
            match letter {
                'A'..='Z' => self.keys.push(letter as u8 + 32),
                ' '..='~' => self.keys.push(letter as u8),
                '가'..='힣' => push_syllable(letter as u16, &mut self.keys),
                'ㄱ'..='ㅎ' => {
                    self.keys.extend(ALONE[letter as usize - 'ㄱ' as usize]);
                    lossy = true;
                }
                'ㅏ'..='ㅣ' => {
                    push_vowel(letter as usize - 'ㅏ' as usize, &mut self.keys);
                    lossy = true;
                }
                '\u{ff01}'..='\u{ff5e}' => {
                    let narrow = (letter as u32 - 0xfee0) as u8;
                    self.keys.push(narrow.to_ascii_lowercase());
                    lossy = true;
                }
                '\u{3000}' | '\u{a0}' => {
                    self.keys.push(b' ');
                    lossy = true;
                }
                '\0'..='\u{7f}' => {
                    self.keys.push(b'?');
                    lossy = true;
                }
                _ => {
                    for lower in letter.to_lowercase() {
                        lossy |= lower != letter;
                        self.keys.extend(lower.encode_utf8(&mut bytes).bytes());
                    }
                }
            }
        }
        lossy
    }
}

/// The keys of a text.
pub(crate) fn keys_of(text: &str) -> Vec<u8> {
    let mut coded = Coded::default();
    coded.fold(&text.encode_utf16().collect::<Vec<_>>());
    coded.keys
}

fn push_syllable(unit: u16, keys: &mut Vec<u8>) {
    let index = usize::from(unit - 0xac00);
    keys.push(FIRST_LEAD + (index / 588) as u8);
    push_vowel(index % 588 / 28, keys);
    keys.extend(ENDINGS[index % 28]);
}

fn push_vowel(index: usize, keys: &mut Vec<u8>) {
    let [first, second] = VOWELS[index];
    keys.push(first);
    if second != 0 {
        keys.push(second);
    }
}

/// Names from macOS store syllables and accents in pieces.
fn compose_pieces(name: &[u16]) -> Vec<u16> {
    let mut whole = vec![0; name.len() * 3 + 8];
    let length = unsafe { NormalizeString(NormalizationC, name, Some(&mut whole)) };
    if length <= 0 {
        return name.to_vec();
    }
    whole.truncate(length as usize);
    whole
}

/// Unpaired surrogates are allowed in file names, so they are written like any other unit.
fn push_wide(name: &[u16], bytes: &mut Vec<u8>) {
    let mut buffer = [0; 4];
    for letter in char::decode_utf16(name.iter().copied()) {
        match letter {
            Ok(letter) => bytes.extend(letter.encode_utf8(&mut buffer).bytes()),
            Err(lone) => {
                let unit = lone.unpaired_surrogate();
                bytes.extend([
                    0xe0 | (unit >> 12) as u8,
                    0x80 | (unit >> 6 & 0x3f) as u8,
                    0x80 | (unit & 0x3f) as u8,
                ]);
            }
        }
    }
}

/// The reverse of [`push_wide`].
pub(crate) fn wide(bytes: &[u8], name: &mut Vec<u16>) {
    let mut at = 0;
    while at < bytes.len() {
        at += push_letter(&bytes[at..], name);
    }
}

/// Appends the letter at the start of the bytes and returns how many it took.
fn push_letter(bytes: &[u8], name: &mut Vec<u16>) -> usize {
    let next = |index: usize| u32::from(bytes.get(index).copied().unwrap_or(0) & 0x3f);
    let first = u32::from(bytes[0]);
    let (code, length) = match first {
        0..=0x7f => (first, 1),
        0x80..=0xdf => ((first & 0x1f) << 6 | next(1), 2),
        0xe0..=0xef => ((first & 0xf) << 12 | next(1) << 6 | next(2), 3),
        _ => (
            (first & 7) << 18 | next(1) << 12 | next(2) << 6 | next(3),
            4,
        ),
    };
    if code < 0x10000 {
        name.push(code as u16);
    } else {
        name.push((0xd800 + ((code - 0x10000) >> 10)) as u16);
        name.push((0xdc00 + (code & 0x3ff)) as u16);
    }
    length
}

/// Puts a name together again.
pub(crate) fn restore(keys: &[u8], rest: &[u8], how: Rest) -> Vec<u16> {
    let mut name = Vec::with_capacity(keys.len());
    match how {
        Rest::Nothing => syllables(keys, &mut name),
        Rest::Capitals => {
            syllables(keys, &mut name);
            let mut letters = 0;
            for unit in &mut name {
                if matches!(unit, 0x61..=0x7a) {
                    if rest
                        .get(letters / 8)
                        .is_some_and(|bits| bits >> (letters % 8) & 1 == 1)
                    {
                        *unit -= 32;
                    }
                    letters += 1;
                }
            }
        }
        Rest::Name => wide(rest, &mut name),
        Rest::Label => {
            let end = rest
                .iter()
                .position(|&byte| byte == NEXT_NAME)
                .unwrap_or(rest.len());
            wide(&rest[..end], &mut name);
        }
    }
    name
}

/// Joins keys into syllables the way an input method does.
fn syllables(keys: &[u8], name: &mut Vec<u16>) {
    let vowel = |at: usize| keys.get(at).is_some_and(|&key| is_vowel(key));
    let lead = |at: usize| keys.get(at).is_some_and(|&key| is_lead(key));
    let mut at = 0;
    while at < keys.len() {
        let key = keys[at];
        if is_lead(key) && vowel(at + 1) {
            let (middle, length) = joined_vowel(keys, at + 1);
            at += 1 + length;
            let mut run = 0;
            while run < 3 && lead(at + run) {
                run += 1;
            }
            // The last consonant in front of a vowel begins the next syllable.
            let ending = if vowel(at + run) {
                run.saturating_sub(1)
            } else {
                run
            }
            .min(2);
            let (ending, taken) = (0..=ending)
                .rev()
                .find_map(|taken| {
                    let index = ENDINGS
                        .iter()
                        .position(|keyed| *keyed == &keys[at..at + taken])?;
                    Some((index, taken))
                })
                .unwrap_or((0, 0));
            at += taken;
            let index = usize::from(key - FIRST_LEAD) * 588 + middle * 28 + ending;
            name.push(0xac00 + index as u16);
        } else if is_lead(key) {
            let alone = ALONE.iter().position(|keyed| *keyed == [key]).unwrap_or(0);
            name.push(0x3131 + alone as u16);
            at += 1;
        } else if is_vowel(key) {
            let (vowel, length) = joined_vowel(keys, at);
            name.push(0x314f + vowel as u16);
            at += length;
        } else {
            at += push_letter(&keys[at..], name);
        }
    }
}

/// Number of the vowel at a place, and how many keys it takes.
fn joined_vowel(keys: &[u8], at: usize) -> (usize, usize) {
    if let Some(&second) = keys.get(at + 1)
        && is_vowel(second)
        && let Some(index) = VOWELS.iter().position(|&pair| pair == [keys[at], second])
    {
        return (index, 2);
    }
    (usize::from(VOWEL_KEYS[usize::from(keys[at]) - 1]), 1)
}

/// The same keys pressed with the other keyboard layout. None when there is no letter in it.
pub(crate) fn other_layout(text: &str) -> Option<String> {
    let latin = text.bytes().filter(u8::is_ascii_alphabetic).count();
    let korean = |letter: char| matches!(letter, '가'..='힣' | 'ㄱ'..='ㅣ');
    if latin > 0 && !text.chars().any(korean) {
        let capitals = text
            .bytes()
            .filter(u8::is_ascii_alphabetic)
            .all(|key| key.is_ascii_uppercase());
        let mut keys = Vec::with_capacity(text.len());
        for letter in text.chars() {
            match letter {
                'Q' if !capitals => keys.push(b'I'),
                'W' if !capitals => keys.push(b'N'),
                'E' if !capitals => keys.push(b'E'),
                'R' if !capitals => keys.push(b'B'),
                'T' if !capitals => keys.push(b'K'),
                'O' if !capitals => keys.push(4),
                'P' if !capitals => keys.push(8),
                'a'..='z' | 'A'..='Z' => {
                    keys.push(PLAIN[usize::from(letter.to_ascii_lowercase() as u8 - b'a')]);
                }
                _ => {
                    keys.extend(letter.encode_utf8(&mut [0; 4]).bytes());
                }
            }
        }
        let mut name = Vec::with_capacity(keys.len());
        syllables(&keys, &mut name);
        return Some(String::from_utf16_lossy(&name));
    }
    if latin == 0 && text.chars().any(korean) {
        let mut typed = String::new();
        for letter in text.chars() {
            if !korean(letter) {
                typed.push(letter);
                continue;
            }
            for key in keys_of(letter.encode_utf8(&mut [0; 4])) {
                typed.push(match key {
                    b'I' => 'q',
                    b'N' => 'w',
                    b'E' => 'e',
                    b'B' => 'r',
                    b'K' => 't',
                    4 => 'o',
                    8 => 'p',
                    _ => {
                        let index = PLAIN.iter().position(|&plain| plain == key).unwrap_or(0);
                        (b'a' + index as u8) as char
                    }
                });
            }
        }
        return Some(typed);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(name: &[u16]) -> Rest {
        let mut coded = Coded::default();
        let how = coded.set(name);
        assert_eq!(restore(&coded.keys, &coded.rest, how), name);
        how
    }

    fn typed(name: &str) -> Rest {
        there_and_back(&name.encode_utf16().collect::<Vec<_>>())
    }

    #[test]
    fn every_syllable_comes_back() {
        for unit in 0xac00..=0xd7a3 {
            there_and_back(&[unit]);
            there_and_back(&[unit, 0xac00, unit, 0xb2ed, b'a'.into(), unit]);
        }
    }

    #[test]
    fn names_come_back() {
        assert_eq!(typed("온실 사진 (3).jpg"), Rest::Nothing);
        assert_eq!(typed("Report of 온실 FINAL v2.DOCX"), Rest::Capitals);
        assert_eq!(typed("日本語のファイル.txt"), Rest::Nothing);
        assert_eq!(typed("日本語 Notes.txt"), Rest::Capitals);
        assert_eq!(typed("ㅋㅋㅋ 과ㅏ.png"), Rest::Name);
        assert_eq!(typed("Ｗｉｄｅ　Name.txt"), Rest::Name);
        assert_eq!(typed("Élan Vital.pdf"), Rest::Name);
        assert_eq!(
            typed("\u{110b}\u{1169}\u{11ab}\u{1109}\u{1175}\u{11af}.txt"),
            Rest::Name
        );
        assert_eq!(typed("🌱 새싹.md"), Rest::Nothing);
        assert_eq!(there_and_back(&[0xd83c, 0x61, 0xdf31, 0x41]), Rest::Name);
        assert_eq!(there_and_back(&[]), Rest::Nothing);
    }

    #[test]
    fn pieces_and_wide_forms_have_the_same_keys() {
        assert_eq!(keys_of("\u{110b}\u{1169}\u{11ab}"), keys_of("온"));
        assert_eq!(keys_of("ＡＢＣ　１"), keys_of("abc 1"));
        assert_eq!(keys_of("ㄳ"), keys_of("ㄱㅅ"));
    }

    #[test]
    fn the_other_layout_goes_both_ways() {
        for (latin, korean) in [
            ("dhstlf", "온실"),
            ("xhakxh", "토마토"),
            ("wlsksfwn", "지난ㄹ주"),
            ("Rkakr", "까막"),
        ] {
            assert_eq!(other_layout(latin).as_deref(), Some(korean));
        }
        assert_eq!(other_layout("wlskswn 12").as_deref(), Some("지난주 12"));
        assert_eq!(other_layout("DHSTLF").as_deref(), Some("온실"));
        assert_eq!(other_layout("ㅅㅐㅡㅁ새").as_deref(), Some("tomato"));
        assert_eq!(other_layout("2+2"), None);
        assert_eq!(other_layout("온실a"), None);
    }
}
