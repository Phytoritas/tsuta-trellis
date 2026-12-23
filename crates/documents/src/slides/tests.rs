use super::*;
use crate::flow::tests::*;
#[test]
fn presentation_order_geometry_and_chart_cache() {
    apartment(|| {
        let bytes = zip(&[
            (
                "ppt/presentation.xml",
                r#"<presentation xmlns:r="r"><sldIdLst><sldId id="5" r:id="a"/><sldId id="4" r:id="b"/></sldIdLst><sldSz cx="12192000" cy="6858000"/></presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships><Relationship Id="a" Target="slides/s2.xml"/><Relationship Id="b" Target="slides/s1.xml"/></Relationships>"#,
            ),
            (
                "ppt/slides/s2.xml",
                r#"<sld><cSld><spTree><graphicFrame><xfrm><off x="0" y="0"/><ext cx="12192000" cy="6858000"/></xfrm><chart id="chart1"/></graphicFrame><sp><txBody><p><r><t>second</t></r></p></txBody></sp></spTree></cSld></sld>"#,
            ),
            ("ppt/slides/s1.xml", "<sld><p><r><t>first</t></r></p></sld>"),
            (
                "ppt/slides/_rels/s2.xml.rels",
                r#"<Relationships><Relationship Id="chart1" Target="../charts/chart.xml"/></Relationships>"#,
            ),
            (
                "ppt/charts/chart.xml",
                "<chartSpace><barChart><ser><val><numCache><pt><v>17</v></pt><pt><v>3</v></pt></numCache></val></ser></barChart></chartSpace>",
            ),
        ]);
        let mut doc = open(Path::new("a.ppsx"), &bytes, Ink::default()).unwrap();
        assert_eq!(doc.sizes(), &[(960., 540.); 2]);
        assert_eq!(read(&mut *doc), "secondfirst");
        assert!(
            doc.draw(0, 320)
                .unwrap()
                .pixels
                .iter()
                .filter(|&&v| v < 220)
                .count()
                > 1000
        );
        assert!(doc.draw(2, 320).is_none());
    })
}
#[test]
fn odp_boxes_have_searchable_text() {
    apartment(|| {
        let bytes = zip(&[(
            "content.xml",
            r#"<body><presentation><page><frame width="7cm" height="4cm"><text-box><p>표지</p></text-box></frame></page></presentation></body>"#,
        )]);
        let mut doc = open(Path::new("sample.odp"), &bytes, Ink::default()).unwrap();
        assert_eq!(read(&mut *doc), "표지");
        assert!(doc.draw(0, 320).unwrap().pixels.iter().any(|&v| v < 220))
    })
}

#[test]
fn odp_uses_slide_master_not_handout_dimensions() {
    apartment(|| {
        let bytes = zip(&[
            (
                "content.xml",
                r#"<body><presentation><page master-page-name="main"/></presentation></body>"#,
            ),
            (
                "styles.xml",
                r#"<styles><page-layout name="handout"><page-layout-properties page-width="612pt" page-height="792pt"/></page-layout><page-layout name="screen"><page-layout-properties page-width="960pt" page-height="540pt"/></page-layout><master-page name="main" page-layout-name="screen"/></styles>"#,
            ),
        ]);
        let doc = open(Path::new("test.odp"), &bytes, Ink::default()).unwrap();
        assert_eq!(doc.sizes(), &[(960., 540.)]);
    })
}
