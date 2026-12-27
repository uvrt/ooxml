//! A chart's text held to the application's minimum contrast (decision
//! contrast-charts-2026-12-27): the call that makes it hard to read says so once, with the call
//! that mends it, which does; a chart the call did not touch is not told of.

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
const DARK: &str = "#1F3864";
const PALE: &str = "#DCE6F2";

fn held() -> HostSession {
    let format = SlidesFormat {
        min_contrast: MinContrast::given(&json!(4.5), &Value::Null).unwrap(),
        ..SlidesFormat::new(repo_office_tables())
    };
    session_with(DECK, format)
}

fn ok(s: &HostSession, tool: &str, arguments: Value) -> Value {
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    reply
}

/// `edit_chart` doing `action` to `chart`, with `more`.
fn edit(s: &HostSession, chart: &str, action: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "action": action, "target": chart});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    ok(s, "edit_chart", arguments)
}

/// A stacked column chart on `slide` of two series filled `fills`, its labels in the middle of its bars.
fn chart(s: &HostSession, slide: &str, fills: [&str; 2]) -> String {
    let added = edit(
        s,
        slide,
        "add",
        json!({"chart_type": "stacked_column", "box": {"x": 40, "y": 60, "w": 600, "h": 320},
               "categories": ["North", "South", "East"], "colors": fills,
               "data": [{"name": "Berths", "values": [12, 11, 13]}, {"name": "Cranes", "values": [13, 12, 11]}]}),
    );
    let chart = added["created"][0].as_str().unwrap().to_owned();
    edit(s, &chart, "show_data_labels", json!({}));
    chart
}

/// What a reply's checks tell of charts: each `(part, count, of)`.
fn told(reply: &Value) -> Vec<(String, u64, Option<u64>)> {
    let listed = reply["checks"]["contrast"].as_array().into_iter().flatten();
    listed
        .map(|e| {
            let part = e["part"].as_str().unwrap_or_default().to_owned();
            (part, e["count"].as_u64().unwrap_or(1), e["of"].as_u64())
        })
        .collect()
}

fn labels(s: &HostSession, chart: &str, colour: &str) -> Value {
    let style = json!({"part": "data_labels", "style": {"color": colour}});
    edit(s, chart, "set_text_style", style)
}

/// Every entry of a check of `chart`'s text.
fn checked(s: &HostSession) -> Vec<Value> {
    let data = ok(s, "check", json!({"doc": "d1", "contrast": 4.5}))["data"].clone();
    let listed = data["contrast"].as_array().unwrap().iter();
    listed.filter(|e| e.get("part").is_some()).cloned().collect()
}

#[test]
fn labels_nobody_can_read_are_told_once_and_the_fix_mends_them() {
    let s = held();
    let chart = chart(&s, "s:258", [PALE, PALE]);
    let white = labels(&s, &chart, "#FFFFFF");
    assert_eq!(told(&white), [("label:0/0".to_owned(), 6, None)], "{white:#}");
    let entry = &white["checks"]["contrast"][0];
    assert_eq!((&entry["shape"], &entry["behind"]), (&json!(chart), &json!(PALE)));
    let note = white["checks"]["contrast_note"].as_str().unwrap();
    assert!(note.contains("label:<series>/<point>"), "{note}");
    // another value, another shape: nothing they did not cause
    let value = json!({"series": "Berths", "category": "North", "value": 12.5});
    assert_eq!(told(&edit(&s, &chart, "set_value", value)), []);
    let shape = json!({"doc": "d1", "slide": "s:258", "items": [{"preset": "rect", "fill": DARK,
        "box": {"x": 700, "y": 400, "w": 60, "h": 40}}]});
    assert_eq!(told(&ok(&s, "ppt_add_shape", shape)), []);
    // the fix, run as it stands
    assert_eq!(checked(&s).len(), 1);
    let mut fix = entry["fix"].clone();
    assert_eq!(fix["style"], json!({"color": "text1", "size": 11.97}));
    fix["doc"] = json!("d1");
    assert_eq!(told(&ok(&s, "edit_chart", fix)), []);
    assert_eq!(checked(&s), Vec::<Value>::new());
}

#[test]
fn a_fix_reads_behind_every_label_or_there_is_none() {
    let s = held();
    let chart = chart(&s, "s:258", [PALE, DARK]);
    let black = labels(&s, &chart, "#000000");
    assert_eq!(told(&black), [("label:1/0".to_owned(), 3, Some(6))], "{black:#}");
    assert_eq!(black["checks"]["contrast"][0].get("fix"), None);
    // the dark bars made pale: every label reads
    let pale = json!({"series": "Cranes", "style": {"fill": PALE}});
    assert_eq!(told(&edit(&s, &chart, "format_series", pale)), []);
    assert_eq!(checked(&s), Vec::<Value>::new());
}

#[test]
fn each_part_of_a_pale_chart_has_its_fix() {
    let s = held();
    let chart = chart(&s, "s:258", [PALE, PALE]);
    edit(&s, &chart, "set_title", json!({"text": "Berths by quay"}));
    edit(&s, &chart, "set_axis_title", json!({"axis": "value", "text": "Number"}));
    edit(&s, &chart, "set_legend", json!({"position": "bottom"}));
    let pale = edit(
        &s,
        &chart,
        "set_text_style",
        json!({"style": {"color": "#D9D9D9", "size": 12}}),
    );
    let mut parts: Vec<String> = told(&pale).into_iter().map(|(part, ..)| part).collect();
    parts.sort();
    assert_eq!(
        parts,
        [
            "axis:category",
            "axis:value",
            "axis_title:value",
            "label:0/0",
            "legend:0",
            "title"
        ]
    );
    // one after another, as they stand
    for _ in 0..5 {
        let Some(entry) = checked(&s).into_iter().next() else {
            break;
        };
        let mut fix = entry["fix"].clone();
        fix["doc"] = json!("d1");
        ok(&s, "edit_chart", fix);
    }
    assert_eq!(checked(&s), Vec::<Value>::new());
}

#[test]
fn a_dark_background_under_a_chart_is_told_and_a_copied_slide_counts_as_one() {
    let s = held();
    chart(&s, "s:258", [PALE, PALE]);
    let dark = json!({"doc": "d1", "items": [{"targets": ["258"], "fill": "#202020"}]});
    let reply = ok(&s, "ppt_set_shape", dark);
    let parts: Vec<_> = told(&reply).into_iter().map(|(part, ..)| part).collect();
    assert!(parts.contains(&"axis:category".to_owned()), "{reply:#}");
    let copy = json!({"doc": "d1", "action": "duplicate", "slide": "s:258"});
    let copied = ok(&s, "ppt_manage_slides", copy);
    assert_eq!(told(&copied).len(), parts.len(), "{copied:#}");
}

/// A lying dot chart is told as the dot chart a reader sees, whatever carries it: its hidden
/// series and axes have no name and take no number.
#[test]
fn a_lying_dot_chart_is_told_by_what_a_reader_sees_of_it() {
    for connector in ["axis", "range"] {
        let s = held();
        let added = edit(
            &s,
            "s:258",
            "add",
            json!({"chart_type": "dot", "orientation": "horizontal", "connector": connector,
                   "box": {"x": 40, "y": 60, "w": 600, "h": 320}, "categories": ["North", "South", "East"],
                   "data": [{"name": "Berths", "values": [null, 11, 13]}, {"name": "Cranes", "values": [9, 12, 7]}]}),
        );
        let chart = added["created"][0].as_str().unwrap().to_owned();
        edit(&s, &chart, "show_data_labels", json!({}));
        edit(&s, &chart, "set_legend", json!({"position": "bottom"}));
        let mut replies = vec![labels(&s, &chart, "#FFFFFF")];
        assert_eq!(
            told(&replies[0]),
            [("label:0/1".to_owned(), 5, None)],
            "{connector}: {:#}",
            replies[0]
        );
        for part in ["axis_labels", "legend"] {
            let style = json!({"part": part, "style": {"color": "#D9D9D9"}});
            replies.push(edit(&s, &chart, "set_text_style", style));
        }
        let parts = |reply: &Value| -> Vec<String> {
            let mut parts: Vec<String> = told(reply).into_iter().map(|(part, ..)| part).collect();
            parts.sort();
            parts
        };
        assert_eq!(
            parts(&replies[1]),
            ["axis:category", "axis:value"],
            "{connector}: {:#}",
            replies[1]
        );
        let legend = &replies[2]["checks"]["contrast"][0];
        assert_eq!(
            (&legend["part"], &legend["text"]),
            (&json!("legend:0"), &json!("Berths")),
            "{connector}"
        );
        assert_eq!(legend["count"], 2, "{connector}: {legend:#}");
        for _ in 0..4 {
            let Some(entry) = checked(&s).into_iter().next() else {
                break;
            };
            let mut fix = entry["fix"].clone();
            fix["doc"] = json!("d1");
            replies.push(ok(&s, "edit_chart", fix));
        }
        assert_eq!(checked(&s), Vec::<Value>::new(), "{connector}");
        let said = replies.iter().map(Value::to_string).collect::<String>();
        for hidden in ["Dot position", "Line from", "Line length", "secondary"] {
            assert!(!said.contains(hidden), "{connector}: {hidden}");
        }
    }
}
