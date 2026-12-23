//! rhwp keeps the stored paragraph line segments, table geometry and
//! section breaks, then paginates forward only as far as the caller needs.
use crate::api::*;
use rhwp::DocumentCore;
use std::time::{Duration, Instant};

pub(super) fn open(bytes: &[u8]) -> Result<Box<dyn Document>, Trouble> {
    let core = DocumentCore::from_bytes_for_viewport(bytes, None).map_err(|e| {
        let s = e.to_string();
        if s.contains("password") || s.contains("암호") {
            Trouble::Locked
        } else if s.contains("distribution") {
            Trouble::Unsupported
        } else {
            Trouble::Broken
        }
    })?;
    let mut hwp = Hwp {
        core,
        sizes: Vec::new(),
        complete: false,
    };
    hwp.advance();
    Ok(Box::new(hwp))
}
struct Hwp {
    core: DocumentCore,
    sizes: Vec<(f32, f32)>,
    complete: bool,
}
impl Hwp {
    fn info(&self, page: u32) -> Option<(f32, f32)> {
        let json = self.core.get_page_info_native(page).ok()?;
        let v: serde_json::Value = serde_json::from_str(&json).ok()?;
        Some((
            v["width"].as_f64()? as f32 * 0.75,
            v["height"].as_f64()? as f32 * 0.75,
        ))
    }
    fn advance(&mut self) {
        let progress = self
            .core
            .advance_viewport_layout(self.sizes.len() as u32, 96);
        self.complete = progress.complete;
        for idx in self.sizes.len()..progress.ready_pages {
            self.sizes
                .push(self.info(idx as u32).unwrap_or((595., 842.)));
        }
    }
}
impl Document for Hwp {
    fn sizes(&self) -> &[(f32, f32)] {
        &self.sizes
    }
    fn more(&mut self) -> bool {
        let start = Instant::now();
        let initial = self.sizes.len();
        while !self.complete && start.elapsed() < Duration::from_millis(8) {
            self.advance();
            if initial == 0 && !self.sizes.is_empty() {
                break;
            }
        }
        !self.complete
    }
    fn paper(&self) -> bool {
        true
    }
    fn draw(&mut self, page: usize, width: u32) -> Option<Picture> {
        let svg = self.core.render_page_svg_native(page as u32).ok()?;
        super::vector::svg(svg.as_bytes(), width, true).ok()
    }
    fn text(&mut self, found: &mut dyn FnMut(usize, &str) -> bool) {
        let mut idx = 0;
        loop {
            while idx < self.sizes.len() {
                if let Ok(text) = self.core.extract_page_text_native(idx as u32)
                    && !found(idx, &text)
                {
                    return;
                }
                idx += 1;
            }
            if self.complete {
                break;
            }
            self.advance();
        }
    }
}

#[test]
fn both_hancom_containers_keep_korean_text() {
    let mut document = DocumentCore::new_empty();
    document.create_blank_document_native().unwrap();
    document
        .insert_text_native(0, 0, 0, "새 문서 Tomato")
        .unwrap();
    for bytes in [
        document.export_hwp_native().unwrap(),
        document.export_hwpx_native().unwrap(),
    ] {
        let mut opened = open(&bytes).unwrap();
        while opened.more() {}
        assert_eq!(opened.sizes().len(), 1);
        let mut text = String::new();
        opened.text(&mut |i, line| {
            assert_eq!(i, 0);
            text.push_str(line);
            true
        });
        assert!(text.contains("새 문서 Tomato"), "{text:?}");
        let pic = opened.draw(0, 1200).unwrap();
        assert_eq!(pic.width, 1200);
        assert!(pic.pixels.iter().any(|&v| v < 100));
    }
}
