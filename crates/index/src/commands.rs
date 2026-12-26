//! Things the program can do, found by their names in both languages.

use crate::{
    keys::{self, is_gap},
    matching::{Name, PAD, Word, signature},
};
use std::collections::HashMap;

/// Number that the caller gave a command.
pub type CommandId = u32;

/// A command that a line may mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Called {
    pub id: CommandId,
    /// Number of the name that fits best, in the order they were given.
    pub name: usize,
    pub points: u32,
    /// Whether the line says so much of the name that it hardly means anything else.
    pub sure: bool,
}

#[derive(Clone)]
struct Known {
    id: CommandId,
    name: usize,
    keys: Vec<u8>,
    length: usize,
    letters: usize,
    bits: u64,
}

/// The commands of the program.
#[derive(Default)]
pub struct Commands {
    main: Vec<Known>,
    /// Extra names may appear beside a file. Look only at names with the right initial.
    beside: HashMap<u8, Vec<Known>>,
    /// Names with an exact percentage after them.
    percents: Vec<(CommandId, &'static [&'static str])>,
}

/// Endings that belong to the sentence and not to the name.
const ENDINGS: [&str; 8] = ["으로", "로", "을", "를", "에", "은", "는", "도"];

fn letters(keys: &[u8]) -> usize {
    keys.iter().filter(|&&key| !is_gap(key)).count()
}

impl Commands {
    /// A name and an exact percentage. Reserve 101 consecutive IDs starting at zero_percent.
    pub fn add_percent(&mut self, zero_percent: CommandId, names: &'static [&'static str]) {
        self.percents.push((zero_percent, names));
    }

    fn percent(&self, line: &str) -> Option<Called> {
        let line = line.trim();
        let (prefix, number) = line.rsplit_once(char::is_whitespace)?;
        let digits = number.strip_suffix('%').unwrap_or(number);
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let value = digits.parse::<u32>().ok().filter(|n| *n <= 100)?;
        self.percents.iter().find_map(|(base, names)| {
            let name = names
                .iter()
                .position(|s| s.eq_ignore_ascii_case(prefix.trim_end()))?;
            Some(Called {
                id: base.checked_add(value)?,
                name,
                points: 1100,
                sure: true,
            })
        })
    }

    /// Names say what happens, like "어두운 테마로 바꾸기" and "Switch to the dark theme".
    pub fn add(&mut self, id: CommandId, names: &[&str]) {
        self.main.extend(
            names
                .iter()
                .enumerate()
                .map(|(name, text)| Known::new(id, name, text)),
        );
    }

    /// The best file or program always comes before these suggestions.
    pub fn suggest(&mut self, id: CommandId, names: &[&str]) {
        for (name, text) in names.iter().enumerate() {
            let known = Known::new(id, name, text);
            let mut initials = Vec::new();
            for word in known.keys[..known.length].split(|&key| is_gap(key)) {
                if let Some(&initial) = word.first()
                    && !initials.contains(&initial)
                {
                    initials.push(initial);
                    self.beside.entry(initial).or_default().push(known.clone());
                }
            }
        }
    }

    /// Commands that hold every word of the line, best first and each only once.
    pub(crate) fn find(&self, line: &str) -> Vec<Called> {
        if let Some(exact) = self.percent(line) {
            return vec![exact];
        }
        // Each word as it is, and without its ending.
        let mut initials = Vec::new();
        let words: Vec<Vec<(Word, usize)>> = line
            .split_whitespace()
            .enumerate()
            .map(|(index, word)| {
                let bare = ENDINGS.iter().find_map(|end| word.strip_suffix(end));
                let bare = bare.filter(|bare| bare.chars().count() > 1);
                // A line of commands is short, so the wrong layout is no worse than the right one.
                let other = keys::other_layout(word);
                [Some(word), bare, other.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(|word| {
                        let keys = keys::keys_of(word);
                        if index == 0
                            && keys.len() >= 2
                            && !self.beside.is_empty()
                            && let Some(&initial) = keys.first()
                            && !initials.contains(&initial)
                        {
                            initials.push(initial);
                        }
                        (
                            if Some(word) == bare {
                                Word::new(word)
                            } else {
                                Word::one_layout(word)
                            },
                            letters(&keys),
                        )
                    })
                    .collect()
            })
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<Called> = self
            .main
            .iter()
            .filter_map(|known| known.fits(&words))
            .collect();
        for initial in initials {
            if let Some(names) = self.beside.get(&initial) {
                found.extend(names.iter().filter_map(|known| {
                    let called = known.fits(&words)?;
                    Some(Called {
                        sure: false,
                        ..called
                    })
                }));
            }
        }
        found.sort_by_key(|called| (std::cmp::Reverse(called.points), called.id));
        let mut seen = Vec::new();
        found.retain(|called| {
            if seen.contains(&called.id) {
                return false;
            }
            seen.push(called.id);
            true
        });
        found
    }
}

impl Known {
    fn new(id: CommandId, name: usize, text: &str) -> Self {
        let mut keys = keys::keys_of(text);
        let length = keys.len();
        let bits = signature(&keys);
        let letters = letters(&keys);
        keys.extend([0; PAD]);
        Self {
            id,
            name,
            keys,
            length,
            bits,
            letters,
        }
    }

    fn fits(&self, words: &[Vec<(Word, usize)>]) -> Option<Called> {
        if !words[0].iter().any(|(word, _)| word.possible(self.bits)) {
            return None;
        }
        let name = Name::new(&self.keys, 0, self.length, false);
        let mut said = 0;
        let mut sum = 0;
        for forms in words {
            let (points, length) = forms
                .iter()
                .map(|(word, length)| (word.score(self.bits, name), *length))
                .max_by_key(|&(points, _)| points)?;
            // In the middle of a word it is chance.
            if points < 370 {
                return None;
            }
            sum += points;
            said += length;
        }
        let all = self.letters;
        let share = (said.min(all) * 100 / all.max(1)) as u32;
        Some(Called {
            id: self.id,
            name: self.name,
            points: sum / words.len() as u32 + share,
            sure: share >= 55 && said >= 4,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_answer_to_both_languages() {
        let mut commands = Commands::default();
        commands.add(1, &["밝은 테마로 바꾸기", "Light theme"]);
        commands.add(2, &["어두운 테마로 바꾸기", "Dark theme"]);
        commands.add(3, &["휴지통 비우기", "Empty recycle bin"]);
        let first = |line: &str| {
            commands
                .find(line)
                .first()
                .map(|called| (called.id, called.sure))
        };
        for line in [
            "밝은 테마로",
            "밝은 테마",
            "light theme",
            "qkfrdms xpak",
            "테마 밝은",
        ] {
            assert_eq!(first(line), Some((1, true)), "{line}");
        }
        assert_eq!(first("어두운 테마"), Some((2, true)));
        assert_eq!(first("휴지통을 비우기"), Some((3, true)));
        assert_eq!(first("ㅎㅈㅌ"), Some((3, false)));
        assert_eq!(commands.find("테마").len(), 2);
        assert!(commands.find("테마").iter().all(|called| !called.sure));
        assert!(commands.find("온실").is_empty() && commands.find("").is_empty());
        assert!(commands.find("휴지통 사진").is_empty());
    }
}
