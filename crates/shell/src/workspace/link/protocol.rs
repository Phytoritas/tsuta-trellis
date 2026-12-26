//! What Tsuta Win and Trellis say to each other. Every message is one JSON object behind its length, four bytes
//! with the lowest first. New kinds may be added at any time, because an unknown one is passed over.

use crate::Rect;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Counts up when a message changes its meaning.
pub const VERSION: u32 = 1;
/// Nobody has to say more at once.
pub(super) const LONGEST: usize = 4 << 20;

/// From Tsuta Win to Trellis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum ToTrellis {
    /// Always the first message.
    Hello { version: u32 },
    /// Asks for the open windows. The answer carries the same number.
    TellWindows { question: u64 },
    /// Opens windows as they were, each at its place.
    OpenWindows { windows: Vec<TrellisWindow> },
    /// Shows these files in the window in front. An empty list asks for another tab.
    Show { paths: Vec<PathBuf> },
    /// Selects the items themselves, even a single folder.
    Select { paths: Vec<PathBuf> },
    /// Takes one deed back.
    Undo { deed: u64 },
    /// Holds a work or lets it go on.
    Hold { work: u64, on: bool },
    #[serde(other)]
    Unknown,
}

/// From Trellis to Tsuta Win.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum FromTrellis {
    /// Always the first message.
    Hello { version: u32 },
    Windows {
        question: u64,
        windows: Vec<TrellisWindow>,
    },
    /// Something takes a while. Sent when it begins, a few times a second meanwhile, and at its end.
    Work(Work),
    /// Something was done that can be taken back.
    Done(Deed),
    /// A deed was taken back, by whomever, or can no longer be.
    Undone { deed: u64, worked: bool },
    /// Adds a selection to the drawer, leaving all originals in place.
    Gather { paths: Vec<PathBuf> },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrellisWindow {
    /// The number of the window while it is open, 0 otherwise.
    #[serde(default)]
    pub window: i64,
    /// The visible frame when it is neither maximized nor minimized, in pixels of the screen.
    pub frame: Rect,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub minimized: bool,
    pub tabs: Vec<TrellisTab>,
    /// The tab in front.
    #[serde(default)]
    pub active: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrellisTab {
    pub folder: PathBuf,
    #[serde(default)]
    pub selected: Vec<PathBuf>,
    /// Everything else Trellis needs to show the tab exactly as it was. Nobody else reads it.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub rest: serde_json::Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    Running,
    Held,
    Finished,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub id: u64,
    /// In words for the user, like 온실 영상 12개.
    pub title: String,
    /// In words for the user, like 관찰 기록으로 옮기는 중.
    pub text: String,
    pub done: u64,
    /// 0 while it is not known yet.
    pub total: u64,
    pub bytes_per_second: u64,
    pub state: WorkState,
    /// The window that does it, for the ring around its icon.
    #[serde(default)]
    pub window: i64,
}

/// Independent of the words in the title. Older peers only send the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeedKind {
    Move,
    Copy,
    Rename,
    Recycle,
    Pack,
    NewFolder,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deed {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<DeedKind>,
    /// In words for the user, like 파일 12개 옮김.
    pub title: String,
    pub text: String,
    /// Seconds since 1970.
    pub when: u64,
    #[serde(default)]
    pub files: Vec<PathBuf>,
}

/// None for a message that is longer than allowed.
pub(super) fn packed(message: &impl Serialize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; 4];
    serde_json::to_writer(&mut bytes, message).ok()?;
    let length = bytes.len() - 4;
    if length > LONGEST {
        return None;
    }
    bytes[..4].copy_from_slice(&(length as u32).to_le_bytes());
    Some(bytes)
}

/// The other side broke the rules, so the connection ends.
#[derive(Debug, PartialEq)]
pub(super) struct Nonsense;

/// Collects bytes until a message is complete.
#[derive(Default)]
pub(super) struct Unpacker(Vec<u8>);

impl Unpacker {
    pub fn add(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }

    pub fn next<T: DeserializeOwned>(&mut self) -> Result<Option<T>, Nonsense> {
        let Some(head) = self.0.first_chunk::<4>() else {
            return Ok(None);
        };
        let length = u32::from_le_bytes(*head) as usize;
        if length > LONGEST {
            return Err(Nonsense);
        }
        let Some(body) = self.0.get(4..4 + length) else {
            return Ok(None);
        };
        let message = serde_json::from_slice(body).map_err(|_| Nonsense)?;
        self.0.drain(..4 + length);
        if self.0.is_empty() {
            self.0.shrink_to(64 << 10);
        }
        Ok(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_in_pieces() {
        let window = TrellisWindow {
            frame: Rect::new(10, 20, 300, 200),
            tabs: vec![TrellisTab {
                folder: r"C:\관찰 기록".into(),
                rest: serde_json::json!({"scroll": 4}),
                ..Default::default()
            }],
            ..Default::default()
        };
        let sent = [
            FromTrellis::Hello { version: 1 },
            FromTrellis::Windows {
                question: 7,
                windows: vec![window],
            },
        ];
        let bytes: Vec<u8> = sent
            .iter()
            .flat_map(|message| packed(message).unwrap())
            .collect();
        let mut unpacker = Unpacker::default();
        let mut got = Vec::new();
        for piece in bytes.chunks(7) {
            unpacker.add(piece);
            while let Some(message) = unpacker.next::<FromTrellis>().unwrap() {
                got.push(message);
            }
        }
        assert_eq!(got, sent);
    }

    #[test]
    fn a_newer_message_is_passed_over() {
        let mut unpacker = Unpacker::default();
        unpacker.add(&packed(&serde_json::json!({"say": "sing", "song": 3})).unwrap());
        assert_eq!(unpacker.next(), Ok(Some(ToTrellis::Unknown)));
        let more = serde_json::json!({"say": "hello", "version": 2, "colour": "green"});
        unpacker.add(&packed(&more).unwrap());
        assert_eq!(unpacker.next(), Ok(Some(ToTrellis::Hello { version: 2 })));
    }

    #[test]
    fn deeds_keep_their_words_across_versions() {
        let mut msg =
            serde_json::json!({"say":"done","id":4,"title":"이름 바꿈","text":"a","when":30});
        let mut unpacker = Unpacker::default();
        for (kind, expected) in [
            (None, None),
            (Some("rename"), Some(DeedKind::Rename)),
            (Some("later"), Some(DeedKind::Unknown)),
        ] {
            if let Some(name) = kind {
                msg["kind"] = name.into();
            }
            unpacker.add(&packed(&msg).unwrap());
            let Some(FromTrellis::Done(deed)) = unpacker.next().unwrap() else {
                panic!("expected a complete deed");
            };
            assert_eq!(deed.kind, expected);
            assert_eq!(deed.title, "이름 바꿈");
            if expected != Some(DeedKind::Unknown) {
                let sent = serde_json::to_value(FromTrellis::Done(deed)).unwrap();
                assert_eq!(sent.get("kind"), msg.get("kind"));
            }
        }
    }

    #[test]
    fn nonsense_is_refused() {
        let mut unpacker = Unpacker::default();
        unpacker.add(&u32::MAX.to_le_bytes());
        assert_eq!(unpacker.next::<ToTrellis>(), Err(Nonsense));
        let mut unpacker = Unpacker::default();
        unpacker.add(&[2, 0, 0, 0, b'{', b'x']);
        assert_eq!(unpacker.next::<ToTrellis>(), Err(Nonsense));
    }
}
