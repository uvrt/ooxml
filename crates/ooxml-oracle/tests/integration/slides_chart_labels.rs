//! The axes of a chart whose names do not fit, told in the checks (decision
//! chart-labels-told-2026-12-27): once, by the call that made them so, and by `check`; and each way
//! out the note names, run: the size it asks for, shorter names, the names down the side.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session_with};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::HostSession;
use ooxml_session_slides::SlidesFormat;
use ooxml_tools_slides::MinContrast;
use serde_json::{json, Value};

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);
const SEVEN: [&str; 7] = [
    "Student services and support",
    "Teaching quality and feedback",
    "Library and study spaces",
    "Campus food and housing",
    "Careers advice and placements",
    "Sports and social clubs",
    "Digital tools and access",
];

/// A session of the deck, with a minimum contrast (whose charts are laid out for it) or none.
fn session(contrast: bool) -> HostSession {
    let minimum = if contrast { json!(4.5) } else { Value::Null };
    let format = SlidesFormat {
        min_contrast: MinContrast::given(&minimum, &Value::Null).unwrap(),
        ..SlidesFormat::new(repo_office_tables())
    };
    session_with(DECK, format)
}

fn ok(s: &HostSession, tool: &str, arguments: Value) -> Value {
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    reply
}

/// `edit_chart` doing `action` to `target`, with `more`.
fn edit(s: &HostSession, target: &str, action: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "action": action, "target": target});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    ok(s, "edit_chart", arguments)
}

/// A dot chart of `names` on s:258, `size` points large, with `more`: the reply and its address.
fn dots(s: &HostSession, names: &[&str], size: (u32, u32), more: Value) -> (Value, String) {
    let values: Vec<usize> = (0..names.len()).map(|i| 3 + (i * 7) % 5).collect();
    let mut arguments = json!({"chart_type": "dot", "box": {"x": 40, "y": 60, "w": size.0, "h": size.1},
        "categories": names, "data": [{"name": "Score", "values": values}]});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let added = edit(s, "s:258", "add", arguments);
    let chart = added["created"][0].as_str().unwrap().to_owned();
    (added, chart)
}

/// What a reply's checks tell of charts' labels.
fn told(reply: &Value) -> Vec<Value> {
    reply["checks"]["chart_labels"].as_array().cloned().unwrap_or_default()
}

fn checked(s: &HostSession, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1"});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    ok(s, "check", arguments)["data"].clone()
}

#[test]
fn seven_long_names_under_a_small_chart_are_told_once_and_fit_at_the_size_told() {
    for contrast in [false, true] {
        let s = session(contrast);
        let (added, chart) = dots(&s, &SEVEN, (300, 160), json!({}));
        let found = told(&added);
        println!("{}", serde_json::to_string(&added["checks"]).unwrap());
        assert_eq!(found.len(), 1, "{added:#}");
        let entry = &found[0];
        assert_eq!(
            (&entry["target"], &entry["axis"], &entry["rotated"], &entry["cut"]),
            (&json!(chart), &json!("category"), &json!(45), &json!(7))
        );
        for none in ["skipped", "overlap", "needs_height", "wider_than_slide"] {
            assert_eq!(entry.get(none), None, "{entry}");
        }
        // told by a check, with the contrast or without it, and not by the next edit
        assert_eq!(checked(&s, json!({}))["chart_labels"], json!([entry]));
        assert_eq!(checked(&s, json!({"contrast": 4.5}))["chart_labels"], json!([entry]));
        assert_eq!(
            checked(&s, json!({"include": ["collisions"]})).get("chart_labels"),
            None
        );
        let value = json!({"series": "Score", "category": SEVEN[0], "value": 4.5});
        assert_eq!(told(&edit(&s, &chart, "set_value", value)), Vec::<Value>::new());
        // narrower, the names upright: told again; at the width told: gone
        let size = |w: Value| json!({"doc": "d1", "items": [{"target": chart, "w": w}]});
        assert_eq!(told(&ok(&s, "ppt_set_shape", size(json!(120)))).len(), 1);
        let wide = ok(&s, "ppt_set_shape", size(entry["needs_width"].clone()));
        assert_eq!(told(&wide), Vec::<Value>::new());
        assert_eq!(checked(&s, json!({})).get("chart_labels"), None);
    }
}

#[test]
fn names_down_the_side_or_shorter_ones_are_a_way_out() {
    let s = session(false);
    let (lying, _) = dots(&s, &SEVEN, (420, 300), json!({"orientation": "horizontal"}));
    assert_eq!(told(&lying), Vec::<Value>::new());
    // (forty names: no slide is wide enough)
    let names: Vec<String> = (1..=40).map(|i| format!("Neighbourhood number {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (many, _) = dots(&s, &names, (500, 260), json!({}));
    let entry = &told(&many)[0];
    assert_eq!(entry["wider_than_slide"], json!(true), "{entry}");
    assert!(entry["skipped"].as_u64().unwrap() > 0, "{entry}");
    let note = many["checks"]["chart_labels_note"].as_str().unwrap();
    assert!(note.contains("orientation horizontal"), "{note}");
    // (five hundred: no slide PowerPoint has is, so no size is told)
    let names: Vec<String> = (1..=500).map(|i| format!("Neighbourhood number {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (most, _) = dots(&s, &names, (500, 260), json!({}));
    let entry = &told(&most)[0];
    assert_eq!(
        (&entry["wider_than_slide"], entry.get("needs_width")),
        (&json!(true), None),
        "{entry}"
    );
    // (a name with accents, which wraps at its spaces and is no fault)
    let few = ["Réseau des élèves", "Beta", "Internationalisation of studies"];
    let (long, chart) = dots(&s, &few, (200, 160), json!({}));
    assert_eq!(told(&long).len(), 1, "{long:#}");
    let shorter = json!({"category": few[2], "text": "Études à l'étranger"});
    assert_eq!(told(&edit(&s, &chart, "rename_category", shorter)), Vec::<Value>::new());
}

#[test]
fn at_most_twelve_axes_a_slide_are_listed_and_the_rest_counted() {
    let s = session(false);
    for _ in 0..14 {
        dots(&s, &SEVEN, (200, 120), json!({}));
    }
    let data = checked(&s, json!({"slides": [3]}));
    assert_eq!(data["chart_labels"].as_array().unwrap().len(), 12);
    assert_eq!(data["chart_labels_left_out"], json!(2));
}

#[test]
fn a_batch_tells_of_the_charts_it_wrote_and_of_no_other() {
    let s = session(false);
    let add = json!({"tool": "edit_chart", "arguments": {"doc": "d1", "action": "add", "target": "s:258", "chart_type": "column",
        "box": {"x": 40, "y": 60, "w": 200, "h": 160}, "categories": SEVEN,
        "data": [{"name": "Score", "values": [3, 5, 4, 6, 2, 7, 5]}]}});
    let batch = ok(&s, "batch", json!({"ops": [add]}));
    assert_eq!(told(&batch).len(), 1, "{batch:#}");
    let shape = json!({"tool": "ppt_add_shape", "arguments": {"doc": "d1", "slide": "s:258", "items": [{"preset": "rect",
        "box": {"x": 700, "y": 400, "w": 60, "h": 40}}]}});
    assert_eq!(told(&ok(&s, "batch", json!({"ops": [shape]}))), Vec::<Value>::new());
}
