use super::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

pub(crate) fn apartment(run: impl FnOnce()) {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() }
    run();
    unsafe { CoUninitialize() }
}
#[test]
fn split_is_incremental_and_keeps_utf16_pairs() {
    apartment(|| {
        let mut p = Paragraph::default();
        p.add(&"한글 Abc 🦀 ".repeat(150));
        let section = Section {
            size: (200., 160.),
            margin: [12.; 4],
            ..Default::default()
        };
        let mut book = Book::open(vec![p.clone().into()], section, false).unwrap();
        assert_eq!(book.sizes().len(), 1);
        let img = book.draw(0, 400).unwrap();
        assert_eq!(
            img.pixels.len(),
            img.width as usize * img.height as usize * 4
        );
        assert!(img.pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let mut full = String::new();
        book.text(&mut |_, s| {
            full.push_str(s);
            true
        });
        assert!(book.sizes().len() > 1);
        assert_eq!(full, p.text());
    });
}
#[test]
fn package_paths_cannot_leave_the_container() {
    use package::resolve;
    assert_eq!(
        resolve("ppt/slides/slide1.xml", "../media/a%20b.png").as_deref(),
        Some("ppt/media/a b.png")
    );
    for name in [
        "//remote",
        "C:/x",
        "../escape",
        "https://address",
        "file://address",
    ] {
        assert!(resolve("a", name).is_none())
    }
}
#[test]
#[ignore = "Takes disposable samples from TRELLIS_SAMPLES under the temp folder and writes raw BGRA pages beside them"]
fn visual_samples() {
    use crate::api::Ink;
    use std::{fs, time::Instant};
    let root = std::path::PathBuf::from(std::env::var_os("TRELLIS_SAMPLES").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(
        root.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("trellis-references-")
    );
    apartment(|| {
        let mut files = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .collect::<Vec<_>>();
        files.sort();
        for path in files {
            let ext = path.extension().and_then(|v| v.to_str()).unwrap_or("");
            let reader = match ext {
                "docx" | "rtf" | "odt" => crate::word::open,
                "pptx" | "odp" => crate::slides::open,
                "md" | "ipynb" | "epub" | "html" => crate::markup::open,
                _ => continue,
            };
            let name = path.file_stem().unwrap().to_string_lossy();
            let start = Instant::now();
            let Ok(mut book) = reader(&path, &fs::read(&path).unwrap(), Ink::default()) else {
                println!("{name} FAILED");
                continue;
            };
            let open = start.elapsed();
            let pic = book.draw(0, 1200).unwrap();
            let first = start.elapsed();
            fs::write(root.join(format!("{name}.bgra")), pic.pixels).unwrap();
            let next = Instant::now();
            while book.sizes().len() < 2 && book.more() {}
            let second = book.draw(1, 1200).map(|_| next.elapsed());
            println!(
                "{name} {}x{} open {open:.2?} first {first:.2?} second {second:.2?}",
                pic.width, pic.height
            )
        }
    })
}

pub(crate) fn zip(parts: &[(&str, &str)]) -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for &(name, xml) in parts {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(xml.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}
pub(crate) fn read(doc: &mut dyn crate::api::Document) -> String {
    let mut result = String::new();
    doc.text(&mut |_, s| {
        result.push_str(s);
        true
    });
    result
}

#[test]
fn title_page_and_long_code_do_not_force_empty_pages() {
    apartment(|| {
        let mut head = Paragraph::default();
        head.add("header");
        let mut label = Paragraph::default();
        label.add("In [1]");
        let mut code = Paragraph::default();
        code.add(&"some code\n".repeat(200));
        let section = Section {
            title_page: true,
            head: vec![head.into()],
            ..Section::default()
        };
        let mut doc = Book::open(vec![label.into(), code.into()], section, false).unwrap();
        let mut visits = 0;
        doc.text(&mut |i, s| {
            visits += 1;
            assert_eq!(i, 0);
            assert!(s.starts_with("In [1]\nsome code"));
            false
        });
        assert_eq!(visits, 1);
        assert_eq!(doc.sizes().len(), 1);
        assert!(read(&mut *doc).contains("header"));
    })
}

#[test]
fn truncated_packages_bounded_entries_and_unsafe_xml() {
    assert!(matches!(
        Package::new(b"PK\x03\x04"),
        Err(crate::api::Trouble::Broken)
    ));
    let bytes = zip(&[("a.xml", "12345678")]);
    let package = Package::new(&bytes).unwrap();
    assert!(matches!(
        package.read("a.xml", 7),
        Err(crate::api::Trouble::Unsupported)
    ));
    assert_eq!(package.read("a.xml", 8).unwrap(), b"12345678");
    assert!(
        package::parse("<!DOCTYPE x [<!ENTITY e SYSTEM 'file:///private'>]><x>&e;</x>").is_err()
    );
    assert!(package::parse("<document><body>").is_err());
}
