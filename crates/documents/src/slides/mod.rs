mod pptx;
use crate::api::{Document, Ink, Trouble};
use std::path::Path;
pub fn open(path: &Path, bytes: &[u8], _ink: Ink) -> Result<Box<dyn Document>, Trouble> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("odp"))
    {
        crate::flow::odf::open(bytes, true)
    } else {
        pptx::open(bytes)
    }
}
#[cfg(test)]
mod tests;
