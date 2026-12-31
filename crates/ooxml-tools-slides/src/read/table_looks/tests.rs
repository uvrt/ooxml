#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_slides::table_style_change::with_table_styles;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const MEDIUM: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

fn id(n: usize) -> String {
    format!("{{{n:08}-1111-4222-8333-444444444444}}")
}

/// `theme.table_styles` of a deck whose list holds `styles` (id, name, regions), `default` its `def`.
fn listed(styles: &[(String, &str, &str)], default: &str) -> Map<String, Value> {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let (package, part) = with_table_styles(&deck).unwrap();
    let style = |(id, name, regions): &(String, &str, &str)| {
        format!(r#"<a:tblStyle styleId="{id}" styleName="{name}">{regions}</a:tblStyle>"#)
    };
    let styles: String = styles.iter().map(style).collect();
    let xml = format!(
        r#"<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{default}">{styles}</a:tblStyleLst>"#
    );
    let deck = Deck::read(package.with_bytes(&part, Arc::from(xml.into_bytes()))).unwrap();
    let mut out = Map::new();
    insert_own(&deck, deck.design().unwrap().own_table_styles, &mut out).unwrap();
    out
}

fn no(edges: &[&str]) -> String {
    edges
        .iter()
        .map(|e| format!("<a:{e}><a:ln><a:noFill/></a:ln></a:{e}>"))
        .collect()
}

#[test]
fn a_style_is_said_region_by_region() {
    let sides = no(&["left", "right", "top", "bottom"]);
    let whole = format!(
        r#"<a:wholeTbl><a:tcStyle><a:tcBdr>{sides}<a:insideH><a:ln w="9525"><a:solidFill><a:srgbClr val="C9D6CD"/></a:solidFill></a:ln></a:insideH></a:tcBdr></a:tcStyle></a:wholeTbl>"#
    );
    let every = no(&["left", "right", "top", "bottom", "insideH", "insideV"]);
    let band = format!(r#"<a:band1H><a:tcStyle><a:tcBdr>{every}</a:tcBdr></a:tcStyle></a:band1H><a:lastRow/>"#);
    let header = r#"<a:firstRow><a:tcTxStyle b="on"><a:schemeClr val="bg1"/></a:tcTxStyle><a:tcStyle><a:fill><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:fill></a:tcStyle></a:firstRow>"#;
    let out = listed(&[(id(1), "House", &format!("{whole}{band}{header}"))], MEDIUM);
    // the whole table's edge that is left out is drawn 1 pt black; one without a line is not said
    let look =
        "whole: inside_h #C9D6CD 0.75; inside_v #000000 1 | header: fill accent2; text bg1 bold | band: all none";
    assert_eq!(Value::Object(out), json!({"own": [{"style": "House", "look": look}]}));
}

#[test]
fn the_default_comes_first_twins_have_their_ids_and_the_rest_are_counted() {
    let names = ["A", "Twin", "twin", "", "E", "F", "G", "H", "I", "Default"];
    let mut styles: Vec<_> = names.iter().enumerate().map(|(n, name)| (id(n), *name, "")).collect();
    styles.push((MEDIUM.to_owned(), "Medium Style 2 - Accent 1", ""));
    let out = listed(&styles, &id(9));
    let own = out["own"].as_array().unwrap();
    assert_eq!((own.len(), &out["more"]), (8, &json!(2)));
    assert_eq!(own[0], json!({"style": "Default", "look": ""}));
    assert_eq!(own[2], json!({"style": "Twin", "id": id(1), "look": ""}));
    assert_eq!(own[4], json!({"id": id(3), "look": ""}));
    assert_eq!(Value::Object(listed(&[], MEDIUM)), json!({"own": []}));
}
