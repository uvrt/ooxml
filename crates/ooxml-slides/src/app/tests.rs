#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::Limits;

/// pptx2svg's frozen sample: six slides, `app.xml` listing their titles.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

fn app(package: &Package) -> String {
    String::from_utf8(package.tree("docProps/app.xml").unwrap().unwrap().write()).unwrap()
}

#[test]
fn a_slide_title_is_its_title_placeholder_text() {
    let summary = deck_summary(&deck());
    assert_eq!(summary.titles[0], "md-pptx サンプル");
    assert_eq!(summary.titles.len(), 6);
    assert!(summary.paragraphs > 0 && summary.words >= summary.paragraphs);
}

#[test]
fn a_title_changed_is_written_into_the_titles_and_nothing_else_is() {
    let opened = deck();
    let tree = opened.package().tree("ppt/slides/slide1.xml").unwrap().unwrap();
    let edited = String::from_utf8(tree.write())
        .unwrap()
        .replacen("md-pptx サンプル", "Plan", 1);
    let package = opened
        .package()
        .with_tree(
            "ppt/slides/slide1.xml",
            ooxml_xml::parse(edited.as_bytes(), &ooxml_xml::Limits::default()).unwrap(),
        )
        .unwrap();
    let saved = saved_with_app(&Deck::read(package).unwrap(), &opened).unwrap();
    let before = app(opened.package());
    let after = app(&saved);
    // the file listed no slide titles (a count of 0): the group gets the six, as 0.1 writes it
    let titles: String = summary_titles(&saved)
        .iter()
        .map(|t| format!("<vt:lpstr>{t}</vt:lpstr>"))
        .collect();
    assert!(titles.starts_with("<vt:lpstr>Plan</vt:lpstr>"));
    let want = before
        .replace(
            "<vt:lpstr>Slide Titles</vt:lpstr></vt:variant><vt:variant><vt:i4>0</vt:i4>",
            "<vt:lpstr>Slide Titles</vt:lpstr></vt:variant><vt:variant><vt:i4>6</vt:i4>",
        )
        .replace(
            r#"<vt:vector size="1" baseType="lpstr"><vt:lpstr>Office Theme</vt:lpstr>"#,
            &format!(r#"<vt:vector size="7" baseType="lpstr"><vt:lpstr>Office Theme</vt:lpstr>{titles}"#),
        );
    assert_eq!(after, want);
    // nothing the part describes changed: its bytes kept
    let same = saved_with_app(&opened, &opened).unwrap();
    assert!(same.changed_parts(opened.package()).is_empty());
}

fn summary_titles(package: &Package) -> Vec<String> {
    deck_summary(&Deck::read(package.clone()).unwrap()).titles
}
