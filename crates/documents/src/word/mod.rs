mod docx;
mod rtf;
use crate::api::{Document, Ink, Trouble};
use std::path::Path;
pub fn open(path: &Path, bytes: &[u8], _ink: Ink) -> Result<Box<dyn Document>, Trouble> {
    match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "odt" => crate::flow::odf::open(bytes, false),
        "rtf" => rtf::open(bytes),
        _ => docx::open(bytes),
    }
}
#[cfg(test)]
mod tests;
