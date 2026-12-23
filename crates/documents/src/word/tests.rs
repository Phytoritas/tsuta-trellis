use super::*;
use crate::flow::tests::*;
#[test]
fn final_text_only_preserves_math_and_box_even_on_page_break() {
    apartment(|| {
        let bytes = zip(&[(
            "word/document.xml",
            r#"<document xmlns="word"><body>
        <p><r><AlternateContent><Choice><drawing><anchor><extent cx="2000000" cy="300000"/><txbxContent><p><r><t>표지</t></r></p></txbxContent></anchor></drawing></Choice></AlternateContent></r><r><br type="page"/></r></p>
        <p><ins><r><t>actual</t></r></ins><del><r><t>obsolete</t></r></del><oMath><f><num><r><t>x</t></r></num><den><r><t>y</t></r></den></f></oMath></p>
        <sectPr><pgSz w="12240" h="15840"/></sectPr></body></document>"#,
        )]);
        let mut doc = open(Path::new("sample.DOCM"), &bytes, Ink::default()).unwrap();
        assert_eq!(doc.sizes(), &[(612., 792.)]);
        let mut pages = Vec::new();
        doc.text(&mut |n, s| {
            pages.push((n, s.to_owned()));
            true
        });
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].1.trim(), "표지");
        assert_eq!(pages[1].1.trim(), "actual(x)/(y)");
        assert!(doc.draw(0, 300).unwrap().pixels.iter().any(|&v| v < 200));
    })
}
#[test]
fn rtf_groups_unicode_and_skip_destinations() {
    apartment(|| {
        let mut doc=open(Path::new("sample.rtf"),br"{\rtf1\ansi\uc1{\fonttbl{\f0 serif;}}abc {\b \u-10916?\u-20992?}{\*\unknown hidden}\par \ansicpg949\'c7\'d1\'b1\'db}",Ink::default()).unwrap();
        assert_eq!(read(&mut *doc), "abc 한글\n한글");
        assert!(doc.draw(0, 240).is_some())
    })
}
#[test]
fn odt_style_and_locked_document() {
    apartment(|| {
        let bytes = zip(&[(
            "content.xml",
            r#"<document><body><text><h>Header</h><p>one<s c="2"/>two</p></text></body></document>"#,
        )]);
        let mut doc = open(Path::new("sample.odt"), &bytes, Ink::default()).unwrap();
        assert_eq!(read(&mut *doc), "Header\none  two");
        assert!(matches!(
            open(
                Path::new("sample.docx"),
                b"\xd0\xcf\x11\xe0",
                Ink::default()
            ),
            Err(Trouble::Locked)
        ));
    })
}
