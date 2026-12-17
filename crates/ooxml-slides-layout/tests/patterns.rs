//! A pattern fill that states no colours, as PowerPoint draws it (decision
//! pattern-default-colours-2026-12-02; crates/ooxml-oracle/powerpoint/observations/
//! resolver-gaps-fills.json: "pattFill no colours" is fill patterned, fore 0,0,0, back
//! 255,255,255, black dots on white on screen, over the style's fillRef 3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_drawingml::resolve::Resolved;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_layout::{resolve_slide, Kind};
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

/// A slide of one rectangle: `fill` in its `spPr`, the theme's fill style 3 in its `p:style`.
fn slide(fill: &str) -> String {
    format!(
        r#"<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Box"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}</p:spPr><p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"/></p:style></p:sp></p:spTree></p:cSld></p:sld>"#
    )
}

/// The rectangle's fill as the resolver gives it.
fn fill_of(fill: &str) -> Resolved {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let package = package.with_bytes("ppt/slides/slide1.xml", Arc::from(slide(fill).into_bytes()));
    let deck = Deck::read(package).unwrap();
    let entry = deck.slides().first().unwrap();
    let resolved = resolve_slide(&deck, repo_office(), entry).unwrap().unwrap();
    let element = resolved
        .elements
        .iter()
        .find(|e| e.info.name.as_deref() == Some("Box"))
        .expect("the rectangle");
    let Kind::Shape(look) = &element.kind else {
        panic!("{:?}", element.kind);
    };
    look.fill.as_ref().expect("a fill").fill.clone()
}

#[test]
fn a_pattern_without_colours_is_black_on_white_in_powerpoint() {
    let Resolved::Pattern {
        preset,
        foreground,
        background,
    } = fill_of(r#"<a:pattFill prst="pct5"/>"#)
    else {
        panic!("not a pattern");
    };
    assert_eq!(preset, "pct5");
    assert_eq!(
        (foreground.hex(), background.hex()),
        ("#000000".into(), "#ffffff".into())
    );
}

#[test]
fn a_pattern_missing_one_colour_keeps_the_other() {
    let Resolved::Pattern {
        foreground, background, ..
    } = fill_of(r#"<a:pattFill prst="pct5"><a:fgClr><a:srgbClr val="ABCDEF"/></a:fgClr></a:pattFill>"#)
    else {
        panic!("not a pattern");
    };
    assert_eq!(
        (foreground.hex(), background.hex()),
        ("#abcdef".into(), "#ffffff".into())
    );
}
