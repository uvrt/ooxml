//! Text in a face typed off the theme (production round 66, made-up repro; decision
//! typed-face-fact-2026-12-15): a new deck, a slide on layout 1, two rectangles "Themed" and
//! "Typed", Verdana typed on "Typed" -- `check` with every include lists it with its fix,
//! and the fix (`font: "theme"`) takes it out so check is silent again.

use crate::common::{call, session};
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_slides::SlidesFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;

fn new_deck(s: &Session) -> DocId {
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: serde_json::Map::new(),
        fill: Vec::new(),
    };
    let made = NewDocument {
        size: None,
        title: None,
        author: None,
        template: None,
        created: "2026-01-05T09:00:00Z",
        locale: None,
        retry: &retry,
    };
    let bytes = SlidesFormat::default().new_document(&made, &s.open_env()).unwrap();
    s.open(Arc::from(bytes), DocKind::Pptx, "new.pptx").unwrap()
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// Every non_theme_fonts entry a check of every include lists.
fn checked(s: &Session, doc: &str) -> (Vec<Value>, String) {
    let reply = ok(call(
        s,
        "check",
        json!({"doc": doc, "include": ["fit", "collisions", "validate", "facts", "design", "layout"]}),
    ));
    let listed = reply["data"]["facts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| f["non_theme_fonts"].as_array().unwrap().clone())
        .collect();
    (listed, reply["summary"].as_str().unwrap_or_default().to_owned())
}

#[test]
fn a_face_typed_off_the_theme_is_checked_and_fixed() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let added = ok(call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Slide"})));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let shapes = ok(call(
        &s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "name": "Themed", "text": "Themed", "box": {"x": 40, "y": 300, "w": 200, "h": 60}},
            {"preset": "rect", "name": "Typed", "text": "Typed", "box": {"x": 300, "y": 300, "w": 200, "h": 60}},
        ]}),
    ));
    let typed = shapes["created"][1].as_str().unwrap().to_owned();
    assert_eq!(checked(&s, &doc).0, Vec::<Value>::new(), "nothing typed yet");

    // (the formatting call's own checks, which the host adds, are ooxml-tools-slides'
    // checks::tests::a_changing_call_lists_the_typed_faces_of_the_shapes_it_touched)
    ok(call(
        &s,
        "ppt_format_text",
        json!({"doc": doc, "items": [{"target": typed, "font": "Verdana"}]}),
    ));
    let fix = json!({"target": typed, "font": "theme"});

    // check with every include lists it, and its summary counts it
    let (listed, summary) = checked(&s, &doc);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["at"], json!(typed));
    assert_eq!(listed[0]["face"], json!("Verdana"));
    assert_eq!(listed[0]["source"], json!("run"));
    assert!(
        listed[0]["replaces"].as_str().unwrap().starts_with("+mn-lt "),
        "{listed:?}"
    );
    assert_eq!(listed[0]["fix"], fix);
    assert!(summary.contains("1 text(s) in faces off the theme"), "{summary}");

    // the fix takes the typed face out: nothing listed, on the call or in check
    ok(call(&s, "ppt_format_text", json!({"doc": doc, "items": [fix]})));
    let (listed, summary) = checked(&s, &doc);
    assert_eq!(listed, Vec::<Value>::new());
    assert!(!summary.contains("faces off the theme"), "{summary}");
}

#[test]
fn an_empty_font_is_ignored_with_a_note() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let added = ok(call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Slide"})));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let shapes = ok(call(
        &s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "text": "Bold", "box": {"x": 40, "y": 300, "w": 200, "h": 60}},
        ]}),
    ));
    let shape = shapes["created"][0].as_str().unwrap().to_owned();
    let reply = ok(call(
        &s,
        "ppt_format_text",
        json!({"doc": doc, "items": [{"target": shape, "font": "", "bold": true}]}),
    ));
    let warnings = reply["warnings"].to_string();
    assert!(warnings.contains("font ignored: it is empty"), "{reply}");
}
