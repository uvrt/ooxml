#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::looks::Worn;
use serde_json::json;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const LOOK: &str = r#"<a:ext uri="urn:uvrt:pptx-agent:looks:v1"><uvl:worn xmlns:uvl="urn:uvrt:pptx-agent:looks:v1" look="card" gave="fill bg1" own=""/></a:ext>"#;

fn shape(extensions: &str) -> Element {
    let xml = format!(
        r#"<p:sp {NS}><p:nvSpPr><p:cNvPr id="2" name="Tile"><a:extLst>{extensions}</a:extLst></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#
    );
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    Element::clone(tree.root())
}

fn scale(name: Option<&str>, fill: &str, min: i64) -> Map<String, Value> {
    let mut out = Map::new();
    out.extend(name.map(|name| ("name".to_owned(), json!(name))));
    out.insert("steps".into(), json!([{"fill": fill, "min": min}]));
    out
}

#[test]
fn a_scale_is_kept_once_by_its_name_and_beside_a_look() {
    let first = with_scale(&shape(LOOK), &scale(Some("Score"), "F4B6B6", 1)).unwrap();
    assert_eq!(scales_of(&first), [scale(Some("Score"), "F4B6B6", 1)]);
    assert!(Worn::of(&first).is_some());
    assert_eq!(with_scale(&first, &scale(Some("Score"), "F4B6B6", 1)), None);
    let second = with_scale(&first, &scale(Some("Score"), "A8D8B0", 3)).unwrap();
    assert_eq!(scales_of(&second), [scale(Some("Score"), "A8D8B0", 3)]);
    let third = with_scale(&second, &scale(Some("Risk"), "FFE08A", 1)).unwrap();
    assert_eq!(scales_of(&third).len(), 2);
    assert!(Worn::of(&third).is_some());
}

#[test]
fn scales_without_a_name_are_told_apart_by_their_colours() {
    let one = with_scale(&shape(""), &scale(None, "F4B6B6", 1)).unwrap();
    let two = with_scale(&one, &scale(None, "A8D8B0", 1)).unwrap();
    assert_eq!(scales_of(&two).len(), 2);
    let again = with_scale(&two, &scale(None, "F4B6B6", 5)).unwrap();
    assert_eq!(scales_of(&again), [scale(None, "A8D8B0", 1), scale(None, "F4B6B6", 5)]);
}

#[test]
fn the_newest_are_kept_and_one_too_long_is_not() {
    let mut now = shape("");
    for n in 0..6 {
        now = with_scale(&now, &scale(Some(&format!("Scale {n}x")), "F4B6B6", n)).unwrap();
    }
    let kept = scales_of(&now);
    assert_eq!(kept.len(), KEPT);
    assert_eq!(kept[0]["name"], "Scale 2x");
    assert_eq!(with_scale(&now, &scale(Some(&"x".repeat(LONGEST)), "F4B6B6", 1)), None);
}

#[test]
fn a_record_that_is_none_is_passed_over_and_replaced() {
    let of = |held: &str| format!(r#"<a:ext uri="{SCALES_URI}">{held}</a:ext>"#);
    let ours = |is: &str| format!(r#"<uvs:scale xmlns:uvs="{SCALES_URI}" is="{is}"/>"#);
    for held in [
        String::new(),
        "<a:other/>".to_owned(),
        ours("no json"),
        ours("[1]"),
        ours(&"1".repeat(LONGEST + 1)),
    ] {
        let found = shape(&of(&held));
        assert_eq!(scales_of(&found), [], "{held}");
        let with = with_scale(&found, &scale(Some("Score"), "F4B6B6", 1)).unwrap();
        assert_eq!(scales_of(&with).len(), 1, "{held}");
    }
}
