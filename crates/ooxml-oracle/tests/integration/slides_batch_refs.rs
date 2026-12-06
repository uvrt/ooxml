//! A host's batch on a deck lists the net of the slide numbers by reference its ops kept
//! current, at the batch's end, as 0.1 lists them at the outermost batch's end (Phase 4
//! T5b-2): each op's list merged in op order through the format
//! (`FormatDoc::merged_made`), a number moved back where it was left out.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session as host_with};
use serde_json::{json, Value};

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);

/// A host of decks with the deck `d1` open, its first slide reading "Results: slide 4"
/// (s:259's number, written by reference).
fn session() -> ooxml_host::HostSession {
    let s = host_with(DECK);
    let added = call(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [{"preset": "textbox",
            "box": {"x": 40, "y": 40, "w": 400, "h": 80}, "text": "Results: slide {{slide:s:259}}"}]}),
    );
    assert_eq!(added["ok"], json!(true), "{added:#}");
    s
}

fn moves(to: &[u32]) -> Value {
    let ops: Vec<Value> = to
        .iter()
        .map(|to| json!({"tool": "ppt_manage_slides", "arguments": {"doc": "d1", "action": "move", "slide": "s:259", "to": to}}))
        .collect();
    json!({"ops": ops})
}

#[test]
fn a_batch_lists_the_net_of_what_its_ops_renumbered() {
    let s = session();
    // 4 -> 2 -> 3: one entry, from the text before the first op to the text after the last
    let reply = call(&s, "batch", moves(&[2, 3]));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(
        reply["checks"]["slide_numbers"],
        json!([{"shape": "256.2", "slide": "s:259", "text": "3", "was": "4"}]),
        "{reply:#}"
    );
}

#[test]
fn a_batch_whose_ops_put_a_number_back_lists_none() {
    let s = session();
    let reply = call(&s, "batch", moves(&[2, 4]));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert!(reply["checks"].get("slide_numbers").is_none(), "{reply:#}");
}
