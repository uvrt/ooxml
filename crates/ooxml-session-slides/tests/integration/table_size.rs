//! A new table's text takes the deck's default text size (decision table-default-size-2027-01-02):
//! `ppt_set_theme`'s `default_text` or a template's own default text box, however the table is made,
//! on every run and every empty cell; a size in the call goes first, a deck without one is as before.

use crate::common::{call, session, DECK};
use crate::table_styles::{ok, open, package, part};
use ooxml_opc::{Limits, Package};
use ooxml_session::Session;
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

const TWO_MASTERS: &[u8] =
    include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const SAID: &str = "text 12 pt, the deck's default";

fn sized(s: &Session, size: f64) -> String {
    let doc = open(s, DECK);
    ok(s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": size}}));
    doc
}

/// The tables of these tests on the deck's slides, in their order (the deck has others).
fn tables(s: &Session, doc: &str) -> Vec<String> {
    let package = package(s, doc);
    let deck = Deck::read(package.clone()).unwrap();
    let slides = deck.slides().iter().map(|slide| part(&package, &slide.part));
    let tables = |xml: String| -> Vec<String> {
        let ends = xml.match_indices("</a:tbl>").map(|(at, _)| at);
        let tables = ends.map(|to| xml[xml[..to].rfind("<a:tbl>").unwrap()..to].to_owned());
        tables
            .filter(|table| ["Pier", "Berth"].iter().any(|word| table.contains(word)))
            .collect()
    };
    slides.flat_map(tables).collect()
}

/// Every run and every end mark of `table` states `size`, and every cell has one.
#[track_caller]
fn all_sized(table: &str, size: &str) {
    for cell in table.split("<a:tc>").skip(1) {
        let marks = cell.matches("<a:rPr").count() + cell.matches("<a:endParaRPr").count();
        assert!(cell.contains("<a:endParaRPr"), "{cell}");
        assert_eq!(cell.matches(&format!(r#" sz="{size}""#)).count(), marks, "{cell}");
        assert_eq!(cell.matches(" sz=").count(), marks, "{cell}");
    }
}

fn given(doc: &str) -> Value {
    json!({"doc": doc, "slide": "s:256", "box": {"x": 40, "y": 200, "w": 400, "h": 90},
           "data": [["Pier", "Boats"], ["North"], ["South", "6"]]})
}

#[test]
fn a_new_table_and_what_is_put_in_it_later_has_the_decks_default_size() {
    let s = session();
    let doc = sized(&s, 12.0);
    let reply = ok(&s, "ppt_add_table", given(&doc));
    let summary = reply["summary"].as_str().unwrap();
    assert!(summary.contains(SAID), "{summary}");
    assert_eq!(reply["data"]["heights"], json!([21.6, 21.6, 21.6]));
    all_sized(&tables(&s, &doc)[0], "1200");
    // what comes later: a row, a column, a text in a cell that was empty
    let table = reply["created"][0].clone();
    for change in [
        json!({"action": "insert_row"}),
        json!({"action": "insert_column"}),
        json!({"action": "set_cells", "cells": [{"row": 1, "col": 1, "text": "4"}, {"row": 3, "col": 2, "text": "9"}]}),
    ] {
        let mut change = change;
        change["doc"] = json!(doc);
        change["target"] = table.clone();
        ok(&s, "ppt_edit_table", change);
    }
    all_sized(&tables(&s, &doc)[0], "1200");
    // it is no departure from the template: the deck's other table is told, as before
    let found = ok(&s, "check", json!({"doc": doc, "include": ["template"]}));
    let template = found["data"]["template"].to_string();
    assert!(!template.contains(table.as_str().unwrap()), "{found}");
}

#[test]
fn the_calls_size_goes_first_and_a_deck_without_a_default_is_as_before() {
    let s = session();
    let doc = sized(&s, 12.0);
    let mut own = given(&doc);
    own["size"] = json!(10);
    let reply = ok(&s, "ppt_add_table", own);
    assert!(!reply["summary"].as_str().unwrap().contains("default"), "{reply}");
    all_sized(&tables(&s, &doc)[0], "1000");
    for size in [None, Some(0)] {
        let doc = open(&s, DECK);
        if let Some(size) = size {
            ok(&s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": 12}}));
            ok(&s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": size}}));
        }
        let reply = ok(&s, "ppt_add_table", given(&doc));
        assert!(!reply["summary"].as_str().unwrap().contains("default"), "{reply}");
        assert_eq!(reply["data"]["heights"], json!([28.8, 28.8, 28.8]));
        assert!(!tables(&s, &doc)[0].contains(" sz="));
    }
}

#[test]
fn a_measured_a_continued_and_a_drafted_table_have_it_on_every_slide() {
    let s = session();
    let doc = sized(&s, 12.0);
    let mut measured = given(&doc);
    measured["measure"] = json!(true);
    let reply = ok(&s, "ppt_add_table", measured);
    assert_eq!(reply["data"]["heights"], json!([21.6, 21.6, 21.6]), "{reply}");
    assert!(reply["summary"].as_str().unwrap().contains(SAID), "{reply}");
    let rows: Vec<Value> = (0..12).map(|n| json!([format!("Berth {n}"), ""])).collect();
    let mut long = given(&doc);
    (long["data"], long["continue"]) = (json!(rows), json!(true));
    let reply = ok(&s, "ppt_add_table", long);
    assert!(reply["summary"].as_str().unwrap().contains(SAID), "{reply}");
    let placed = tables(&s, &doc);
    assert!(placed.len() > 2, "{reply}");
    let markdown = "# Piers\n\n| Pier | Boats |\n|---|---|\n| North | |\n";
    ok(&s, "ppt_draft_slides", json!({"doc": doc, "markdown": markdown}));
    let all = tables(&s, &doc);
    assert_eq!(all.len(), placed.len() + 1);
    all.iter().for_each(|table| all_sized(table, "1200"));
}

#[test]
fn a_templates_own_default_counts_on_the_slides_of_its_master_alone() {
    let text =
        r#"<a:txDef><a:spPr/><a:bodyPr/><a:lstStyle><a:defPPr><a:defRPr sz="1050"/></a:defPPr></a:lstStyle></a:txDef>"#;
    let name = "ppt/theme/theme2.xml";
    let deck = Package::open(Arc::from(TWO_MASTERS), &Limits::default()).unwrap();
    let theme = part(&deck, name);
    let from = theme.find("<a:objectDefaults").unwrap();
    let to = theme.find("<a:extraClrSchemeLst").unwrap();
    let theme = format!(
        "{}<a:objectDefaults>{text}</a:objectDefaults>{}",
        &theme[..from],
        &theme[to..]
    );
    let s = session();
    let doc = open(
        &s,
        &deck.with_bytes(name, Arc::from(theme.into_bytes())).save().unwrap(),
    );
    let listed = ok(&s, "describe", json!({"doc": doc}))["data"]["slides"].clone();
    for (slide, size) in [(0, None), (2, Some("10.5"))] {
        let mut add = given(&doc);
        add["slide"] = listed[slide]["id"].clone();
        let reply = ok(&s, "ppt_add_table", add);
        let said = reply["summary"].as_str().unwrap();
        assert_eq!(said.contains("the deck's default"), size.is_some(), "{said}");
        assert!(
            size.is_none_or(|size| said.contains(&format!("text {size} pt"))),
            "{said}"
        );
    }
    let made = tables(&s, &doc);
    assert!(!made[0].contains(" sz="));
    all_sized(&made[1], "1050");
}

#[test]
fn a_table_copied_keeps_the_size_it_has() {
    let s = session();
    let doc = open(&s, DECK);
    ok(&s, "ppt_add_table", given(&doc));
    ok(&s, "ppt_set_theme", json!({"doc": doc, "default_text": {"size": 12}}));
    let copied = call(
        &s,
        "ppt_manage_slides",
        json!({"doc": doc, "action": "duplicate", "slide": "s:256"}),
    );
    assert_eq!(copied["ok"], json!(true), "{copied}");
    let all = tables(&s, &doc);
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|table| !table.contains(" sz=")));
}
