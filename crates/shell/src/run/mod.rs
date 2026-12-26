//! What belongs to the Run line. These operations can wait for the disk or a network share.
//! The caller supplies a worker, including for the first read of the history.
mod complete;
mod history;

pub use complete::{Completion, complete};
pub use history::{Change, History, history};

use crate::windows::{Start, Target, execute};
use std::path::Path;
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::HSTRING;

fn expand(text: &str) -> Option<String> {
    if text.contains('\0') || text.encode_utf16().count() >= 32768 {
        return None;
    }
    if !text.contains('%') {
        return Some(text.to_owned());
    }
    let mut buffer = vec![0u16; 32768];
    let length =
        unsafe { ExpandEnvironmentStringsW(&HSTRING::from(text), Some(&mut buffer)) } as usize;
    String::from_utf16(buffer.get(..length.checked_sub(1)?)?).ok()
}

fn begins(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

fn address(text: &str) -> bool {
    [
        "shell:",
        "ms-settings:",
        "https://",
        "http://",
        "www.",
        "ftp://",
        "file://",
    ]
    .iter()
    .any(|prefix| begins(text, prefix))
}

fn executable(text: &str) -> bool {
    Path::new(text)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["exe", "cmd", "bat", "com", "msc", "lnk"]
                .iter()
                .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        })
}

/// Pass the remaining command line to the program exactly as written. In particular, do not
/// split and reconstruct quoted arguments or invoke an interpreter to read them.
fn split(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    if let Some(quoted) = text.strip_prefix('"') {
        let (name, tail) = quoted.split_once('"')?;
        return (!name.is_empty() && (tail.is_empty() || tail.starts_with(char::is_whitespace)))
            .then(|| (name, tail.trim_start()));
    }
    if text.is_empty() {
        return None;
    }
    if address(text) {
        return Some((text, ""));
    }
    let first = text.split_whitespace().next()?;
    if !first.contains(['\\', '/']) && !first.ends_with(':') {
        return (!first.contains('"')).then(|| (first, text[first.len()..].trim_start()));
    }
    // An unquoted path may contain spaces. Never try a shorter, ambiguous name such as C:\Program.
    let end = text
        .match_indices(char::is_whitespace)
        .map(|(i, _)| i)
        .find(|&i| executable(&text[..i]))
        .unwrap_or(text.len());
    let (name, tail) = text.split_at(end);
    (!name.contains('"')).then(|| (name, tail.trim_start()))
}

fn read(text: &str) -> Option<Start> {
    let expanded = expand(text)?;
    let (name, arguments) = split(&expanded)?;
    let path = if begins(name, "www.") {
        format!("https://{name}")
    } else if name.len() == 2 && name.as_bytes()[0].is_ascii_alphabetic() && name.ends_with(':') {
        format!(r"{name}\")
    } else {
        name.to_owned()
    };
    Some(Start {
        target: Target::File(path.into()),
        arguments: arguments.to_owned(),
        folder: None,
    })
}

/// ShellExecuteEx resolves bare names through PATH and App Paths. Windows owns the elevation prompt.
pub fn open(text: &str, admin: bool) -> bool {
    let Some(start) = read(text) else {
        return false;
    };
    let initialized =
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    if initialized.is_err() {
        return false;
    }
    let result = execute(&start, admin);
    unsafe { CoUninitialize() };
    result.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_and_arguments_are_kept_apart() {
        let check = |text: &str, file: &str, arguments: &str| {
            let start = read(text).unwrap();
            let Target::File(path) = start.target else {
                panic!()
            };
            assert_eq!(path.to_str(), Some(file));
            assert_eq!(start.arguments, arguments);
        };
        check("  editor --new   tab  ", "editor", "--new   tab");
        check(
            r#""C:\새 폴더\기록 도구.exe"   /a "값 1" "값 2""#,
            r"C:\새 폴더\기록 도구.exe",
            r#"/a "값 1" "값 2""#,
        );
        check(
            r#"C:\새 폴더\기록 도구.exe "a\"b" /x"#,
            r"C:\새 폴더\기록 도구.exe",
            r#""a\"b" /x"#,
        );
        check(
            r#"editor "D:\작업 폴더\파일 1.txt" --empty="""#,
            "editor",
            r#""D:\작업 폴더\파일 1.txt" --empty="""#,
        );
        check("D:", "D:\\", "");
        for name in [
            r"C:\온실 사진\화방 기록.txt",
            r"\\host\share\실험 자료",
            r"shell:AppsFolder",
            "shell:Common Programs",
            "ms-settings:display",
            "https://example.org/a%20b?q=1&c=2",
            "http://example.org",
        ] {
            check(name, name, "");
        }
        check("www.example.org", "https://www.example.org", "");
        if let Ok(value) = std::env::var("TEMP") {
            check("%TEMP%", &value, "");
            check(
                r#"editor "%temp%\a b""#,
                "editor",
                &format!(r#""{value}\a b""#),
            );
        }
        for bad in ["", "  ", r#""" text"#, r#""not closed"#, r#""a"b"#, "a\0b"] {
            assert!(read(bad).is_none());
        }
    }
}
