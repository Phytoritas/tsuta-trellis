//! Read XPS text when there is no installed indexing filter. The UnicodeString
//! on each Glyphs run is the searchable text. Do not resolve external resources.
use crate::api::Trouble;
use std::io::{Cursor, Read};
pub fn text(bytes: &[u8]) -> Result<String, Trouble> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Trouble::Broken)?;
    let mut pages = Vec::new();
    for i in 0..archive.len().min(50_000) {
        let entry = archive.by_index_raw(i).map_err(|_| Trouble::Broken)?;
        let name = entry.name().map_err(|_| Trouble::Broken)?;
        if name.to_ascii_lowercase().ends_with(".fpage") {
            pages.push((name.to_string(), i))
        }
    }
    pages.sort_by_cached_key(|(name, _)| {
        let (parent, file) = name.rsplit_once('/').unwrap_or(("", name));
        (
            parent.to_owned(),
            file.split('.')
                .next()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(u32::MAX),
        )
    });
    let mut content = String::new();
    for (_, i) in pages {
        let mut data = Vec::new();
        archive
            .by_index(i)
            .map_err(|_| Trouble::Broken)?
            .take(16 << 20)
            .read_to_end(&mut data)
            .map_err(|_| Trouble::Broken)?;
        let text = encoding_rs::UTF_8.decode(&data).0;
        let Ok(page) = roxmltree::Document::parse(&text) else {
            continue;
        };
        if !content.is_empty() {
            content.push('\u{c}')
        }
        let mut y = None;
        for glyph in page
            .descendants()
            .filter(|n| n.tag_name().name() == "Glyphs")
        {
            if let Some(s) = glyph.attribute("UnicodeString") {
                let line = glyph.attribute("OriginY");
                if y.is_some() && line != y {
                    content.push('\n')
                }
                y = line;
                content.push_str(s.strip_prefix("{}").unwrap_or(s));
            }
        }
        if content.len() >= 16 << 20 {
            break;
        }
    }
    if content.trim().is_empty() {
        Err(Trouble::Unsupported)
    } else {
        Ok(content)
    }
}

#[test]
fn glyph_text_is_read_by_page_number() {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for n in [10, 2] {
        zip.start_file(
            format!("Documents/1/Pages/{n}.fpage"),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        write!(
            &mut zip,
            "<FixedPage><Glyphs OriginY=\"0\" UnicodeString=\"한글 {n}\"/></FixedPage>"
        )
        .unwrap();
    }
    assert_eq!(
        text(&zip.finish().unwrap().into_inner()).unwrap(),
        "한글 2\u{c}한글 10"
    );
}
