use super::*;
use crate::flow::tests::*;

#[test]
fn html_never_loads_external_or_traversal_targets() {
    apartment(|| {
        let bytes=br#"<html><head><title>hidden</title><script>throw</script></head><body><h1>visible</h1><p><b>bold</b> text</p><script>bad</script><div style="display:none">hidden</div><img src="https://example.invalid/a" alt="safe"><img src="../private.png" alt="local"></body></html>"#;
        let mut doc = open(Path::new("C:/outside/doc.html"), bytes, Ink::default()).unwrap();
        let text = read(&mut *doc);
        assert!(text.contains("visible\nbold text"));
        assert!(text.contains("safe") && text.contains("local"));
        assert!(!text.contains("hidden") && !text.contains("bad") && !text.contains("throw"));
        assert!(!doc.paper());
    })
}
#[test]
fn markdown_both_palettes_and_notebook_outputs() {
    apartment(|| {
        let md = "# 한글\n\n- [x] done\n\n|A|B|\n|-|-|\n|1|2|\n\n> Quote\n\n    code\n\n$x^2$";
        let mut light = open(Path::new("test.md"), md.as_bytes(), Ink::default()).unwrap();
        let ink = Ink {
            dark: true,
            text: 0xfafafa,
            ground: 0x101010,
            line: 0x404040,
            ..Ink::default()
        };
        let mut dark = open(Path::new("test.md"), md.as_bytes(), ink).unwrap();
        let content = read(&mut *light);
        assert_eq!(read(&mut *dark), content);
        for part in ["한글", "done", "A", "2", "Quote", "code", "x^2"] {
            assert!(content.contains(part), "{content}")
        }
        let img = light.draw(0, 400).unwrap();
        assert_eq!(img.pixels[3], 0);
        assert_ne!(img, dark.draw(0, 400).unwrap());
        let mut notebook=open(Path::new("sample.ipynb"),br#"{"cells":[{"cell_type":"code","source":["print(1)"],"outputs":[{"text":["result"]}]}]}"#,ink).unwrap();
        assert!(read(&mut *notebook).contains("print(1)\nresult"));
    })
}
#[test]
fn epub_obeys_spine_and_skips_missing_chapters() {
    apartment(|| {
        let input = zip(&[
            (
                "META-INF/container.xml",
                r#"<container><rootfile full-path="OPS/package.opf"/></container>"#,
            ),
            (
                "OPS/package.opf",
                r#"<package><manifest><item id="a" href="a.xhtml"/><item id="b" href="b.xhtml"/></manifest><spine><itemref idref="b"/><itemref idref="missing"/><itemref idref="a"/></spine></package>"#,
            ),
            ("OPS/a.xhtml", "<p>end</p>"),
            ("OPS/b.xhtml", "<p>start</p>"),
        ]);
        let mut doc = open(Path::new("sample.epub"), &input, Ink::default()).unwrap();
        assert_eq!(read(&mut *doc), "startend");
        assert_eq!(doc.sizes().len(), 2)
    })
}

#[test]
fn local_picture_and_nested_table_are_read_once() {
    apartment(|| {
        use std::{
            env, fs,
            path::PathBuf,
            time::{SystemTime, UNIX_EPOCH},
        };
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let file = self.0.join("comparison.bmp");
                assert!(
                    file.is_absolute()
                        && file.parent() == Some(&self.0)
                        && self.0.parent() == Some(env::temp_dir().as_path())
                );
                let _ = fs::remove_file(file);
                fs::remove_dir(&self.0).unwrap();
            }
        }
        let dir = env::temp_dir().join(format!(
            "trellis-markup-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let scratch = Scratch(dir);
        let mut data = [0u8; 58];
        data[..2].copy_from_slice(b"BM");
        data[2] = 58;
        data[10] = 54;
        data[14] = 40;
        data[18] = 1;
        data[22] = 1;
        data[26] = 1;
        data[28] = 24;
        data[56] = 255;
        fs::write(scratch.0.join("comparison.bmp"), data).unwrap();
        let input=br#"<img src="./comparison.bmp" width="25" alt="missing"><table><tr><td>outer<table><tr><td>inner</td></tr></table></td></tr></table>"#;
        let mut book = open(&scratch.0.join("doc.html"), input, Ink::default()).unwrap();
        let text = read(&mut *book);
        assert!(!text.contains("missing"));
        assert_eq!(text.matches("inner").count(), 1);
        let img = book.draw(0, 500).unwrap();
        assert!(img.pixels.as_chunks::<4>().0.contains(&[0, 0, 255, 255]));
    })
}
