//! `edit_chart` through a session: a reply says changed only where the call made a version,
//! and a call that finds the chart so already changes nothing and says so (tool-design rules
//! 2 and 3). A legend shown elsewhere is moved as Office moves one (decision
//! chart-legend-moves-2026-12-10).

use crate::common::{call, session, DECK};
use ooxml_session::{DocId, DocKind, Session};
use serde_json::{json, Value};
use std::sync::Arc;

/// The deck's chart frame, and its chart part.
const CHART: &str = "256.6";
const PART: &str = "ppt/charts/chart1.xml";

/// The chart part as the head holds it.
fn chart_xml(s: &Session, doc: &DocId) -> String {
    let head = s.snapshot(doc).unwrap();
    let tree = head.package().tree(PART).unwrap().unwrap();
    String::from_utf8(tree.write()).unwrap()
}

/// The head's version number.
fn version(s: &Session, doc: &DocId) -> u64 {
    s.snapshot(doc).unwrap().version()
}

/// `edit_chart` on the deck's chart with `arguments` (and its `doc` and `target`), checked:
/// a success says changed exactly where it made a version and changed the chart's package;
/// a no-op says why. Whether it changed the deck.
fn edited(s: &Session, doc: &DocId, mut arguments: Value) -> bool {
    arguments["doc"] = json!(doc.to_string());
    arguments["target"] = json!(CHART);
    let (before, xml) = (version(s, doc), chart_xml(s, doc));
    let reply = call(s, "edit_chart", arguments.clone());
    assert_eq!(reply["ok"], json!(true), "{arguments}: {reply}");
    let after = version(s, doc);
    let changed = reply["changed"].as_array().unwrap();
    if changed.is_empty() {
        assert_eq!(
            after, before,
            "{arguments}: no change said, yet a version made: {reply}"
        );
        assert_eq!(
            chart_xml(s, doc),
            xml,
            "{arguments}: no change said, yet the chart changed"
        );
        let summary = reply["summary"].as_str().unwrap();
        assert!(summary.starts_with("Nothing to change"), "{arguments}: {reply}");
        let warnings = reply["warnings"].as_array().unwrap();
        assert!(
            warnings
                .iter()
                .any(|w| w.as_str().unwrap().contains("nothing was changed")),
            "{arguments}: {reply}"
        );
        assert!(reply["data"].is_object(), "{arguments}: the chart read back: {reply}");
        false
    } else {
        assert_eq!(changed, &[json!(CHART)], "{arguments}: {reply}");
        assert!(
            after > before,
            "{arguments}: changed said, yet no version made: {reply}"
        );
        true
    }
}

fn opened(s: &Session) -> DocId {
    s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap()
}

#[test]
fn set_legend_moves_a_shown_legend() {
    let s = session();
    let doc = opened(&s);
    assert!(chart_xml(&s, &doc).contains(r#"<c:legendPos val="b"/>"#));
    // the deck's legend is at the bottom: each other position moves it, the same one is a no-op
    for (position, val) in [("top", "t"), ("left", "l"), ("right", "r"), ("bottom", "b")] {
        assert!(
            edited(&s, &doc, json!({"action": "set_legend", "position": position})),
            "{position}"
        );
        let xml = chart_xml(&s, &doc);
        assert!(
            xml.contains(&format!(r#"<c:legendPos val="{val}"/>"#)),
            "{position}: {xml}"
        );
        // moved as Office moves it: its layout taken away, not overlapping the plot
        let moved = format!(r#"<c:legend><c:legendPos val="{val}"/><c:overlay val="0"/></c:legend>"#);
        assert!(xml.contains(&moved), "{position}: {xml}");
        assert!(
            !edited(&s, &doc, json!({"action": "set_legend", "position": position})),
            "{position} again"
        );
    }
    // without a position: on the right
    assert!(edited(&s, &doc, json!({"action": "set_legend"})));
    assert!(chart_xml(&s, &doc).contains(r#"<c:legendPos val="r"/>"#));
    assert!(edited(&s, &doc, json!({"action": "set_legend", "position": "none"})));
    assert!(!chart_xml(&s, &doc).contains("<c:legend>"));
    assert!(!edited(&s, &doc, json!({"action": "set_legend", "position": "none"})));
    assert!(edited(&s, &doc, json!({"action": "set_legend", "position": "top"})));
    assert!(chart_xml(&s, &doc).contains(r#"<c:legend><c:legendPos val="t"/><c:overlay val="0"/></c:legend>"#));
}

#[test]
fn set_legend_top_is_committed_and_undone() {
    let s = session();
    let doc = opened(&s);
    let reply = call(
        &s,
        "edit_chart",
        json!({"doc": doc.to_string(), "target": CHART, "action": "set_legend", "position": "top"}),
    );
    assert_eq!(reply["changed"], json!([CHART]), "{reply}");
    assert!(chart_xml(&s, &doc).contains(r#"<c:legendPos val="t"/>"#));
    let undone = call(&s, "undo", json!({"doc": doc.to_string()}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert!(chart_xml(&s, &doc).contains(r#"<c:legendPos val="b"/>"#));
}

// Every action that changes a chart, on the deck's chart (one series, Coverage: 3, 4, 5 over
// Reader, Writer, Renderer; titled "Chart contract"; its legend at the bottom): each call
// either commits a change or says nothing changed (`edited` checks which), and made again finds
// it so already where it asks for a state (not where it adds or removes one more).

#[test]
fn every_edit_chart_action_asking_a_state_commits_once_then_says_nothing_changed() {
    let again_a_no_op = [
        json!({"action": "set_values", "series": "Coverage", "values": [1, 2, 3]}),
        json!({"action": "set_value", "series": "Coverage", "category": "Reader", "value": 9}),
        json!({"action": "set_title", "text": "Another title"}),
        json!({"action": "set_title"}),
        json!({"action": "set_axis_title", "axis": "value", "text": "Units"}),
        json!({"action": "set_legend", "position": "top"}),
        json!({"action": "set_legend", "position": "none"}),
        json!({"action": "show_data_labels"}),
        json!({"action": "set_gap_width", "value": 80}),
        json!({"action": "set_axis_scale", "axis": "value", "scale": {"max": 10}}),
        json!({"action": "set_gridlines", "axis": "value", "gridlines": "both"}),
        json!({"action": "format_series", "series": "Coverage", "style": {"fill": "accent2"}}),
        json!({"action": "format_point", "series": "Coverage", "category": "Writer", "style": {"fill": "accent3"}}),
        json!({"action": "set_text_style", "part": "title", "style": {"bold": true}}),
        json!({"action": "set_point_labels", "series": "Coverage", "labels": ["a", "b", "c"]}),
    ];
    for arguments in again_a_no_op {
        let s = session();
        let doc = opened(&s);
        assert!(
            edited(&s, &doc, arguments.clone()),
            "{arguments}: the first call changes the chart"
        );
        assert!(
            !edited(&s, &doc, arguments.clone()),
            "{arguments}: made again, nothing to change"
        );
    }
}

#[test]
fn a_rename_made_again_says_nothing_changed() {
    for (first, again) in [
        (
            json!({"action": "rename_category", "category": "Reader", "text": "Readers"}),
            json!({"action": "rename_category", "category": "Readers", "text": "Readers"}),
        ),
        (
            json!({"action": "rename_series", "series": "Coverage", "text": "Cover"}),
            json!({"action": "rename_series", "series": "Cover", "text": "Cover"}),
        ),
    ] {
        let s = session();
        let doc = opened(&s);
        assert!(edited(&s, &doc, first.clone()), "{first}");
        assert!(!edited(&s, &doc, again.clone()), "{again}: nothing to change");
    }
}

#[test]
fn an_edit_chart_action_on_the_chart_as_it_is_says_nothing_changed() {
    for arguments in [
        json!({"action": "set_values", "series": "Coverage", "values": [3, 4, 5]}),
        json!({"action": "set_value", "series": "Coverage", "category": "Reader", "value": 3}),
        json!({"action": "rename_category", "category": "Reader", "text": "Reader"}),
        json!({"action": "rename_series", "series": "Coverage", "text": "Coverage"}),
        json!({"action": "set_title", "text": "Chart contract"}),
        json!({"action": "set_legend", "position": "bottom"}),
        json!({"action": "hide_data_labels"}),
    ] {
        let s = session();
        let doc = opened(&s);
        assert!(!edited(&s, &doc, arguments.clone()), "{arguments}: so already");
    }
}

#[test]
fn adding_and_removing_commit_each_time() {
    for arguments in [
        json!({"action": "add_category", "text": "Checker", "values": [6]}),
        json!({"action": "add_series", "text": "Extra", "values": [1, 2, 3]}),
    ] {
        let s = session();
        let doc = opened(&s);
        assert!(edited(&s, &doc, arguments.clone()), "{arguments}");
        assert!(edited(&s, &doc, arguments.clone()), "{arguments} again");
    }
    let s = session();
    let doc = opened(&s);
    assert!(edited(
        &s,
        &doc,
        json!({"action": "remove_category", "category": "Renderer"})
    ));
    assert!(edited(
        &s,
        &doc,
        json!({"action": "add_series", "text": "Extra", "values": [1, 2]})
    ));
    assert!(edited(&s, &doc, json!({"action": "remove_series", "series": "Extra"})));
    assert!(edited(&s, &doc, json!({"action": "show_data_labels"})));
    assert!(edited(&s, &doc, json!({"action": "hide_data_labels"})));
    assert!(!edited(&s, &doc, json!({"action": "hide_data_labels"})));
}

#[test]
fn a_line_series_made_again_is_refused_not_said_changed() {
    // the only series drawn as a line makes the chart a line chart: made again, it is refused
    // (a line series goes on a column chart), not said changed
    let s = session();
    let doc = opened(&s);
    let line = json!({"action": "set_series_type", "series": "Coverage", "chart_type": "line"});
    assert!(edited(&s, &doc, line.clone()));
    let mut again = line;
    again["doc"] = json!(doc.to_string());
    again["target"] = json!(CHART);
    assert_eq!(call(&s, "edit_chart", again)["ok"], json!(false));
}
