//! Rasterize only embedded resources. A document must not fetch files or URLs.
use crate::api::*;
use resvg::{tiny_skia, usvg};
use std::sync::LazyLock;
use usvg::{FontdbResolver, fontdb::Database};

fn system_fonts() -> Database {
    let mut db = Database::new();
    let root = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("Fonts");
    for file in [
        "malgun.ttf",
        "malgunbd.ttf",
        "batang.ttc",
        "gulim.ttc",
        "arial.ttf",
        "arialbd.ttf",
        "times.ttf",
        "timesbd.ttf",
        "timesi.ttf",
        "segoeui.ttf",
        "calibri.ttf",
        "consola.ttf",
        "NanumGothic.ttf",
        "NanumMyeongjo.ttf",
        "YuGothR.ttc",
        "msyh.ttc",
        "msjh.ttc",
        "leelawui.ttf",
        "seguisym.ttf",
    ] {
        let _ = db.load_font_file(root.join(file));
    }
    // Without the font for Korean, another one may know these letters. Looking through all of them takes longer.
    if !root.join("malgun.ttf").exists() {
        db.load_system_fonts();
    }
    db.set_serif_family(present(&db, &["Batang", "Times New Roman"]));
    db.set_sans_serif_family(present(&db, &["Malgun Gothic", "Segoe UI"]));
    db.set_monospace_family(present(&db, &["Consolas", "Courier New"]));
    db
}
/// The first of these fonts that is there, or any other. Text without a font would vanish from the picture, and
/// only a Korean Windows comes with Batang.
fn present(db: &Database, names: &[&str]) -> String {
    let families = || db.faces().flat_map(|face| &face.families);
    let known = |name: &&&str| families().any(|(family, _)| family == **name);
    match names.iter().find(known) {
        Some(name) => (*name).into(),
        None => families()
            .next()
            .map(|(family, _)| family.clone())
            .unwrap_or_default(),
    }
}
thread_local! {
 static FONTS: LazyLock<FontdbResolver> =LazyLock::new(||FontdbResolver::new(system_fonts));
}
pub(super) fn svg(bytes: &[u8], width: u32, paper: bool) -> Result<Picture, Trouble> {
    FONTS.with(|fonts| render(bytes, width, paper, fonts))
}
fn render(
    bytes: &[u8],
    width: u32,
    paper: bool,
    fonts: &FontdbResolver,
) -> Result<Picture, Trouble> {
    let resolvers = usvg::Resolvers {
        font: fonts,
        image_href: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _, _| None),
            ..Default::default()
        },
    };
    let options = usvg::Options {
        font_family: "Malgun Gothic".into(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options, &resolvers).map_err(|_| Trouble::Broken)?;
    let size = tree.size();
    let scale = if paper {
        width as f32 / size.width()
    } else {
        width.clamp(64, 4800) as f32 / size.width().max(size.height())
    };
    let width = (size.width() * scale).round().max(1.) as u32;
    let height = (size.height() * scale).round().max(1.) as u32;
    if width.saturating_mul(height) > 24_000_000 {
        return Err(Trouble::Broken);
    }
    let mut bitmap = tiny_skia::Pixmap::new(width, height).ok_or(Trouble::Broken)?;
    if paper {
        bitmap.fill(tiny_skia::Color::WHITE)
    }
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut bitmap.as_mut(),
    );
    let mut pixels = bitmap.take();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2)
    }
    Ok(Picture {
        width,
        height,
        pixels,
    })
}
pub(super) fn font(bytes: &[u8], edge: u32, ink: Ink) -> Result<Picture, Trouble> {
    let mut db = Database::new();
    db.load_font_data(bytes.to_owned());
    let family = db
        .faces()
        .next()
        .and_then(|f| f.families.first())
        .ok_or(Trouble::Broken)?
        .0
        .to_owned();
    let family = family
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    db.set_serif_family(family.clone());
    let sample = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="730" height="465">
 <g font-family="{family}" fill="#{:06x}">
 <text x="24" y="45" font-size="30">{family}</text>
 <text x="20" y="177" font-size="114">{}</text>
 <text x="24" y="241" font-size="38">{}</text>
 <text x="24" y="304" font-size="34">ABCDEFGHIJKLMNOPQRSTUVWXYZ</text>
 <text x="24" y="362" font-size="39">abcdefghijklmnopqrstuvwxyz</text>
 <text x="24" y="430" font-size="43">0123456789 !?@$%&amp; ( )</text>
 </g></svg>"##,
        ink.text,
        trellis_words::words().font_letters,
        trellis_words::words().font_sentence
    );
    render(
        sample.as_bytes(),
        edge,
        false,
        &FontdbResolver::new(move || db),
    )
}
#[test]
fn svg_premultiplies_and_converts_to_bgra() {
    let p=svg(br##"<svg xmlns="http://www.w3.org/2000/svg" width="5" height="2"><rect width="5" height="2" fill="#ff0000" opacity=".5"/></svg>"##,100,false).unwrap();
    assert_eq!((p.width, p.height), (100, 40));
    assert_eq!(&p.pixels[..4], &[0, 0, 128, 128]);
}
#[test]
fn text_stays_without_the_font_it_asks_for() {
    for family in ["Nobody Has This, serif", "Nobody Has This", "monospace"] {
        let picture = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><text x="4" y="30" font-size="30" font-family="{family}">Ab</text></svg>"##
        );
        let p = svg(picture.as_bytes(), 80, true).unwrap();
        assert!(p.pixels.iter().any(|&v| v < 100), "{family}");
    }
}
