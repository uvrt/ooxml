//! Shapes of one slide as the store keys them (phase 4 CF-D2): a writer's step on one shape is
//! taken back from under another writer's step on another shape of the same slide, and a step
//! that read the whole slide after it still holds it (entangled), while a new shape reads
//! only the slide's members (its id, its place); a scoped undo puts back the
//! other slide's part as it was, changing only its own.

use crate::common::{call_as, session, DECK};
use ooxml_session::{CallContext, Caller, DocId, DocKind, Session};
use ooxml_xml::view::local;
use ooxml_xml::Element;
use serde_json::{json, Value};
use std::sync::Arc;

fn as_writer(writer: &str) -> CallContext {
    CallContext {
        caller: Caller::named(writer),
        ..CallContext::default()
    }
}

fn set_text(target: &str, text: &str, d: &str) -> Value {
    json!({"doc": d, "items": [{"target": target, "text": text}]})
}

/// Every text run of the deck's first slide, as the head has it.
fn texts(s: &Session, doc: &DocId) -> Vec<String> {
    let head = s.snapshot(doc).unwrap();
    let tree = head.package().tree("ppt/slides/slide1.xml").unwrap().unwrap();
    let mut out = Vec::new();
    runs(tree.root(), &mut out);
    out
}

fn runs(element: &Element, out: &mut Vec<String>) {
    if local(element) == "t" {
        out.push(ooxml_xml::view::text(element));
    }
    for child in ooxml_xml::view::elements(element) {
        runs(child, out);
    }
}

#[test]
fn a_shapes_step_is_taken_back_from_under_another_shapes_step() {
    let s = session();
    let doc = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let d = doc.to_string();
    let (a, b) = (as_writer("a"), as_writer("b"));
    let first = call_as(&s, "ppt_set_text", set_text("256.2", "from a", &d), &a);
    assert_eq!(first["ok"], json!(true), "{first}");
    let second = call_as(&s, "ppt_set_text", set_text("256.1", "from b", &d), &b);
    assert_eq!(second["ok"], json!(true), "{second}");
    // a's step wrote shape 2 only; b's read and wrote shape 1 only: a's undo takes its step out
    let undone = call_as(&s, "undo", json!({"doc": d}), &a);
    assert_eq!(undone["ok"], json!(true), "{undone}");
    let now = texts(&s, &doc);
    assert!(
        now.iter().any(|t| t == "from b") && !now.iter().any(|t| t == "from a"),
        "{now:?}"
    );
}

#[test]
fn a_step_that_read_the_whole_slide_after_it_still_holds_it() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let (a, b) = (as_writer("a"), as_writer("b"));
    let first = call_as(&s, "ppt_set_text", set_text("256.2", "from a", &d), &a);
    assert_eq!(first["ok"], json!(true), "{first}");
    // a deletion reads the whole slide: it is not read by shape
    let delete = json!({"doc": d, "targets": ["256.3"], "action": "delete"});
    let second = call_as(&s, "ppt_arrange", delete, &b);
    assert_eq!(second["ok"], json!(true), "{second}");
    let undone = call_as(&s, "undo", json!({"doc": d}), &a);
    assert_eq!(undone["ok"], json!(false), "{undone}");
}

#[test]
fn a_new_shape_reads_the_slides_members_not_its_shapes() {
    let s = session();
    let doc = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let d = doc.to_string();
    let (a, b) = (as_writer("a"), as_writer("b"));
    let first = call_as(&s, "ppt_set_text", set_text("256.2", "from a", &d), &a);
    assert_eq!(first["ok"], json!(true), "{first}");
    // its id drawn from the members and the ledger, its place the end: a's step on shape 2 is
    // taken out from under it
    let shape = json!({"doc": d, "slide": "s:256", "items": [{"preset": "textbox", "text": "from b", "box": {"x": 10, "y": 10, "w": 100, "h": 40}}]});
    let second = call_as(&s, "ppt_add_shape", shape, &b);
    assert_eq!(second["ok"], json!(true), "{second}");
    let undone = call_as(&s, "undo", json!({"doc": d}), &a);
    assert_eq!(undone["ok"], json!(true), "{undone}");
    let now = texts(&s, &doc);
    assert!(
        now.iter().any(|t| t == "from b") && !now.iter().any(|t| t == "from a"),
        "{now:?}"
    );
}

#[test]
fn a_scoped_undo_changes_only_its_own_slides_part() {
    // pptx-agent 0.1's frozen test_undo_by_slide_leaves_the_other_slides_changes, by two
    // writers: a's 256, b's 257, a's 256; 257's step taken out, then 256's two, which change
    // 256's part only
    let shape = |d: &str, slide: &str| json!({"doc": d, "slide": slide, "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 100, "h": 50}}]});
    let s = session();
    let deck: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/notes-by-pptx-agent-0.1.pptx");
    let doc = s.open(Arc::from(deck), DocKind::Pptx, "deck.pptx").unwrap();
    let d = doc.to_string();
    for (writer, slide) in [("a", "s:256"), ("b", "s:257"), ("a", "s:256")] {
        let reply = call_as(&s, "ppt_add_shape", shape(&d, slide), &as_writer(writer));
        assert_eq!(reply["ok"], json!(true), "{reply}");
    }
    let reply = call_as(&s, "undo", json!({"doc": d, "scope": "257"}), &as_writer("b"));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let before = s.snapshot(&doc).unwrap();
    let reply = call_as(
        &s,
        "undo",
        json!({"doc": d, "scope": "s:256", "steps": 2}),
        &as_writer("a"),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let after = s.snapshot(&doc).unwrap();
    let slide = ooxml_slides::Deck::read(after.package().clone())
        .unwrap()
        .slide(256)
        .unwrap()
        .part
        .clone();
    assert_eq!(
        ooxml_session::changed_parts(before.package(), after.package()),
        vec![slide]
    );
}

/// Writer a's call, then writer b's: whether a's undo then takes a's step out from under b's
/// (b's tool read by shape, a's shape not among those it read), or is refused, entangled.
fn undone_under(a_call: (&str, Value), b_call: (&str, Value)) -> bool {
    undone_after(&[], a_call, b_call)
}

/// As [`undone_under`], after writer c's calls `first`.
fn undone_after(first: &[(&str, Value)], a_call: (&str, Value), b_call: (&str, Value)) -> bool {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let with_doc = |mut arguments: Value| {
        arguments["doc"] = json!(d);
        arguments
    };
    for (tool, arguments) in first {
        let reply = call_as(&s, tool, with_doc(arguments.clone()), &as_writer("c"));
        assert_eq!(reply["ok"], json!(true), "{reply}");
    }
    let (a, b) = (as_writer("a"), as_writer("b"));
    let first = call_as(&s, a_call.0, with_doc(a_call.1), &a);
    assert_eq!(first["ok"], json!(true), "{first}");
    let second = call_as(&s, b_call.0, with_doc(b_call.1), &b);
    assert_eq!(second["ok"], json!(true), "{second}");
    let undone = call_as(&s, "undo", json!({"doc": d}), &a);
    undone["ok"] == json!(true)
}

/// A tool opted in to reading by shape (CF-D2 PR3): a's step on another shape of the slide is
/// taken out from under its step; a's step on the shape it read is not.
fn reads_by_shape(other: (&str, Value), same: (&str, Value), call: (&str, Value)) {
    assert!(undone_under(other, call.clone()), "{} on another shape", call.0);
    assert!(!undone_under(same, call.clone()), "{} on the same shape", call.0);
}

fn text_of(target: &str) -> (&'static str, Value) {
    ("ppt_set_text", json!({"items": [{"target": target, "text": "from a"}]}))
}

fn named(target: &str) -> (&'static str, Value) {
    (
        "ppt_set_shape",
        json!({"items": [{"target": target, "name": "named by a"}]}),
    )
}

#[test]
fn set_shape_reads_by_shape() {
    // the picture moved (no connector glued to it) and filled
    let moved = (
        "ppt_set_shape",
        json!({"items": [{"target": "256.3", "x": 300, "y": 20}]}),
    );
    reads_by_shape(text_of("256.1"), named("256.3"), moved);
    let filled = (
        "ppt_set_shape",
        json!({"items": [{"target": "256.2", "fill": "accent2"}]}),
    );
    reads_by_shape(text_of("256.1"), text_of("256.2"), filled);
}

#[test]
fn a_shape_moved_with_a_connector_glued_to_it_reads_the_slide_whole() {
    // the connector routed again reads the shapes its ends are glued to: the slide whole
    let moved = (
        "ppt_set_shape",
        json!({"items": [{"target": "256.2", "x": 300, "y": 20}]}),
    );
    assert!(!undone_under(text_of("256.1"), moved));
}

#[test]
fn arrange_reads_by_shape() {
    let front = ("ppt_arrange", json!({"targets": ["256.3"], "action": "front"}));
    reads_by_shape(text_of("256.1"), named("256.3"), front);
    let shifted = ("ppt_arrange", json!({"targets": ["256.3"], "action": "move", "dx": 10}));
    reads_by_shape(text_of("256.1"), named("256.3"), shifted);
    let filled = (
        "ppt_set_shape",
        json!({"items": [{"targets": ["256.2", "256.3"], "alt_text": "Two of them"}]}),
    );
    reads_by_shape(text_of("256.1"), named("256.3"), filled);
    let align = (
        "ppt_arrange",
        json!({"targets": ["256.3"], "action": "align", "edge": "top", "to": "slide"}),
    );
    reads_by_shape(text_of("256.1"), named("256.3"), align);
    let group = ("ppt_arrange", json!({"targets": ["256.3", "256.5"], "action": "group"}));
    reads_by_shape(text_of("256.1"), named("256.3"), group);
}

#[test]
fn ungroup_reads_by_shape() {
    // a group of the picture and the table, made first by a third writer
    let group = ("ppt_arrange", json!({"targets": ["256.3", "256.5"], "action": "group"}));
    let ungroup = ("ppt_arrange", json!({"targets": ["256.7"], "action": "ungroup"}));
    assert!(undone_after(
        std::slice::from_ref(&group),
        text_of("256.1"),
        ungroup.clone()
    ));
    assert!(!undone_after(&[group], named("256.3"), ungroup));
}

#[test]
fn text_formatting_reads_by_shape() {
    let format = (
        "ppt_format_text",
        json!({"items": [{"target": "256.2", "bold": true, "bullet": "bullet"}]}),
    );
    reads_by_shape(text_of("256.1"), text_of("256.2"), format);
    let formatted = (
        "ppt_set_text",
        json!({"items": [{"target": "256.2", "paragraphs": [{"runs": [{"text": "b", "italic": true}], "bullet": "bullet"}],
            "frame": {"anchor": "middle"}}]}),
    );
    reads_by_shape(text_of("256.1"), text_of("256.2"), formatted);
}

#[test]
fn tables_read_by_shape() {
    let cells = |text: &str| {
        (
            "ppt_edit_table",
            json!({"target": "256.5", "action": "set_cells", "cells": [{"row": 1, "col": 1, "text": text}]}),
        )
    };
    for action in [
        json!({"target": "256.5", "action": "insert_row", "index": 1}),
        json!({"target": "256.5", "action": "format_cells", "fill": "accent2", "rows": [0]}),
        json!({"target": "256.5", "action": "set_widths", "sizes": [120, 90]}),
        json!({"target": "256.5", "action": "merge", "span": {"row": 0, "col": 0, "to_col": 1}}),
    ] {
        reads_by_shape(text_of("256.1"), cells("from a"), ("ppt_edit_table", action));
    }
    // a new table: its id drawn from the members, which a's new shape changed
    let table = (
        "ppt_add_table",
        json!({"slide": "s:256", "rows": 2, "columns": 2, "box": {"x": 10, "y": 300, "w": 200, "h": 60}}),
    );
    let added = (
        "ppt_add_shape",
        json!({"slide": "s:256", "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 50}}]}),
    );
    reads_by_shape(text_of("256.1"), added, table);
}

#[test]
fn charts_read_by_shape() {
    let title = (
        "edit_chart",
        json!({"target": "256.6", "action": "set_title", "text": "from b"}),
    );
    reads_by_shape(text_of("256.1"), named("256.6"), title);
    let chart = (
        "edit_chart",
        json!({"target": "s:256", "action": "add", "chart_type": "column",
        "box": {"x": 10, "y": 10, "w": 200, "h": 150}, "categories": ["Q1", "Q2"], "data": [{"name": "b", "values": [1, 2]}]}),
    );
    let added = (
        "ppt_add_shape",
        json!({"slide": "s:256", "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 50}}]}),
    );
    reads_by_shape(text_of("256.1"), added, chart);
}

#[test]
fn new_shapes_with_paragraphs_or_fitted_read_by_shape() {
    let added = (
        "ppt_add_shape",
        json!({"slide": "s:256", "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 50}}]}),
    );
    for item in [
        json!({"preset": "textbox", "paragraphs": [{"runs": [{"text": "b", "bold": true}], "bullet": "bullet"}], "box": {"x": 10, "y": 300, "w": 100, "h": 40}}),
        json!({"preset": "textbox", "text": "b", "fit_height": true, "box": {"x": 10, "y": 300, "w": 100, "h": 40}}),
        json!({"preset": "textbox", "text": "b", "frame": {"anchor": "bottom"}, "box": {"x": 10, "y": 300, "w": 100, "h": 40}}),
    ] {
        let shape = ("ppt_add_shape", json!({"slide": "s:256", "items": [item]}));
        reads_by_shape(text_of("256.1"), added.clone(), shape);
    }
}
