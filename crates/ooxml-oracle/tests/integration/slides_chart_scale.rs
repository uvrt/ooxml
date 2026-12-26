//! A scale's targets named by `$ref` (round 80).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use serde_json::{json, Value};

const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
const RED: &str = "C62828";
const GREEN: &str = "2E7D32";

struct Deck {
    s: HostSession,
    slide: String,
}

impl Deck {
    fn new() -> Deck {
        let s = session(DECK);
        let slide = call(&s, "describe", json!({"doc": "d1"}))["data"]["slides"][0]["id"].clone();
        let slide = slide.as_str().map_or_else(|| slide.to_string(), str::to_owned);
        Deck { s, slide }
    }

    fn call(&self, tool: &str, arguments: Value) -> Value {
        call(&self.s, tool, arguments)
    }

    fn ok(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.call(tool, arguments.clone());
        assert_eq!(reply["ok"], json!(true), "{tool} {arguments}: {reply:#}");
        reply
    }
}

/// Red from 1, green from 4, on `targets`.
fn scale(targets: Value) -> Value {
    json!({"steps": [{"min": 1, "fill": RED}, {"min": 4, "fill": GREEN}], "targets": targets})
}

#[test]
fn a_shape_made_in_the_batch_is_a_target_of_a_scale() {
    let deck = Deck::new();
    let shape = json!({"doc": "d1", "slide": deck.slide, "items": [
        {"preset": "rect", "box": {"x": 40, "y": 40, "w": 80, "h": 40}, "text": "4.5", "ref": "tile"}]});
    let reply = deck.ok(
        "batch",
        json!({"ops": [
            {"tool": "ppt_add_shape", "arguments": shape},
            {"tool": "style_by_value", "arguments": {"doc": "d1", "scale": scale(json!(["$tile"]))}}
        ]}),
    );
    let said = reply.to_string();
    assert!(said.contains("\"step\":2") && !said.contains("malformed"), "{reply:#}");
    let check = json!({"doc": "d1", "scale": scale(json!(["$tile"]))});
    let checked = deck.ok("check", check).to_string();
    assert!(!checked.contains("malformed"), "{checked}");
}
