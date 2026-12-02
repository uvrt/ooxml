#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::Limits;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

fn deck(edits: &[(&str, &str, &str)]) -> Deck {
    let mut package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    for (part, old, new) in edits {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(old), "{old}");
        package = package.with_bytes(part, Arc::from(text.replacen(old, new, 1).into_bytes()));
    }
    Deck::read(package).unwrap()
}

fn said(deck: &Deck) -> Vec<String> {
    check(deck).iter().map(ToString::to_string).collect()
}

#[test]
fn a_sound_deck_has_no_problems() {
    assert!(said(&deck(&[])).is_empty());
}

/// The words and order 0.1's `validate.check()` gives for the same deck
/// (agent-work/arch-review-2026-11/ph4-t1/validate_case.py).
#[test]
fn each_problem_is_worded_as_0_1_words_it() {
    const TABLE: &str = concat!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="9" name="t"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>"#,
        r#"<p:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">"#,
        r#"<a:tbl><a:tblGrid><a:gridCol w="1"/><a:gridCol w="1"/></a:tblGrid><a:tr h="1"><a:tc/></a:tr><a:tr h="1"><a:tc gridSpan="3"/><a:tc/></a:tr></a:tbl>"#,
        r#"</a:graphicData></a:graphic></p:graphicFrame></p:spTree>"#
    );
    let slide = "ppt/slides/slide1.xml";
    let broken = deck(&[
        (
            slide,
            r#"<p:cNvSpPr txBox="1"/><p:nvPr/>"#,
            r#"<p:nvPr/><p:cNvSpPr txBox="1"/>"#,
        ),
        (slide, "<p:bgPr>", r#"<p:bgPr r:id="rId99">"#),
        (slide, "</p:spTree>", TABLE),
        (
            "ppt/presentation.xml",
            r#"<p:sldId id="256" r:id="rId2"/>"#,
            r#"<p:sldId id="256" r:id="rId2"/><p:sldId id="256" r:id="rId2"/><p:sldId id="x" r:id="rId2"/>"#,
        ),
    ]);
    assert_eq!(
        said(&broken),
        [
            "[child-order] ppt/slides/slide1.xml: p:cNvSpPr in p:nvSpPr",
            "[slide-list] ppt/presentation.xml: sldId 'x'",
            "[slide-list] ppt/presentation.xml: sldId 256 repeated",
            "[slide-list] ppt/presentation.xml: two entries for ppt/slides/slide1.xml",
            "[table-grid] ppt/slides/slide1.xml: a merge runs past the table",
            "[table-grid] ppt/slides/slide1.xml: a row has 1 cells for 2 grid columns",
            "[unknown-relationship-id] ppt/slides/slide1.xml: p:bgPr/@r:id=rId99",
        ]
    );
}
