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

/// A validator kept across versions finds what a fresh check finds: a part's problems found
/// again where it or its relationships changed, the package's where a relationships part
/// changed or a part was added or removed.
#[test]
fn a_kept_validator_finds_what_a_fresh_check_finds() {
    let slide = "ppt/slides/slide1.xml";
    let rels = "ppt/slides/_rels/slide1.xml.rels";
    let sound = deck(&[]);
    let edited = |package: &Package, part: &str, old: &str, new: &str| {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(old), "{old}");
        package.with_bytes(part, Arc::from(text.replacen(old, new, 1).into_bytes()))
    };
    let opened = sound.package().clone();
    // the slide names a relationship it does not have
    let named = edited(&opened, slide, "<p:bgPr>", r#"<p:bgPr r:id="rId99">"#);
    // its relationships part gains it, to a part that is not there: the slide unchanged
    let target = r#"<Relationship Id="rId99" Type="x/image" Target="../media/none.png"/></Relationships>"#;
    let related = edited(&named, rels, "</Relationships>", target);
    // and both back as they were
    let back = related
        .with_bytes(slide, opened.read(slide).unwrap().unwrap())
        .with_bytes(rels, opened.read(rels).unwrap().unwrap());
    // a part added with no content type, then removed again
    let added = back.with_bytes("ppt/extra.bin", Arc::from(&b"x"[..]));
    let removed = added.without("ppt/extra.bin").unwrap();
    let validator = Validator::default();
    let mut found = Vec::new();
    for (n, package) in [opened, named, related, back, added, removed].into_iter().enumerate() {
        let now = Deck::read(package).unwrap();
        found.push(check(&now));
        assert_eq!(validator.check(&now), found[n], "version {n}");
    }
    assert!(found[0].is_empty() && found[3].is_empty() && found[5].is_empty());
    assert_eq!(found[1][0].code, "unknown-relationship-id");
    assert_eq!(found[2][0].code, "dangling-relationship");
    assert_eq!(found[4][0].code, "no-content-type");
    assert_eq!(validator.check(&sound), check(&sound), "the deck opened again");
}

/// Not 0.1's: PowerPoint does not open a deck whose `a:tableStyleId` is no GUID
/// (`table-plain.json`); a table without one is sound, and one in small letters.
#[test]
fn a_table_style_id_that_is_no_guid_is_a_problem() {
    let with = |properties: &str| {
        let table = format!("<a:tbl>{properties}<a:tblGrid/></a:tbl></p:spTree>");
        said(&deck(&[("ppt/slides/slide1.xml", "</p:spTree>", &table)]))
    };
    assert!(with("<a:tblPr/>").is_empty());
    let small = "{11111111-2222-4333-8444-5555555555ab}";
    assert!(with(&format!("<a:tblPr><a:tableStyleId>{small}</a:tableStyleId></a:tblPr>")).is_empty());
    for broken in [
        "<a:tableStyleId/>",
        "<a:tableStyleId> </a:tableStyleId>",
        "<a:tableStyleId>Medium</a:tableStyleId>",
    ] {
        let found = with(&format!("<a:tblPr>{broken}</a:tblPr>"));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("[table-style] ppt/slides/slide1.xml: a table whose a:tableStyleId is no"),
            "{found:?}"
        );
    }
}
