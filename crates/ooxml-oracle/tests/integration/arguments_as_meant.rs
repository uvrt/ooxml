//! Arguments a call should take, taken through a host session (round 80): a row named by a
//! key that differs from the record's by leading zeros or a letter prefix alone; a table's
//! size taken from its data; alternative text on what is added; a connector's end on a group;
//! a query's characters per text under the other reads' word.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_from_workbook::{call, keyed_workbook, session_of};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use ooxml_slides::provenance::tags::{value, FACTS_TAG};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

fn said(reply: &Value) -> String {
    reply["warnings"]
        .as_array()
        .map(|w| w.iter().map(|w| w.as_str().unwrap()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

fn message(reply: &Value) -> &str {
    reply["error"]["message"]
        .as_str()
        .unwrap_or_else(|| panic!("{reply:#}"))
}

fn boxed(x: i64, y: i64) -> Value {
    json!({"x": x, "y": y, "w": 100, "h": 40})
}

/// A text box whose text is the value `reference` names; its reply.
fn wrote(s: &HostSession, reference: &str) -> Value {
    let item = json!({"preset": "textbox", "box": boxed(40, 300), "text": format!("Units {{{{{reference}}}}}")});
    call(
        s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [item]}),
    )
}

/// The keys of the made-up rows: `R-12` beside `S-12`, `007` beside `07`, one without a digit.
const ROWS: [(&str, u32, &str); 8] = [
    ("007", 70, "a"),
    ("07", 71, "a"),
    ("R-12", 12, "a"),
    ("S-12", 12, "a"),
    ("R-15", 15, "a"),
    ("0042", 42, "a"),
    ("000", 0, "a"),
    ("R-north", 1, "a"),
];

fn with_dataset(rows: &[(&str, u32, &str)]) -> HostSession {
    let s = session_of(keyed_workbook(rows));
    let made = call(
        &s,
        "xlsx_derive",
        json!({"doc": "d2", "id": "set", "from": "t:Sales", "group_by": ["Region"],
               "measures": [{"fn": "sum", "column": "Units", "as": "Units"}]}),
    );
    assert_eq!(made["ok"], json!(true), "{made:#}");
    s
}

#[test]
fn a_reference_takes_the_one_row_whose_key_differs_by_zeros_or_a_prefix_and_says_so() {
    let s = with_dataset(&ROWS);
    for source in ["t:Sales", "d:set"] {
        for (asked, used, units) in [
            ("42", "0042", 42),
            ("15", "R-15", 15),
            ("0", "000", 0),
            ("R-015", "R-15", 15),
        ] {
            let reply = wrote(&s, &format!("{source}/{asked}/Units"));
            assert_eq!(reply["data"]["facts"][0]["text"], json!(units.to_string()), "{reply:#}");
            let note = said(&reply);
            assert!(
                note.contains(&format!("'{asked}'")) && note.contains(&format!("'{used}'")),
                "{note}"
            );
            // what the deck keeps names the key found
            let shape = reply["created"][0].as_str().unwrap();
            let kept = kept(&s, shape);
            assert!(kept.contains(&format!("{source}/{used}/Units")), "{kept}");
        }
        let exact = wrote(&s, &format!("{source}/R-12/Units"));
        assert_eq!((said(&exact).as_str(), &exact["ok"]), ("", &json!(true)), "{exact:#}");
        for (asked, near) in [("7", 2), ("12", 2)] {
            let refused = wrote(&s, &format!("{source}/{asked}/Units"));
            assert_eq!(refused["error"]["code"], json!("ambiguous"), "{refused:#}");
            assert_eq!(
                refused["error"]["valid_options"].as_array().map(Vec::len),
                Some(near),
                "{refused:#}"
            );
        }
        // no digit, two prefixes, or zeros and a prefix both: another key
        for asked in ["north", "T-15", "R-42", "S-042"] {
            let refused = wrote(&s, &format!("{source}/{asked}/Units"));
            assert_eq!(refused["error"]["code"], json!("not_found"), "{asked} {refused:#}");
        }
    }
}

#[test]
fn an_exact_key_wins_over_the_ones_near_it() {
    let s = with_dataset(&[
        ("R-12", 1, "a"),
        ("12", 2, "a"),
        ("7", 3, "a"),
        ("007", 3, "a"),
        ("07", 4, "a"),
    ]);
    for source in ["t:Sales", "d:set"] {
        for (key, units) in [("R-12", "1"), ("12", "2"), ("7", "3"), ("07", "4")] {
            let reply = wrote(&s, &format!("{source}/{key}/Units"));
            assert_eq!(reply["data"]["facts"][0]["text"], json!(units), "{reply:#}");
            assert_eq!(said(&reply), "");
        }
    }
}

#[test]
fn rows_and_reads_by_a_near_key_say_so_and_a_write_by_one_is_refused() {
    let s = with_dataset(&ROWS);
    let table = call(
        &s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:256", "box": boxed(40, 100), "from": "t:Sales/{42,15}"}),
    );
    assert_eq!(
        table["data"]["from"]["source"],
        json!("d2/t:Sales/{0042,R-15}"),
        "{table:#}"
    );
    assert!(said(&table).contains("'0042' for '42', 'R-15' for '15'"), "{table:#}");
    let twice = call(
        &s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:256", "box": boxed(40, 100), "from": "t:Sales/{42,0042}"}),
    );
    assert!(message(&twice).contains("name one row"), "{twice:#}");
    for (target, row) in [
        ("t:Sales/42", "t:Sales/#6"),
        ("d:set/42", "d:set/#6"),
        ("t:Sales/{42}", "t:Sales/#6"),
    ] {
        let read = call(&s, "xlsx_read", json!({"doc": "d2", "target": target}));
        assert_eq!(read["ok"], json!(true), "{read:#}");
        // a read names the row, not its key: a cell's content
        assert!(said(&read).contains(row) && !said(&read).contains("0042"), "{read:#}");
    }
    let written = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": "d2", "cells": [{"address": "t:Sales/42/Units", "number": 1}]}),
    );
    assert_eq!(written["ok"], json!(false), "{written:#}");
}

#[test]
fn a_table_is_as_large_as_its_data_unless_told_larger() {
    let s = session_of(keyed_workbook(&ROWS));
    let table = |more: Value| {
        let mut arguments = json!({"doc": "d1", "slide": "s:256", "box": boxed(40, 100), "alt_text": "Doors by floor",
                                   "data": [["A", "B"], ["C"]]});
        for (name, value) in more.as_object().unwrap() {
            arguments[name] = value.clone();
        }
        call(&s, "ppt_add_table", arguments)
    };
    let fitted = table(json!({}));
    assert!(fitted["summary"].as_str().unwrap().contains("2x2 table"), "{fitted:#}");
    let shape = fitted["created"][0].as_str().unwrap();
    assert_eq!(read(&s, shape)["alt_text"], json!("Doors by floor"));
    let larger = table(json!({"rows": 3, "columns": 4}));
    assert!(larger["summary"].as_str().unwrap().contains("3x4 table"), "{larger:#}");
    let measured = table(json!({"measure": true}));
    assert_eq!(measured["ok"], json!(true), "{measured:#}");
    for (field, given) in [("rows", 1), ("columns", 1)] {
        let refused = table(json!({ field: given }));
        assert_eq!(refused["error"]["field"], json!(field), "{refused:#}");
        // the way out is the same call without it, which works
        let again = refused["error"]["try_call"]["arguments"].clone();
        assert!(again.is_object() && again.get(field).is_none(), "{refused:#}");
        assert_eq!(call(&s, "ppt_add_table", again)["ok"], json!(true));
    }
    let nothing = table(json!({"data": []}));
    assert!(message(&nothing).contains("give rows, or data or from"), "{nothing:#}");
}

/// What the deck, saved, keeps of where the text of the shape `address` of slide 256 came from.
fn kept(s: &HostSession, address: &str) -> String {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let deck = Deck::read(Package::open(Arc::from(saved), &Limits::default()).unwrap()).unwrap();
    let local = address.strip_prefix("256.").unwrap();
    value(deck.package(), &deck.slide(256).unwrap().part, local, FACTS_TAG)
        .unwrap()
        .unwrap_or_default()
}

/// What a read of the slides says of the shape `address`.
fn read(s: &HostSession, address: &str) -> Value {
    let told = call(s, "ppt_read_slides", json!({"doc": "d1", "detail": "geometry"}));
    let shapes = told["data"].as_array().unwrap_or_else(|| panic!("{told:#}"));
    let found = shapes.iter().find(|shape| shape["id"] == json!(address));
    found.unwrap_or_else(|| panic!("{address}: {told:#}")).clone()
}

/// The frame of the shape `address`, points.
fn frame(s: &HostSession, address: &str) -> [f64; 4] {
    let shape = read(s, address);
    ["x", "y", "w", "h"].map(|k| shape["box"][k].as_f64().unwrap_or_else(|| panic!("{shape:#}")))
}

#[test]
fn a_connector_on_a_group_is_glued_to_its_member_facing_the_other_end_and_follows_it() {
    let s = session_of(keyed_workbook(&ROWS));
    let rect = |x, y| json!({"preset": "rect", "box": boxed(x, y), "alt_text": "A door"});
    let made = call(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [rect(40, 100), rect(160, 200), rect(400, 210)]}),
    );
    assert_eq!(
        read(&s, made["created"][0].as_str().unwrap())["alt_text"],
        json!("A door")
    );
    let shapes: Vec<&str> = made["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let grouped = call(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "action": "group", "targets": [shapes[0], shapes[1]]}),
    );
    let group = grouped["created"][0].as_str().unwrap();
    let joined = call(
        &s,
        "ppt_add_connector",
        json!({"doc": "d1", "items": [{"kind": "straight", "from": {"shape": group}, "to": {"shape": shapes[2]}}]}),
    );
    let line = joined["created"][0].as_str().unwrap();
    assert_eq!(
        joined["data"]["joined"],
        json!([{"end": "from", "group": group, "shape": shapes[1], "connector": line}]),
        "{joined:#}"
    );
    let [x, y, w, _] = frame(&s, line);
    assert_eq!([x, y, x + w], [260.0, 220.0, 400.0]);
    let at = frame(&s, group);
    let moved = call(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "action": "move", "targets": [group], "dx": -20, "dy": 30}),
    );
    assert_eq!(moved["ok"], json!(true), "{moved:#}");
    assert_eq!(frame(&s, group)[0], at[0] - 20.0);
    assert_eq!(frame(&s, line)[0], 240.0, "the line follows its member");
    let own = |to: &str| {
        let items = json!([{"kind": "straight", "from": {"shape": group}, "to": {"shape": to}}]);
        call(&s, "ppt_add_connector", json!({"doc": "d1", "items": items}))
    };
    assert!(message(&own(group)).contains("in one group"));
    assert!(message(&own(shapes[0])).contains("in one group"));
}

#[test]
fn a_group_without_sites_gets_a_free_end_at_its_edge() {
    let s = session_of(keyed_workbook(&ROWS));
    let table = |x: i64| {
        let arguments = json!({"doc": "d1", "slide": "s:256", "box": boxed(x, 100), "data": [["A"]]});
        let made = call(&s, "ppt_add_table", arguments);
        made["created"][0].as_str().unwrap().to_owned()
    };
    let grouped = call(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "action": "group", "targets": [table(40), table(160)]}),
    );
    let Some(group) = grouped["created"][0].as_str() else {
        // tables take no group: nothing to join
        assert_eq!(grouped["ok"], json!(false), "{grouped:#}");
        return;
    };
    let joined = call(
        &s,
        "ppt_add_connector",
        json!({"doc": "d1", "items": [{"kind": "straight", "from": {"shape": group}, "to": {"x": 500, "y": 120}}]}),
    );
    let end = &joined["data"]["joined"][0];
    assert!(end["free"].as_str().unwrap().contains("does not follow"), "{joined:#}");
    assert_eq!(frame(&s, joined["created"][0].as_str().unwrap())[0], 260.0);
}

#[test]
fn a_query_takes_the_characters_per_text_under_the_other_word() {
    let s = session_of(keyed_workbook(&[("1", 1, "a long text of a cell"), ("2", 1, "b")]));
    let query = |more: Value| {
        let mut arguments = json!({"doc": "d2", "table": "t:Sales"});
        for (name, value) in more.as_object().unwrap() {
            arguments[name] = value.clone();
        }
        call(&s, "xlsx_query", arguments)
    };
    let cut = query(json!({"max_chars": 6}));
    assert_eq!(cut["data"], query(json!({"text_chars": 6}))["data"]);
    assert!(!cut["data"]["cut"]["text"].is_null(), "{cut:#}");
    assert!(said(&cut).contains("text_chars"), "{cut:#}");
    let both = query(json!({"max_chars": 6, "text_chars": 9}));
    assert_eq!(both["ok"], json!(false), "{both:#}");
}
