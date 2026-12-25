//! New names from a pattern, for the preview of renaming many entries. Nothing here touches the disk.
use crate::{
    api::{NewName, Request},
    native::{named, place},
};
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

/// An entry as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub path: PathBuf,
    pub folder: bool,
    /// The Windows file time that [`Piece::Date`] writes, zero when unknown.
    pub time: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateStyle {
    /// 2026-12-25
    Day,
    /// 20261225
    Compact,
    /// 12-25
    MonthDay,
    /// 2026-12-25 14.03
    Minute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    /// The name so far, after find and replace.
    Name,
    /// Counts in the order of the list. Shorter numbers get zeros in front.
    Number {
        first: u64,
        step: u64,
        width: usize,
    },
    /// The date of the file in local time. Nothing when it is unknown.
    Date(DateStyle),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub find: String,
    pub put: String,
    pub match_case: bool,
}

/// What new names are made of. A text before [`Piece::Name`] is a prefix, one behind it a suffix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub change: Option<Change>,
    pub pieces: Vec<Piece>,
    /// The pattern leaves the extension of files alone. Folders have none.
    pub keep_extension: bool,
}

impl Pattern {
    /// Only finds and replaces.
    pub fn replace(find: &str, put: &str, match_case: bool) -> Self {
        Self {
            change: Some(Change {
                find: find.into(),
                put: put.into(),
                match_case,
            }),
            pieces: vec![Piece::Name],
            keep_extension: true,
        }
    }

    /// One name typed for all. A number at its end is where counting starts, with as many digits. Without
    /// one, several entries are counted from 1.
    pub fn typed(name: &str, count: usize) -> Self {
        let name = name.trim();
        let digits = name.bytes().rev().take_while(u8::is_ascii_digit).count();
        let (head, number) = name.split_at(name.len() - digits);
        let mut pieces = Vec::new();
        match number.parse() {
            Ok(first) => {
                if !head.is_empty() {
                    pieces.push(Piece::Text(head.into()));
                }
                pieces.push(Piece::Number {
                    first,
                    step: 1,
                    width: digits,
                });
            }
            Err(_) if name.is_empty() => pieces.push(Piece::Name),
            Err(_) if count < 2 => pieces.push(Piece::Text(name.into())),
            Err(_) => {
                pieces.push(Piece::Text(format!("{name} ")));
                pieces.push(Piece::Number {
                    first: 1,
                    step: 1,
                    width: count.to_string().len().max(2),
                });
            }
        }
        Self {
            change: None,
            pieces,
            keep_extension: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Windows does not allow the name.
    Invalid,
    /// Another entry of the list gets the same name.
    Twice,
    /// An entry that keeps its name has it.
    Taken,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub path: PathBuf,
    pub name: OsString,
    pub problem: Option<Problem>,
}
impl Planned {
    pub fn changed(&self) -> bool {
        self.path.file_name() != Some(self.name.as_os_str())
    }
}

fn same(a: char, b: char, match_case: bool) -> bool {
    a == b || (!match_case && a.to_lowercase().eq(b.to_lowercase()))
}

fn replaced(name: &str, change: &Change) -> String {
    if change.find.is_empty() {
        return name.into();
    }
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(first) = rest.chars().next() {
        let mut after = rest.chars();
        let found = change.find.chars().all(|wanted| {
            after
                .next()
                .is_some_and(|c| same(c, wanted, change.match_case))
        });
        if found {
            out.push_str(&change.put);
            rest = after.as_str();
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    out
}

fn date(time: u64, style: DateStyle) -> Option<String> {
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let time = FILETIME {
        dwLowDateTime: time as u32,
        dwHighDateTime: (time >> 32) as u32,
    };
    unsafe {
        FileTimeToSystemTime(&time, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    let (year, month, day) = (local.wYear, local.wMonth, local.wDay);
    Some(match style {
        DateStyle::Day => format!("{year:04}-{month:02}-{day:02}"),
        DateStyle::Compact => format!("{year:04}{month:02}{day:02}"),
        DateStyle::MonthDay => format!("{month:02}-{day:02}"),
        DateStyle::Minute => format!(
            "{year:04}-{month:02}-{day:02} {:02}.{:02}",
            local.wHour, local.wMinute
        ),
    })
}

fn name_of(subject: &Subject, pattern: &Pattern, index: usize) -> OsString {
    let whole = subject.path.file_name().unwrap_or_default();
    let split = pattern.keep_extension && !subject.folder;
    let (stem, ending) = if split {
        let stem = subject.path.file_stem().unwrap_or_default();
        (stem, subject.path.extension())
    } else {
        (whole, None)
    };
    let mut name = OsString::new();
    for piece in &pattern.pieces {
        match piece {
            Piece::Text(text) => name.push(text),
            Piece::Name => match (&pattern.change, stem.to_str()) {
                (Some(change), Some(stem)) => name.push(replaced(stem, change)),
                _ => name.push(stem),
            },
            Piece::Number { first, step, width } => {
                let number = (index as u64).saturating_mul(*step).saturating_add(*first);
                name.push(format!("{number:0width$}"));
            }
            Piece::Date(style) if subject.time > 0 => {
                name.push(date(subject.time, *style).unwrap_or_default());
            }
            Piece::Date(_) => {}
        }
    }
    if let Some(ending) = ending.filter(|_| !name.is_empty()) {
        name.push(".");
        name.push(ending);
    }
    name
}

/// The new name of every subject in the same order, with what would go wrong. `exists` answers from what is
/// known about the folders and gets paths that no subject has now.
pub fn plan(
    subjects: &[Subject],
    pattern: &Pattern,
    exists: impl Fn(&Path) -> bool,
) -> Vec<Planned> {
    let names = subjects
        .iter()
        .enumerate()
        .map(|(index, subject)| (&subject.path, name_of(subject, pattern, index)))
        .collect::<Vec<_>>();
    check(names, exists)
}

/// The same check for names that were typed one by one.
pub fn check_names(items: &[NewName], exists: impl Fn(&Path) -> bool) -> Vec<Planned> {
    let names = items.iter().map(|item| (&item.path, item.name.clone()));
    check(names.collect(), exists)
}

fn check(names: Vec<(&PathBuf, OsString)>, exists: impl Fn(&Path) -> bool) -> Vec<Planned> {
    let target = |path: &Path, name: &OsStr| {
        let parent = path.parent()?;
        named(parent, name).ok()
    };
    let targets = names
        .iter()
        .map(|(path, name)| target(path, name))
        .collect::<Vec<_>>();
    let mut wanted = HashMap::<String, usize>::with_capacity(names.len());
    for path in targets.iter().flatten() {
        *wanted.entry(place(path)).or_default() += 1;
    }
    let sources = names
        .iter()
        .map(|(path, _)| place(path))
        .collect::<std::collections::HashSet<_>>();
    names
        .into_iter()
        .zip(targets)
        .map(|((path, name), target)| {
            let problem = match &target {
                None => Some(Problem::Invalid),
                Some(target) => {
                    let place = place(target);
                    if wanted[&place] > 1 {
                        Some(Problem::Twice)
                    } else if !sources.contains(&place) && exists(target) {
                        Some(Problem::Taken)
                    } else {
                        None
                    }
                }
            };
            Planned {
                path: path.clone(),
                name,
                problem,
            }
        })
        .collect()
}

/// The request for a preview without problems. None when there is a problem or nothing changes.
pub fn request(planned: &[Planned]) -> Option<Request> {
    if planned.iter().any(|one| one.problem.is_some()) {
        return None;
    }
    let items = planned
        .iter()
        .filter(|one| one.changed())
        .map(|one| NewName {
            path: one.path.clone(),
            name: one.name.clone(),
        })
        .collect::<Vec<_>>();
    (!items.is_empty()).then_some(Request::RenameMany { items })
}
