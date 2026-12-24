//! What was copied, and what a piece of text really is.

use crate::Picture;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(Arc<str>),
    Link {
        address: Arc<str>,
        title: Option<Arc<str>>,
    },
    /// A colour by its text, like #D8432B, with red, green and blue.
    Colour {
        text: Arc<str>,
        colour: [u8; 3],
    },
    Files(Arc<[PathBuf]>),
    Picture(CopiedPicture),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CopiedPicture {
    pub width: u32,
    pub height: u32,
    /// The whole picture as a PNG file, which takes far less memory than its pixels.
    pub file: Arc<[u8]>,
    /// Ready to be shown.
    pub small: Picture,
}

impl Content {
    /// Finds links and colours. The title of a link comes from the same copy in the format of web pages.
    pub fn of_text(text: &str, page: Option<&str>) -> Content {
        let trimmed = text.trim();
        if let Some(colour) = colour(trimmed) {
            return Content::Colour {
                text: trimmed.into(),
                colour,
            };
        }
        if is_link(trimmed) {
            let title = page
                .and_then(title)
                .filter(|title| title != trimmed)
                .map(Into::into);
            return Content::Link {
                address: trimmed.into(),
                title,
            };
        }
        Content::Text(text.into())
    }

    /// Roughly how much memory it takes.
    pub(super) fn size(&self) -> usize {
        match self {
            Content::Text(text) => text.len(),
            Content::Link { address, title } => {
                address.len() + title.as_ref().map_or(0, |title| title.len())
            }
            Content::Colour { text, .. } => text.len(),
            Content::Files(files) => files.iter().map(|file| file.as_os_str().len()).sum(),
            Content::Picture(picture) => picture.file.len() + picture.small.pixels.len(),
        }
    }

    /// The same thing copied twice. A better title does not make a link another one.
    pub(super) fn is_same(&self, other: &Content) -> bool {
        match (self, other) {
            (Content::Link { address, .. }, Content::Link { address: other, .. }) => {
                address == other
            }
            _ => self == other,
        }
    }
}

fn is_link(text: &str) -> bool {
    let after = ["https://", "http://", "ftp://"].iter().find_map(|start| {
        let head = text.get(..start.len())?;
        head.eq_ignore_ascii_case(start)
            .then(|| &text[start.len()..])
    });
    after.is_some_and(|rest| {
        !rest.is_empty() && !rest.starts_with('/') && !text.contains(char::is_whitespace)
    })
}

fn colour(text: &str) -> Option<[u8; 3]> {
    if let Some(digits) = text.strip_prefix('#') {
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let part =
            |from: usize, length: usize| u8::from_str_radix(&digits[from..from + length], 16).ok();
        return match digits.len() {
            3 => Some([part(0, 1)? * 17, part(1, 1)? * 17, part(2, 1)? * 17]),
            6 => Some([part(0, 2)?, part(2, 2)?, part(4, 2)?]),
            _ => None,
        };
    }
    let inside = text.strip_prefix("rgb(")?.strip_suffix(')')?;
    let parts: Vec<u8> = inside
        .split(',')
        .map(|part| part.trim().parse().ok())
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The words of the first link in a piece of a web page.
fn title(page: &str) -> Option<String> {
    let link = &page[page.find("<a ")?..];
    let words = &link[link.find('>')? + 1..link.find("</a>")?];
    let mut plain = String::new();
    let mut inside = false;
    for letter in words.chars() {
        match letter {
            '<' => inside = true,
            '>' => inside = false,
            letter if !inside => plain.push(letter),
            _ => {}
        }
    }
    let signs = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ];
    let plain = signs
        .iter()
        .fold(plain, |text, (name, sign)| text.replace(name, sign));
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    (!plain.is_empty()).then_some(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_known_by_their_text() {
        let colour_of = |text: &str| match Content::of_text(text, None) {
            Content::Colour { colour, .. } => Some(colour),
            _ => None,
        };
        assert_eq!(colour_of("#D8432B"), Some([0xD8, 0x43, 0x2B]));
        assert_eq!(colour_of(" #fa0\n"), Some([255, 170, 0]));
        assert_eq!(colour_of("rgb(1, 22, 255)"), Some([1, 22, 255]));
        assert_eq!(colour_of("rgb(1, 22, 256)"), None);
        assert_eq!(colour_of("#1234"), None);
        assert_eq!(colour_of("#토마토"), None);
    }

    #[test]
    fn links_get_the_title_of_their_page() {
        let address = "https://example.com/winter-light";
        let page = r#"<html><body><a href="https://example.com/winter-light">겨울 <b>온실</b> &amp; 빛</a>"#;
        let Content::Link { title, .. } = Content::of_text(address, Some(page)) else {
            panic!()
        };
        assert_eq!(title.as_deref(), Some("겨울 온실 & 빛"));
        let bare = format!(r#"<a href="{address}">{address}</a>"#);
        let Content::Link { title, .. } = Content::of_text(address, Some(&bare)) else {
            panic!()
        };
        assert_eq!(title, None);
    }

    #[test]
    fn a_sentence_with_a_link_stays_text() {
        for text in [
            "see https://example.com",
            "https://",
            "https:///x",
            "먼저 핀 꽃이 먼저 익습니다",
            "",
        ] {
            assert!(
                matches!(Content::of_text(text, None), Content::Text(_)),
                "{text}"
            );
        }
        assert_eq!(
            Content::of_text("  a\n", None),
            Content::Text("  a\n".into())
        );
    }
}
