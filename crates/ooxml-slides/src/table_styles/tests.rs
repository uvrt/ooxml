#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");
const RELS: &str = "ppt/_rels/presentation.xml.rels";

/// The fixture deck with a `ppt/tableStyles.xml` of its own (`def` the medium style, one style
/// of its own, and a copy of a built-in one under its GUID).
fn deck_with_styles() -> Deck {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"><a:tblStyle styleId="{11111111-2222-3333-4444-555555555555}" styleName="Acme   Table"/><a:tblStyle styleId="{2D5ABB26-0587-4C30-8999-92F81FD0307C}"/><a:tblStyle styleId="{11111111-2222-3333-4444-555555555555}" styleName="Again"/></a:tblStyleLst>"#;
    let rels = String::from_utf8(package.read_owned(RELS).unwrap().unwrap()).unwrap().replace(
        "</Relationships>",
        r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles" Target="tableStyles.xml"/></Relationships>"#,
    );
    let package = package
        .with_bytes("ppt/tableStyles.xml", Arc::from(styles.as_bytes()))
        .with_bytes(RELS, Arc::from(rels.as_bytes()));
    Deck::read(package).unwrap()
}

#[test]
fn a_decks_own_styles_come_first_then_the_built_in_ones_it_does_not_define() {
    let entries = deck_with_styles().table_style_entries().unwrap();
    // its own (an id met again left out), the built-in it copies named as PowerPoint names it
    assert_eq!(entries[0].name, "Acme   Table");
    assert!(!entries[0].builtin);
    assert_eq!(
        (entries[1].name.as_str(), entries[1].builtin),
        ("No Style, No Grid", true)
    );
    assert_eq!(entries.len(), 2 + 73);
    let defaults: Vec<&str> = entries.iter().filter(|e| e.default).map(|e| e.name.as_str()).collect();
    assert_eq!(defaults, ["Medium Style 2 - Accent 1"]);
}

#[test]
fn a_style_is_found_by_its_guid_in_any_case_or_by_a_name_spelt_loosely() {
    let deck = deck_with_styles();
    let found = |s: &str| deck.find_table_style(s).unwrap();
    assert_eq!(
        found("{5c22544a-7ee6-4342-b048-85bdc9fd1c3a}"),
        Ok("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}".to_owned())
    );
    // case, runs of spaces and the dash's kind do not matter
    assert_eq!(
        found(" acme table "),
        Ok("{11111111-2222-3333-4444-555555555555}".to_owned())
    );
    assert_eq!(
        found("light style 1 \u{2013}accent 1"),
        found("Light Style 1 - Accent 1")
    );
    assert!(found("Light Style 1 - Accent 1").is_ok());
    assert_eq!(found("  "), Err(TableStyleMissing::Blank));
    assert_eq!(
        found("{00000000-0000-0000-0000-000000000000}"),
        Err(TableStyleMissing::Id(
            "{00000000-0000-0000-0000-000000000000}".to_owned()
        ))
    );
    assert_eq!(
        found("Nope"),
        Err(TableStyleMissing::Name {
            given: "Nope".to_owned(),
            own: vec!["Acme   Table".to_owned()]
        })
    );
}

#[test]
fn an_id_is_named_back_and_one_no_one_has_is_none() {
    let deck = deck_with_styles();
    let entry = deck
        .table_style_of("{5940675a-b579-460e-94d1-54222c63f5da}")
        .unwrap()
        .unwrap();
    assert_eq!(entry.name, "No Style, Table Grid");
    assert_eq!(
        deck.table_style_of("{00000000-0000-0000-0000-000000000000}").unwrap(),
        None
    );
}

#[test]
fn a_name_key_puts_one_spaced_dash_and_single_spaces_in_lower_case() {
    assert_eq!(
        name_key("  Medium  Style 2\u{2014}  Accent 1 "),
        "medium style 2 - accent 1"
    );
    assert_eq!(name_key("a--b"), "a - - b");
    assert!(is_guid("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"));
    assert!(!is_guid("{5C22544A-7EE6-4342-B048-85BDC9FD1C3}"));
}
