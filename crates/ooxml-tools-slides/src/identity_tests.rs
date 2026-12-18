//! Test decks with shapes of the same XML (duplicate ids, as copy-paste leaves them), which
//! the parser makes one node under ooxml-xml's `share-all` (this crate's dev-dependency):
//! the tools must still tell them apart, by place, never by node identity.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, ShapeIndex};
use ooxml_xml::view::child;
use ooxml_xml::Element;
use std::sync::Arc;

/// A made-up deck to put a slide into (the arrange tests' deck).
const DECK: &[u8] = include_bytes!("shapes/arrange/arrange.pptx");
/// Its first slide's part (slide 256).
pub(crate) const SLIDE: &str = "ppt/slides/slide1.xml";

/// A made-up text box `Box` (`cNvPr@id` 2) at the origin, placeholder `ph` (`p:nvPr`'s
/// content), its one paragraph `text`.
pub(crate) fn sp(ph: &str, text: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Box"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// A slide whose shape tree holds `shapes`.
pub(crate) fn slide_xml(shapes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

/// The deck with slide 256 holding `shapes`.
pub(crate) fn package(shapes: &str) -> Package {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    package.with_bytes(SLIDE, Arc::from(slide_xml(shapes).into_bytes()))
}

/// Slide 256's root in `package`, its shape tree's children `a` and `b` checked to be one
/// node (as the parser shared them), and its shapes' local ids in order.
pub(crate) fn shared(package: &Package, a: usize, b: usize) -> (Arc<Element>, Vec<String>) {
    let root = Arc::clone(package.tree(SLIDE).unwrap().unwrap().root());
    let tree = child(child(&root, "cSld").unwrap(), "spTree").unwrap();
    let kids: Vec<&Arc<Element>> = tree.child_elements().collect();
    assert!(Arc::ptr_eq(kids[a], kids[b]), "one node (share-all)");
    let locals = ShapeIndex::of_part(&root)
        .shapes()
        .iter()
        .map(|s| s.local.clone())
        .collect();
    (root, locals)
}

/// Two title placeholders of the same XML: the first is the heading, the second a block.
#[test]
fn the_second_of_two_equal_titles_is_read() {
    let package = package(&format!(
        "{}{}",
        sp(r#"<p:ph type="title"/>"#, "Same"),
        sp(r#"<p:ph type="title"/>"#, "Same")
    ));
    shared(&package, 2, 3);
    let deck = Deck::read(package).unwrap();
    let entry = deck.slides().first().unwrap();
    let office = ooxml_fonts::testing::repo_office_tables();
    let text = crate::read::outline::outline(&deck, &office, &[entry]).unwrap();
    assert_eq!(text.matches("Same").count(), 2, "{text}");
}
