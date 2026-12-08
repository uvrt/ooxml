#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::ToolArgs;
use serde_json::json;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn find(arguments: Value) -> Value {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let map = arguments.as_object().unwrap().clone();
    let limits = ooxml_tools::Limits::default();
    let call = DeckCall {
        deck: &deck,
        doc: "d1",
        tool: "find_text",
        arguments: &map,
        baseline: &[],
        language: "en-US",
        limits: &limits,
        date: "2026-01-05T09:00:00Z",
        editor: None,
        batch: false,
        written: &[],
        blobs: None,
        pictures: ooxml_tools_pictures::PictureInputs::default(),
        sources: crate::call::DeckSources::NONE,
        checking: crate::call::DeckChecking::NONE,
        opened: None,
        others: crate::call::DeckOthers::NONE,
    };
    let (args, _) = FindText::accept(arguments, Some("pptx")).unwrap();
    match find_text(&args, &call, &Never) {
        Ok(done) => json!({"summary": done.summary, "data": done.data, "total": done.total}),
        Err(error) => error.to_json(),
    }
}

/// The fixture's layout and master text is found with `stories`, as 0.1.27 finds it.
#[test]
fn text_is_found_on_the_slides_and_with_stories_on_layouts_and_masters() {
    let none = find(json!({"doc": "d1", "text": "CONTRACT"}));
    assert_eq!(none["summary"], "0 match(es) for 'CONTRACT'");
    let all = find(json!({"doc": "d1", "text": "CONTRACT", "stories": "all"}));
    assert_eq!(
        all["data"],
        json!([
            {"address": "M0.1", "kind": "text", "on": "M0", "context": "MASTER CONTRACT"},
            {"address": "L1.1", "kind": "text", "on": "L1", "context": "LAYOUT CONTRACT"}
        ])
    );
    let narrowed = find(json!({"doc": "d1", "text": "x", "stories": "layouts", "slides": [1]}));
    assert_eq!(
        narrowed["message"],
        "slides narrows the slides; stories=layouts searches no slides"
    );
    let range = find(json!({"doc": "d1", "text": "x", "range": "p:1"}));
    assert_eq!(range["message"], "range is for documents; a deck takes slides");
    assert_eq!(range["valid_options"], json!(["slides"]));
}

#[test]
fn the_context_is_cut_with_an_ellipsis_and_a_line_break_shown() {
    let text: Vec<char> = format!("{}needle\u{b}{}", "a".repeat(50), "b".repeat(50))
        .chars()
        .collect();
    assert_eq!(
        context(&text, 50, 56),
        format!("…{}needle↵{}…", "a".repeat(40), "b".repeat(39))
    );
    assert_eq!(literal_matches(&['a', 'a', 'a'], &['a', 'a']), [(0, 2)]);
    assert!(literal_matches(&['a'], &[]).is_empty());
}
