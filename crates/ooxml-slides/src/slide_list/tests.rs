#![allow(clippy::unwrap_used, clippy::expect_used)]

// The byte-for-byte comparison with 0.1 (add, move, delete, duplicate on sections, custom shows,
// links, notes, creation ids) is ooxml-tools-slides' `slides::tests`; these are the edges it
// does not reach.

use super::*;
use ooxml_opc::Limits;

/// test_golden's pilot-retrospective.pptx: four slides (256-259), the third with notes.
const DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
);
const PRES: &str = "ppt/presentation.xml";

fn deck() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

fn with_text(package: &Package, part: &str, old: &str, new: &str) -> Package {
    let was = text(package, part);
    assert!(was.contains(old), "{part}: {old}");
    package.with_bytes(part, Arc::from(was.replacen(old, new, 1).into_bytes()))
}

#[test]
fn a_slide_reaches_its_notes_and_layout_but_not_the_other_slides() {
    let reached = reachable_from(&deck(), "ppt/slides/slide3.xml");
    assert!(reached.contains("ppt/notesSlides/notesSlide1.xml"), "{reached:?}");
    assert!(reached.contains("ppt/slideLayouts/slideLayout2.xml"), "{reached:?}");
    assert!(!reached.contains("ppt/slides/slide4.xml"), "{reached:?}");
}

#[test]
fn a_slide_another_refers_to_other_than_by_a_hyperlink_is_not_deleted() {
    let package = with_text(
        &deck(),
        "ppt/slides/_rels/slide1.xml.rels",
        "</Relationships>",
        r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slide2.xml"/></Relationships>"#,
    );
    let package = with_text(
        &package,
        "ppt/slides/slide1.xml",
        "<p:nvPr/>",
        r#"<p:nvPr><p:custDataLst><p:tags r:id="rId99"/></p:custDataLst></p:nvPr>"#,
    );
    let error = with_removed(&package, PRES, 257).unwrap_err().to_string();
    assert!(error.contains("<tags>"), "{error}");
}

#[test]
fn a_slide_not_in_the_list_is_neither_moved_nor_removed() {
    assert!(with_moved(&deck(), PRES, 300, 0).is_err());
    assert!(with_removed(&deck(), PRES, 300).is_err());
}
