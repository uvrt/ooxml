//! Which texts copies still have from their first slide, through a host (made-up data; decision
//! `old-texts-of-copies-2026-12-29`): `ppt_compare_slides` with `texts` on runs made and filled with
//! the deck's own tools, which slide it compares them with, and what it answers on several pages.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::run;
use crate::slides_follow::{ok, save, DECK};
use crate::slides_host::{call, session, session_of};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{HostSession, HostSettings};
use ooxml_session::DocKind;
use ooxml_session_slides::SlidesFormat;
use serde_json::{json, Value};
use std::sync::Arc;

const PNG: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/slides/draft-marker.png");
/// Two slides, the first with a diagram of three steps (256.3).
const STEPS: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);
/// The first slide of a run, s:259: its title 259.2, a footer and a number (3, 4), a line (5), a label
/// (6), a table (7), a picture (8), a chart (9) and notes.
const FIRST: &str = r#"
    ppt_add_slide {"layout": "Title Only", "ref": "first", "title": "North depot",
     "notes": "Say first that the north depot was measured in week 14."}
    ppt_add_shape {"slide": "$first", "items": [
     {"preset": "rect", "name": "Line", "text": "Three findings in the north depot", "box": {"x": 40, "y": 100, "w": 400, "h": 24}},
     {"preset": "rect", "name": "Label", "text": "Cause", "box": {"x": 40, "y": 130, "w": 400, "h": 24}}]}
    ppt_add_table {"slide": "$first", "box": {"x": 40, "y": 200, "w": 400, "h": 90}, "size": 12, "data": [
     ["Gate", "Late by", "Next step"], ["N1", "0 min", "None"], ["N2", "9 min", "Replace the latch"],
     ["N3", "4 min", "Move the sensor"]]}
    ppt_add_picture {"slide": "$first", "items": [
     {"image": "b1", "box": {"x": 460, "y": 100, "w": 60, "h": 60}, "alt_text": "Map of the north depot"}]}
    edit_chart {"action": "add", "target": "$first", "chart_type": "column", "text": "Minutes late, north depot",
     "categories": ["Mon", "Tue", "Wed"], "data": [{"name": "North", "values": [3, 9, 4]}],
     "box": {"x": 460, "y": 200, "w": 300, "h": 160}}"#;
/// What fills the copy `ID` for the depot `NAME`, a call a line. Nobody renames the chart's series.
const FILL: &str = r#"
    ppt_set_text {"items": [{"target": "ID.2", "text": "NAME depot"}]}
    ppt_set_text {"items": [{"target": "ID.5", "text": "What we saw in the NAME depot"}]}
    ppt_set_text {"items": [{"target": "ID/notes", "text": "Mention the NAME team first."}]}
    ppt_edit_table {"target": "ID.7", "action": "set_cells", "cells": [{"row": 1, "col": 0, "text": "NAME a"}, {"row": 2, "col": 0, "text": "NAME b"}, {"row": 3, "col": 0, "text": "NAME c"}]}
    ppt_edit_table {"target": "ID.7", "action": "set_cells", "cells": [{"row": 1, "col": 1, "text": "NAME 1 h"}, {"row": 2, "col": 1, "text": "NAME 2 h"}, {"row": 3, "col": 1, "text": "NAME 3 h"}]}
    ppt_edit_table {"target": "ID.7", "action": "set_cells", "cells": [{"row": 1, "col": 2, "text": "Oil the NAME motor"}, {"row": 2, "col": 2, "text": "Paint the NAME post"}, {"row": 3, "col": 2, "text": "Close the NAME gate"}]}
    ppt_set_shape {"items": [{"targets": ["ID.8"], "alt_text": "Map of the NAME depot"}]}
    edit_chart {"target": "ID.9", "action": "set_title", "text": "Minutes late, NAME depot"}
    edit_chart {"target": "ID.9", "action": "set_values", "series": "North", "values": [1, 5, 2]}"#;
const LINE: &str = "ID.5";
const NOTES: &str = "ID/notes";
const STEP: &str = r#""col": 2"#;

/// The copy `slide` filled for the depot `name`, but for the calls of [`FILL`] that say one of `missed`.
fn fill(s: &HostSession, slide: &str, name: &str, missed: &[&str]) {
    let calls = FILL.trim().lines();
    for call in calls.filter(|call| !missed.iter().any(|what| call.contains(what))) {
        run(s, &call.replace("ID", &slide[2..]).replace("NAME", name));
    }
}

/// A session on [`DECK`] with the first slide.
fn begun() -> HostSession {
    let s = session(DECK);
    s.add_blob(Arc::from(PNG), "map.png", None).unwrap();
    run(&s, FIRST);
    s
}

fn copy_of(s: &HostSession, slide: &str) -> String {
    let made = ok(s, "ppt_manage_slides", json!({"action": "duplicate", "slide": slide}));
    made["created"][0].as_str().unwrap().to_owned()
}

fn texts(s: &HostSession, slides: &[&str], more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "slides": slides, "texts": true});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    call(s, "ppt_compare_slides", arguments)
}

#[test]
fn a_run_of_copies_tells_what_each_still_has_of_the_first_slide() {
    let s = begun();
    let copies: Vec<String> = (0..5).map(|_| copy_of(&s, "s:259")).collect();
    let copies: Vec<&str> = copies.iter().map(String::as_str).collect();
    assert_eq!(copies, ["s:260", "s:261", "s:262", "s:263", "s:264"]);
    fill(&s, "s:260", "South", &[NOTES]);
    fill(&s, "s:261", "East", &[NOTES]);
    fill(&s, "s:262", "West", &[LINE, STEP]);
    fill(&s, "s:263", "Harbour", &[NOTES, "alt_text"]);
    let row = [(0, "N2"), (1, "9 min"), (2, "Replace the latch")].map(|(c, t)| json!({"row": 2, "col": c, "text": t}));
    let row = json!({"target": "261.7", "action": "set_cells", "cells": row});
    ok(&s, "ppt_edit_table", row);
    let want = json!({
        "reference": "s:259",
        "unfilled": [{"slide": "s:264", "untouched": true}],
        "left": [
            {"text": "Three findings in the north depot", "at": ["262.5"]},
            {"text": "None | Replace the latch | Move the…", "at": ["262.7/col2"]},
            {"text": "N2 | 9 min | Replace the latch", "at": ["261.7/row2"]},
            {"text": "Map of the north depot", "part": "alt_text", "at": ["263.8"]},
            {"text": "Say first that the north depot was measured…", "at": ["260/notes", "261/notes", "263/notes"]},
        ],
        "on_all": {
            "259.7/row0": "Gate | Late by | Next step",
            "259.6": "Cause",
            "259.9 series": "North",
            "259.9 categories": "Mon, Tue, Wed",
        },
    });
    // (the copies' records name the first slide)
    let found = texts(&s, &copies, json!({}));
    assert_eq!((&found["data"], &found["warnings"]), (&want, &json!([])), "{found:#}");
    let said = "Compared the texts of 5 slide(s) with s:259: 1 not filled; 5 of its texts left on some of them; \
                4 on every one: labels, or texts nobody filled, so look at them";
    assert_eq!(found["summary"], json!(said));
    let all = ["s:259", "s:260", "s:261", "s:262", "s:263", "s:264"];
    let named = texts(&s, &all, json!({"reference": {"slide": "s:259"}}));
    assert_eq!(named["data"], want);
    // a saved deck still knows; filled, nothing is left but what nobody changed
    let saved = session(&save(&s));
    assert_eq!(texts(&saved, &copies, json!({}))["data"], want);
    for (slide, name) in copies.iter().zip(["South", "East", "West", "Harbour", "Hill"]) {
        fill(&s, slide, name, &[]);
    }
    let want = json!({"reference": "s:259", "left": [], "on_all": want["on_all"]});
    assert_eq!(texts(&s, &copies, json!({}))["data"], want);
}

#[test]
fn texts_false_is_the_comparison_as_it_was() {
    let s = begun();
    copy_of(&s, "s:259");
    ok(
        &s,
        "ppt_format_text",
        json!({"items": [{"target": "260.5", "size": 15}]}),
    );
    let compared = |more: Value| {
        let mut arguments = json!({"doc": "d1", "slides": ["s:260"], "reference": {"slide": "s:259"}});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        call(&s, "ppt_compare_slides", arguments)
    };
    let was = compared(json!({}));
    assert_eq!(compared(json!({"texts": false})), was);
    assert_eq!(was["data"]["shapes"].as_array().unwrap().len(), 1, "{was:#}");
}

#[test]
fn copies_are_compared_with_the_slide_they_were_made_from() {
    let s = begun();
    // each a copy of the one before, filled but for what it has from that one
    assert_eq!(copy_of(&s, "s:259"), "s:260");
    fill(&s, "s:260", "South", &[]);
    assert_eq!(copy_of(&s, "s:260"), "s:261");
    fill(&s, "s:261", "East", &[LINE, STEP]);
    let found = texts(&s, &["s:260", "s:261"], json!({}));
    let want = json!([
        {"text": "What we saw in the South depot", "at": ["261.5"], "from": "s:260"},
        {"text": "Oil the South motor | Paint the South…", "at": ["261.7/col2"], "from": "s:260"},
    ]);
    assert_eq!(
        (&found["data"]["reference"], &found["data"]["left"]),
        (&json!("s:259"), &want),
        "{found:#}"
    );
    // a copy made into another kind of slide is the first of its own copies
    assert_eq!(copy_of(&s, "s:259"), "s:262");
    let gone = json!({"action": "delete", "targets": ["262.5", "262.6", "262.7", "262.8"]});
    ok(&s, "ppt_arrange", gone);
    assert_eq!([copy_of(&s, "s:262"), copy_of(&s, "s:262")], ["s:263", "s:264"]);
    let want = json!({
        "reference": "s:262",
        "unfilled": [{"slide": "s:263", "untouched": true}, {"slide": "s:264", "untouched": true}],
        "left": [],
    });
    assert_eq!(
        texts(&s, &["s:263", "s:264"], json!({}))["data"],
        want,
        "no text is told again"
    );
    // copies of both are two runs: the way out is the call for the first
    let error = texts(&s, &["s:263", "s:260", "s:261"], json!({}))["error"].clone();
    assert_eq!(
        (&error["code"], &error["field"]),
        (&json!("invalid_arguments"), &json!("slides"))
    );
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("s:263 of s:262; s:260, s:261 of s:259"), "{message}");
    let again = json!({"doc": "d1", "slides": ["s:263"], "reference": {"slide": "s:262"}, "texts": true});
    assert_eq!(error["try_call"]["arguments"], again);
    assert_eq!(call(&s, "ppt_compare_slides", again)["ok"], json!(true));
}

#[test]
fn slides_nothing_says_are_copies_are_compared_with_the_first_listed() {
    let s = session(DECK);
    let found = texts(&s, &["s:257", "s:256"], json!({}));
    assert_eq!(found["data"]["reference"], json!("s:257"), "{found:#}");
    let warning = found["warnings"][0].as_str().unwrap();
    assert!(warning.contains("compared with the first listed, s:257"), "{warning}");
    let alone = texts(&s, &["s:257"], json!({}));
    assert_eq!(
        (&alone["ok"], &alone["error"]["field"]),
        (&json!(false), &json!("slides"))
    );
}

#[test]
fn a_long_answer_comes_in_pages_that_fit_the_reply() {
    let mut settings = HostSettings::default();
    settings.limits.result_chars = 5_000;
    let s = session_of(DECK, SlidesFormat::new(repo_office_tables()), settings);
    run(
        &s,
        r#"ppt_add_slide {"layout": "Title Only", "title": "Points of the review"}"#,
    );
    let point = |n: i64| {
        let at = json!({"x": 20 + (n % 4) * 230, "y": 100 + (n / 4) * 60, "w": 220, "h": 50});
        json!({"preset": "rect", "text": format!("Point {n} of the north depot review"), "box": at})
    };
    let points: Vec<Value> = (0..24).map(point).collect();
    ok(&s, "ppt_add_shape", json!({"slide": "s:259", "items": points}));
    // (the points are 5 to 28) half of them filled on one copy, the others on the next: each is old on ten
    let copies: Vec<String> = (0..20).map(|_| copy_of(&s, "s:259")).collect();
    for (k, copy) in copies.iter().enumerate() {
        let own = |n: &usize| (n + k).is_multiple_of(2);
        let item = |n| json!({"target": format!("{}.{n}", &copy[2..]), "text": format!("Depot {k} on point {n}")});
        let items: Vec<Value> = (5..29).filter(own).map(item).collect();
        ok(&s, "ppt_set_text", json!({"items": items}));
    }
    let copies: Vec<&str> = copies.iter().map(String::as_str).collect();
    let (mut told, mut cursor, mut pages) = (Vec::new(), Some(json!({})), 0);
    while let Some(at) = cursor.take() {
        let page = texts(&s, &copies, at);
        assert!(page.to_string().chars().count() <= 5_000, "{page:#}");
        assert_eq!(
            (&page["total"], &page["data"]["reference"]),
            (&json!(25), &json!("s:259"))
        );
        told.extend(page["data"]["left"].as_array().into_iter().flatten().cloned());
        cursor = page["next_cursor"].as_str().map(|next| json!({"cursor": next}));
        let title = if cursor.is_none() {
            json!({"259.2": "Points of the review"})
        } else {
            Value::Null
        };
        assert_eq!(page["data"]["on_all"], title);
        pages += 1;
    }
    let said: Vec<&str> = told.iter().map(|entry| entry["text"].as_str().unwrap()).collect();
    let want: Vec<String> = (0..24)
        .map(|n| format!("Point {n} of the north depot review"))
        .collect();
    // (all 25 would pass the limit: ten on the first page, and the others fit on one)
    assert_eq!((json!(said), pages), (json!(want), 2));
    assert!(told.iter().all(|entry| entry["at"].as_array().unwrap().len() == 10));
}

#[test]
fn a_diagrams_steps_a_groups_members_and_a_sample_in_another_deck_are_compared() {
    let s = session(STEPS);
    let cards = r#"
        ppt_add_shape {"slide": "s:256", "items": [
         {"preset": "rect", "text": "Who weighs it, and when", "box": {"x": 40, "y": 400, "w": 200, "h": 40}},
         {"preset": "rect", "text": "Who signs for the parcel", "box": {"x": 300, "y": 400, "w": 200, "h": 40}}]}
        ppt_arrange {"action": "group", "targets": ["256.4", "256.5"]}"#;
    run(&s, cards);
    assert_eq!([copy_of(&s, "s:256"), copy_of(&s, "s:256")], ["s:258", "s:259"]);
    let filled = r#"
        edit_smartart {"target": "258.3", "action": "set_text", "node": 0, "text": "Weigh the parcel"}
        edit_smartart {"target": "258.3", "action": "set_text", "node": 1, "text": "Stamp the label"}
        edit_smartart {"target": "258.3", "action": "set_text", "node": 2, "text": "Send it"}
        edit_smartart {"target": "259.3", "action": "set_text", "node": 0, "text": "Count the parcels"}
        ppt_set_text {"items": [{"target": "258.4", "text": "The clerk at the door"},
         {"target": "259.5", "text": "Nobody until noon"}]}"#;
    run(&s, filled);
    let found = texts(&s, &["s:258", "s:259"], json!({}));
    let mut want = json!({
        "reference": "s:256",
        "left": [{"text": "Who weighs it, and when", "at": ["259.4"]}, {"text": "Who signs for the parcel", "at": ["258.5"]}],
        "maybe": [{"text": "Build", "at": ["259.3/node1"]}, {"text": "Ship", "at": ["259.3/node2"]}],
        "on_all": {"256.2": "Process steps"},
    });
    assert_eq!(found["data"], want, "{found:#}");
    // the same slide in a deck of samples, which has no cards: those are from the slide here
    s.open(Arc::from(STEPS), DocKind::Pptx, "samples.pptx").unwrap();
    let found = texts(
        &s,
        &["s:258", "s:259"],
        json!({"reference": {"doc": "d2", "slide": "s:256"}}),
    );
    want["reference"] = json!("d2/s:256");
    want["on_all"] = json!({"d2/256.2": "Process steps"});
    for card in want["left"].as_array_mut().unwrap() {
        card["from"] = json!("s:256");
    }
    assert_eq!(found["data"], want, "{found:#}");
}
