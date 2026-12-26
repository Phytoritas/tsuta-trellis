use super::{address, expand};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub line: String,
    pub folder: bool,
}

struct Wanted<'a> {
    before: &'a str,
    typed: String,
    quoted: bool,
    directory: PathBuf,
    prefix: String,
}

fn path(text: &str) -> bool {
    !address(text)
        && !text.starts_with('/')
        && (text.contains(['\\', '/']) || (text.starts_with('%') && text[1..].contains('%')))
}

/// Complete the target or the last, possibly quoted, path argument. Keep variables as typed.
fn wanted(line: &str) -> Option<Wanted<'_>> {
    let line = line.trim_start();
    let end = line.strip_suffix('"').unwrap_or(line);
    let (before, name, quoted) = if end.matches('"').count() % 2 == 1 {
        let (before, name) = end.rsplit_once('"')?;
        (before, name, true)
    } else if path(line.split_whitespace().next()?) && !line.starts_with('"') {
        ("", line, false)
    } else {
        let i = line
            .rfind(char::is_whitespace)
            .map_or(0, |i| i + line[i..].chars().next().unwrap().len_utf8());
        (&line[..i], &line[i..], false)
    };
    if !path(name) || name.contains('"') {
        return None;
    }
    let (typed, prefix) = match name.rfind(['\\', '/']) {
        Some(i) => (name[..=i].to_owned(), &name[i + 1..]),
        None if name.ends_with('%') => (format!(r"{name}\"), ""),
        _ => return None,
    };
    let folder = expand(&typed)?;
    if folder.starts_with('%') || folder == r"\\" {
        return None;
    }
    Some(Wanted {
        before,
        typed,
        quoted,
        directory: PathBuf::from(folder),
        prefix: prefix.to_lowercase(),
    })
}

impl Wanted<'_> {
    fn item(&self, name: &str, folder: bool) -> Completion {
        let slash = if folder { r"\" } else { "" };
        let typed = format!("{}{name}{slash}", self.typed);
        let quote = if self.quoted || (!self.before.is_empty() && typed.contains(' ')) {
            "\""
        } else {
            ""
        };
        Completion {
            line: format!("{}{quote}{typed}{quote}", self.before),
            folder,
        }
    }
}

pub fn complete(line: &str, wanted_now: impl Fn() -> bool) -> Vec<Completion> {
    let mut rows = Vec::new();
    let Some(wanted) = wanted(line).filter(|_| wanted_now()) else {
        return rows;
    };
    let Ok(entries) = std::fs::read_dir(&wanted.directory) else {
        return rows;
    };
    for entry in entries.flatten() {
        if !wanted_now() || rows.len() == 64 {
            break;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.to_lowercase().starts_with(&wanted.prefix) {
            let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            rows.push(wanted.item(&name, folder));
        }
    }
    rows.sort_by_cached_key(|item| (!item.folder, item.line.to_lowercase()));
    rows
}

#[test]
fn completion_keeps_the_program_quotes_and_network_path() {
    let cases = [
        (
            r#"editor "\\host\share\새"#,
            r#"editor "\\host\share\새 폴더\""#,
        ),
        (r#"editor C:\새"#, r#"editor "C:\새 폴더\""#),
        (r#"D:\관찰 기록\새"#, r#"D:\관찰 기록\새 폴더\"#),
        (r#""D:\기록\새""#, r#""D:\기록\새 폴더\""#),
    ];
    for (line, expected) in cases {
        let ask = wanted(line).unwrap();
        assert_eq!(ask.prefix, "새");
        assert_eq!(ask.item("새 폴더", true).line, expected);
    }
    for line in [
        "",
        "editor",
        "https://example.org/",
        "shell:AppsFolder\\",
        "editor /s",
    ] {
        assert!(wanted(line).is_none(), "{line}");
    }
}
