//! `broken_word` (decision broken-word-fact-2026-12-26) in a call's checks: a word cut in two is told
//! by the call that wrote its shape or made its slide, alone or in a batch, never by one that
//! touched the slide otherwise; `check` tells it, and a save lists it and saves.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use serde_json::{json, Value};

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);

/// A box 80 points wide holding "Our stakeholder map", on `slide`.
fn box_on(slide: &str) -> Value {
    json!({"doc": "d1", "slide": slide, "items": [
        {"preset": "rect", "box": {"x": 40, "y": 300, "w": 80, "h": 120}, "text": "Our stakeholder map"}]})
}

/// The words a reply's checks tell.
fn told(reply: &Value) -> Vec<&str> {
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let listed = reply["checks"]["broken_word"].as_array();
    listed
        .into_iter()
        .flatten()
        .map(|e| e["word"].as_str().unwrap())
        .collect()
}

#[test]
fn a_call_tells_the_words_it_cut_and_not_those_cut_before_it() {
    let s = session(DECK);
    let added = call(&s, "ppt_add_shape", box_on("s:257"));
    assert_eq!(told(&added), ["stakeholder"]);
    let shape = added["checks"]["broken_word"][0]["shape"].as_str().unwrap().to_owned();
    let over = added["checks"]["broken_word"][0]["over"].as_f64().unwrap();
    // the slide moved; another shape written on it
    let moved = json!({"doc": "d1", "action": "move", "slide": "s:257", "to": 1});
    assert!(told(&call(&s, "ppt_manage_slides", moved)).is_empty());
    let mut other = box_on("s:257");
    other["items"][0]["text"] = json!("Map");
    assert!(told(&call(&s, "ppt_add_shape", other)).is_empty());
    // a check, and a save, which it does not stop
    let checked = call(&s, "check", json!({"doc": "d1"}));
    assert_eq!(checked["data"]["broken_word"][0]["word"], "stakeholder", "{checked:#}");
    let saved = call(
        &s,
        "save_document",
        json!({"doc": "d1", "name": "deck.pptx", "format": "pptx"}),
    );
    assert_eq!(saved["ok"], json!(true), "{saved:#}");
    assert!(saved.to_string().contains("\"broken_word\":[{"), "{saved:#}");
    // the box wider by what it says
    let wider = json!({"doc": "d1", "items": [{"targets": [shape], "w": 80.0 + over}]});
    assert!(told(&call(&s, "ppt_set_shape", wider)).is_empty());
    let checked = call(&s, "check", json!({"doc": "d1"}));
    assert!(checked["data"].get("broken_word").is_none(), "{checked:#}");
}

#[test]
fn a_batch_tells_the_words_of_the_shapes_it_wrote_and_of_the_slides_it_made() {
    let s = session(DECK);
    let op = |tool: &str, arguments: Value| json!({"tool": tool, "arguments": arguments});
    let added = call(&s, "batch", json!({"ops": [op("ppt_add_shape", box_on("s:257"))]}));
    assert_eq!(told(&added), ["stakeholder"]);
    let moved = json!({"doc": "d1", "action": "move", "slide": "s:257", "to": 1});
    let mut other = box_on("s:257");
    other["items"][0]["text"] = json!("Map");
    let ops = json!({"ops": [op("ppt_manage_slides", moved), op("ppt_add_shape", other)]});
    assert!(told(&call(&s, "batch", ops)).is_empty());
    // a slide made: every shape of it
    let copy = json!({"doc": "d1", "action": "duplicate", "slide": "s:257"});
    assert_eq!(told(&call(&s, "ppt_manage_slides", copy.clone())), ["stakeholder"]);
    let ops = json!({"ops": [op("ppt_manage_slides", copy)]});
    assert_eq!(told(&call(&s, "batch", ops)), ["stakeholder"]);
}
