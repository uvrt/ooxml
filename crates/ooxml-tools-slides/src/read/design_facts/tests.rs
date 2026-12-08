#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_tools::ToolArgs;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/real-financial-report.pptx");

/// pptx-agent 0.1.27's reply on the deck's first slide (lane ph4-t1's corpus dump).
const REFERENCE: &str = include_str!("real-financial-report.json");

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn facts(arguments: Value) -> Value {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let map = arguments.as_object().unwrap().clone();
    let limits = ooxml_tools::Limits::default();
    let call = DeckCall {
        deck: &deck,
        doc: "d1",
        tool: "ppt_design_facts",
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
    let (args, _) = DesignFacts::accept(arguments, Some("pptx")).unwrap();
    match design_facts(&args, &call, &Never) {
        Ok(done) => json!({"summary": done.summary, "data": done.data}),
        Err(error) => error.to_json(),
    }
}

#[test]
fn a_slides_facts_are_0_1s() {
    let reference: Value = serde_json::from_str(REFERENCE).unwrap();
    assert_eq!(facts(json!({"doc": "d1", "slide": "s:256"})), reference);
}

#[test]
fn a_kind_asked_for_alone_is_the_only_one_reported() {
    let reply = facts(json!({"doc": "d1", "slide": "256", "include": ["vocabulary"]}));
    let data = reply["data"].as_object().unwrap();
    let keys: Vec<&str> = data.keys().map(String::as_str).collect();
    assert_eq!(keys, ["slide", "area", "vocabulary"]);
    assert_eq!(reply["summary"], "Design facts of s:256");
}

#[test]
fn a_region_keeps_the_shapes_centred_in_it_and_bounds_the_empty_regions() {
    let reply = facts(json!({"doc": "d1", "slide": "s:256", "region": {"x": 0, "y": 0, "w": 100, "h": 100}}));
    assert_eq!(
        reply["data"]["area"],
        json!({"x": 0.0, "y": 0.0, "w": 100.0, "h": 100.0})
    );
    let reference: Value = serde_json::from_str(REFERENCE).unwrap();
    assert_ne!(reply["data"]["vocabulary"], reference["data"]["vocabulary"]);
}

#[test]
fn a_slide_the_deck_does_not_have_is_refused_as_0_1_refuses_it() {
    let reply = facts(json!({"doc": "d1", "slide": "1"}));
    assert_eq!(reply["code"], "not_found");
    assert_eq!(
        reply["message"],
        "no slide id 1 (a bare number here is an id, s:1); slide 1 is s:256: write 's:256'"
    );
    assert_eq!(reply["field"], "slide");
    let reply = facts(json!({"doc": "d1", "slide": "s:9"}));
    assert_eq!(reply["message"], "no slide 's:9'");
}
