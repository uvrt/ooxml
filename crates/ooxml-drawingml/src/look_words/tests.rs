#![allow(clippy::unwrap_used)]

use super::{edge, fill, joined, line, text};
use crate::read::table_style::table_style;
use crate::source::Outline;
use crate::table_styles::Region;
use ooxml_colour::SourceColour;
use ooxml_xml::{parse, Limits};

/// The pieces of a region of a made-up style that states `cell` and `text`.
fn region(cell: &str, words: &str) -> crate::table_styles::RegionStyle {
    let xml = format!(
        r#"<a:tblStyle xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" styleId="{{1}}"><a:firstRow><a:tcTxStyle {words}</a:tcTxStyle><a:tcStyle>{cell}</a:tcStyle></a:firstRow></a:tblStyle>"#
    );
    let tree = parse(xml.as_bytes(), &Limits::default()).unwrap();
    table_style(tree.root())
        .unwrap()
        .region(Region::FirstRow)
        .unwrap()
        .clone()
}

#[test]
fn a_fill_is_said_as_the_tools_take_it() {
    let said = |inner: &str| fill(&region(&format!("<a:fill>{inner}</a:fill>"), ">").fill.unwrap());
    let shaded = r#"<a:solidFill><a:schemeClr val="tx1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill>"#;
    assert_eq!(said(shaded), "fill tx1 lumMod=75%");
    assert_eq!(said("<a:noFill/>"), "fill none");
    let stops = r#"<a:gsLst><a:gs pos="0"><a:schemeClr val="accent1"/></a:gs><a:gs pos="100000"><a:srgbClr val="0a0b0c"/></a:gs></a:gsLst>"#;
    let along = format!(r#"<a:gradFill>{stops}<a:lin ang="5400000"/></a:gradFill>"#);
    assert_eq!(said(&along), "fill accent1 > #0A0B0C 90");
    let around = format!(r#"<a:gradFill>{stops}<a:path path="circle"/></a:gradFill>"#);
    assert_eq!(said(&around), "fill accent1 > #0A0B0C radial");
    let three = |middle: u32| {
        let stop = |at: u32, slot: &str| format!(r#"<a:gs pos="{at}"><a:schemeClr val="{slot}"/></a:gs>"#);
        let list = [stop(0, "accent1"), stop(middle, "accent2"), stop(100_000, "accent3")].concat();
        said(&format!(
            r#"<a:gradFill><a:gsLst>{list}</a:gsLst><a:lin ang="5400000"/></a:gradFill>"#
        ))
    };
    assert_eq!(three(50_000), "fill accent1 > accent2 > accent3 90");
    assert_eq!(three(75_000), "fill accent1 > accent2 75% > accent3 90");
}

#[test]
fn a_line_is_its_colour_its_points_and_its_dash() {
    let said = |inner: &str| {
        let borders = region(&format!("<a:tcBdr><a:top>{inner}</a:top></a:tcBdr>"), ">").borders;
        edge("top", &borders.top.unwrap())
    };
    let hex = r#"<a:solidFill><a:srgbClr val="DDE5DF"/></a:solidFill>"#;
    assert_eq!(said(&format!(r#"<a:ln w="9525">{hex}</a:ln>"#)), "top #DDE5DF 0.75");
    let dashed = format!(r#"<a:ln w="19050">{hex}<a:prstDash val="dash"/></a:ln>"#);
    assert_eq!(said(&dashed), "top #DDE5DF 1.5 dash");
    assert_eq!(said("<a:ln><a:noFill/></a:ln>"), "top none");
    assert_eq!(
        said(r#"<a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef>"#),
        "top theme"
    );
    let bare = Outline {
        width: Some(12_700.0),
        ..Outline::default()
    };
    assert_eq!(line("line", &bare), "line 1");
}

#[test]
fn text_says_only_what_is_stated() {
    let said = region("", r#"b="on" i="off"><a:schemeClr val="bg1"/>"#).text.unwrap();
    let words = text(said.colour.as_ref(), None, said.bold, said.italic);
    assert_eq!(words.as_deref(), Some("text bg1 bold not italic"));
    assert_eq!(text(None, None, None, None), None);
    let figure = text(Some(&SourceColour::scheme("tx1")), Some(32.0), Some(true), None).unwrap();
    assert_eq!(joined(&["fill none".to_owned(), figure]), "fill none; text tx1 32 bold");
}
