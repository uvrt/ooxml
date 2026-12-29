//! A slide's shapes over a text its layout or master draws, as a changing call, `check` and a save tell
//! them, and the content area that ends above such a text (made-up templates; decision
//! template-text-covered-2026-12-29). What counts and what is meant is tested where it is judged
//! (`ooxml-slides-layout`, `checks/forms/template_tests.rs`).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::session;
use crate::slides_tiles::{ok, DECK};
use ooxml_host::HostSession;
use serde_json::{json, Value};

const SMARTART: &[u8] = include_bytes!("../../frozen/pptx2svg/decks/corpus/powerpoint-smartart.pptx");
/// Its master draws a legal line, and has a date placeholder over it.
const LEGAL: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/slides/master-template.pptx");

/// A text of 9 points at `x`, `y` on `sheet` (`L7`, the layout Blank; `M0`); its address.
fn draws(s: &HostSession, sheet: &str, (x, y): (f64, f64), text: &str) -> String {
    let none = json!({"left": 0, "top": 0, "right": 0, "bottom": 0});
    let item = json!({"preset": "textbox", "box": {"x": x, "y": y, "w": 300, "h": 11}, "frame": {"insets": none, "wrap": false},
        "paragraphs": [{"runs": [{"text": text, "size": 9, "font": "Calibri"}]}]});
    let made = ok(
        s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": sheet, "items": [item]}),
    );
    made["created"][0].as_str().unwrap().to_owned()
}

fn blank(s: &HostSession, name: &str) -> Value {
    let arguments = json!({"doc": "d1", "layout": "Blank", "ref": name});
    ok(s, "ppt_add_slide", arguments)
}

/// A table of thirteen rows from 130 to 525 points on `slide`: the reply.
fn table(s: &HostSession, slide: &str) -> Value {
    let rows: Vec<Vec<String>> = (1..=13).map(|n| vec![format!("Item {n}"), n.to_string()]).collect();
    let arguments = json!({"doc": "d1", "slide": slide, "box": {"x": 40, "y": 130, "w": 880, "h": 395}, "data": rows,
        "size": 12, "fill_box": true});
    ok(s, "ppt_add_table", arguments)
}

/// The entries of `collisions` over a text of a layout or master.
fn told(collisions: &Value) -> Vec<Value> {
    let entries = collisions.as_array().into_iter().flatten();
    let on_template = |c: &&Value| c.get("other_box").is_some();
    entries.filter(on_template).cloned().collect()
}

fn check(s: &HostSession, slides: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "include": ["collisions"]});
    if !slides.is_null() {
        arguments["slides"] = slides;
    }
    ok(s, "check", arguments)["data"].clone()
}

#[test]
fn a_table_over_the_layouts_copyright_line_is_told_by_the_call_by_check_and_by_a_save() {
    let s = session(DECK);
    let line = draws(&s, "L7", (40.0, 505.0), "Copyright 2026 Example");
    blank(&s, "s");
    let reply = table(&s, "$s");
    let found = told(&reply["checks"]["collisions"]);
    assert_eq!(found.len(), 1, "{reply:#}");
    let entry = &found[0];
    assert_eq!(
        (&entry["detail"], &entry["shape"], &entry["other"]),
        (&json!("text"), &reply["created"][0], &json!(line))
    );
    let field = |name: &str| entry["other_box"][name].as_f64().unwrap();
    assert_eq!((field("x"), field("y")), (40.0, 505.0), "{entry}");
    assert!(
        (80.0..100.0).contains(&field("w")) && (8.0..9.5).contains(&field("h")),
        "{entry}"
    );
    assert!((450.0..620.0).contains(&entry["area"].as_f64().unwrap()), "{entry}");
    let note = reply["checks"]["collisions_note"].as_str().unwrap();
    assert!(note.contains("other_box") && note.contains("not the text"), "{note}");
    let read = check(&s, json!(["$s"]));
    assert_eq!(
        (told(&read["collisions"]), &read["collisions_note"]),
        (found.clone(), &json!(note))
    );
    let save = json!({"doc": "d1", "name": "a.pptx", "format": "pptx"});
    let saved = ok(&s, "save_document", save);
    assert_eq!(told(&saved["data"]["unresolved"]["collisions"]), found, "{saved:#}");
    // a row less: it ends above the line
    let fewer = json!({"doc": "d1", "target": reply["created"][0], "action": "delete_row", "index": 12});
    let after = ok(&s, "ppt_edit_table", fewer);
    assert_eq!(told(&after["checks"]["collisions"]), [] as [Value; 0], "{after:#}");
    assert!(after["checks"].get("collisions_note").is_none());
}

/// A text of the master is told on the slides of every layout, by the master's address.
#[test]
fn a_text_of_the_master_is_told_on_each_layout() {
    let s = session(DECK);
    let line = draws(&s, "M0", (40.0, 505.0), "Internal use only");
    blank(&s, "a");
    ok(
        &s,
        "ppt_add_slide",
        json!({"doc": "d1", "layout": "Title Only", "ref": "b"}),
    );
    for slide in ["$a", "$b"] {
        let found = told(&table(&s, slide)["checks"]["collisions"]);
        assert_eq!((found.len(), &found[0]["other"]), (1, &json!(line)), "{found:?}");
    }
}

/// Up to three shapes over a text are an entry each; more are one, whose first is `shape`.
#[test]
fn many_shapes_over_one_text_are_one_entry() {
    let s = session(DECK);
    draws(&s, "L7", (40.0, 505.0), "Copyright 2026 Example");
    let mut tables = Vec::new();
    for n in 0..30 {
        blank(&s, &format!("s{n}"));
        tables.push(table(&s, &format!("$s{n}"))["created"][0].clone());
    }
    let some = |count: usize| {
        let slides: Vec<String> = (0..count).map(|n| format!("$s{n}")).collect();
        told(&check(&s, json!(slides))["collisions"])
    };
    let three = some(3);
    assert_eq!(
        three.iter().map(|c| c["shape"].clone()).collect::<Vec<_>>(),
        tables[..3]
    );
    assert!(three.iter().all(|c| c.get("also").is_none()), "{three:?}");
    let four = some(4);
    assert_eq!((four.len(), &four[0]["shape"]), (1, &tables[0]), "{four:?}");
    assert_eq!((&four[0]["also"], four[0].get("more")), (&json!(tables[1..4]), None));
    assert_eq!(
        (&four[0]["other"], &four[0]["area"], &four[0]["other_box"]),
        (&three[0]["other"], &three[0]["area"], &three[0]["other_box"])
    );
    let all = told(&check(&s, Value::Null)["collisions"]);
    assert_eq!((all.len(), &all[0]["more"]), (1, &json!(18)), "{all:?}");
    assert_eq!(all[0]["also"], json!(tables[1..12]));
    let save = json!({"doc": "d1", "name": "a.pptx", "format": "pptx"});
    let saved = ok(&s, "save_document", save);
    // (a save lists twenty: this one, of thirty slides, comes first)
    let listed = &saved["data"]["unresolved"];
    assert_eq!(&listed["collisions"][0], &all[0]);
    assert!(listed["collisions_total"].as_u64().unwrap() > 20, "{listed:#}");
}

/// A diagram is over a text where one of its shapes is, a chart where it shows something: not where
/// their frames are empty.
#[test]
fn a_diagram_and_a_chart_are_told_by_what_they_show() {
    let s = session(SMARTART);
    // the diagram's frame is 72 to 648 by 90 to 360 points; its first box 142 to 349 by 90 to 214
    let foot = draws(&s, "L1", (80.0, 345.0), "Copyright 2026 Example");
    let within = draws(&s, "L1", (152.0, 196.0), "Copyright 2026 Example");
    let found = told(&check(&s, json!([1]))["collisions"]);
    let over: Vec<&Value> = found.iter().map(|c| &c["other"]).collect();
    assert_eq!(over, [&json!(within)], "{foot} {found:?}");
    let s = session(DECK);
    // beside the legend, which stands in the middle of the chart's foot; under it; among the gridlines
    let texts = [(40.0, 505.0), (290.0, 505.0), (100.0, 300.0)];
    let texts = texts.map(|at| draws(&s, "L7", at, "Copyright 2026 Example"));
    let chart = |height: u32| {
        blank(&s, "s");
        let arguments = json!({"doc": "d1", "action": "add", "target": "$s", "chart_type": "column", "position": "bottom",
            "box": {"x": 30, "y": 100, "w": 600, "h": height}, "categories": ["A", "B"],
            "data": [{"name": "Score", "values": [3, 5]}]});
        let found = told(&ok(&s, "edit_chart", arguments)["checks"]["collisions"]);
        found.iter().map(|c| c["other"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(chart(425), [json!(texts[1]), json!(texts[2])], "{texts:?}");
    assert_eq!(chart(400), [json!(texts[2])]);
}

/// The date `set_footer` shows, where the template puts it: over the template's own legal line.
#[test]
fn a_date_over_the_masters_legal_line_is_told() {
    let s = session(LEGAL);
    let arguments = json!({"doc": "d1", "action": "set_footer", "date": "auto"});
    let reply = ok(&s, "ppt_edit_master", arguments);
    let found = told(&reply["checks"]["collisions"]);
    assert_eq!(found.len(), 2, "{reply:#}");
    assert!(
        found.iter().all(|c| c["other"] == "M0.50" && c["detail"] == "text"),
        "{found:?}"
    );
}

/// A copy that comes to lie over the text by following its sample: in its report, as other overlaps are.
#[test]
fn a_copy_that_comes_to_lie_over_the_text_is_reported() {
    let s = session(DECK);
    let line = draws(&s, "L7", (40.0, 505.0), "Copyright 2026 Example");
    blank(&s, "a");
    let card = json!({"preset": "rect", "box": {"x": 40, "y": 400, "w": 300, "h": 60}, "text": "Next steps"});
    let made = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "$a", "items": [card]}),
    );
    let copy = json!({"doc": "d1", "action": "duplicate", "slide": "$a"});
    ok(&s, "ppt_manage_slides", copy);
    let down = json!({"doc": "d1", "items": [{"target": made["created"][0], "y": 470}]});
    ok(&s, "ppt_set_shape", down);
    let reply = ok(
        &s,
        "ppt_follow_sample",
        json!({"doc": "d1", "sample": "$a", "preview": true}),
    );
    let found = reply["data"]["copies"][0]["overflows"].as_array().unwrap();
    assert_eq!(
        (found.len(), &found[0]["kind"], &found[0]["with"]),
        (1, &json!("overlap"), &json!(line)),
        "{reply:#}"
    );
}

/// What is told of the example is what the content area keeps an agent from: it ends above a text at
/// the slide's foot, the layout's or its master's.
#[test]
fn the_content_area_ends_above_a_text_of_the_layout_or_its_master() {
    let foot = |reply: &Value| {
        let area = &reply["data"]["content_area"];
        area["y"].as_f64().unwrap() + area["h"].as_f64().unwrap()
    };
    for (sheet, expected) in [("L7", 499.24), ("M0", 499.24), ("L6", 511.2)] {
        let s = session(DECK);
        assert!((foot(&blank(&s, "before")) - 511.2).abs() < 0.02);
        draws(&s, sheet, (40.0, 505.0), "Copyright 2026 Example");
        let reply = blank(&s, "after");
        assert!((foot(&reply) - expected).abs() < 0.02, "{sheet}: {reply:#}");
        let read = ok(&s, "describe", json!({"doc": "d1"}));
        let last = read["data"]["slides"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last["content_area"], reply["data"]["content_area"], "{sheet}");
    }
}
