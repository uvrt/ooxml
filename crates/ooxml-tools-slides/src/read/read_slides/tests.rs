#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_tools::ToolArgs;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// The reply of `ppt_read_slides` with `arguments` on the fixture, as JSON.
fn read(arguments: Value) -> Value {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let map = arguments.as_object().unwrap().clone();
    let limits = ooxml_tools::Limits::default();
    let call = DeckCall {
        deck: &deck,
        doc: "d1",
        tool: "ppt_read_slides",
        arguments: &map,
        baseline: &[],
        language: "en-US",
        limits: &limits,
    };
    let (args, _) = ReadSlides::accept(arguments, Some("pptx")).unwrap();
    match read_slides(&args, &call, &Never) {
        Ok(done) => json!({"summary": done.summary, "data": done.data}),
        Err(error) => error.to_json(),
    }
}

/// The refusals pptx-agent 0.1.27 gives (its frozen `test_tools` stream).
#[test]
fn slides_the_deck_does_not_have_are_refused_as_0_1_refuses_them() {
    let cases = [
        (json!([9]), "not_found", "no slide 9 (the deck has 1)"),
        (
            json!([256]),
            "not_found",
            "no slide 256 (the deck has 1); slide id 256 is slide 1: write 's:256' or 1",
        ),
        (json!(["s:2"]), "not_found", "no slide 's:2'"),
        (
            json!(["slide two"]),
            "invalid_arguments",
            "slides[0] is 'slide two': give a slide number from 1 or a slide's id, s:<id>",
        ),
        (
            json!([1, "slide two"]),
            "invalid_arguments",
            "slides[0] is 'slide two': give a slide number from 1 or a slide's id, s:<id>",
        ),
        (
            json!([1, "L99"]),
            "not_found",
            "no layout or master 'L99'; the deck has M0, L1",
        ),
    ];
    for (slides, code, message) in cases {
        let reply = read(json!({"doc": "d1", "detail": "compact", "slides": slides}));
        assert_eq!(reply["code"], code, "{reply}");
        assert_eq!(reply["message"], message, "{reply}");
    }
}

#[test]
fn outline_reads_slides_only_and_the_forms_not_served_are_refused() {
    let reply = read(json!({"doc": "d1", "detail": "outline", "slides": [1, "L1"]}));
    assert_eq!(reply["code"], "refused");
    assert_eq!(reply["field"], "detail");
    let svg = read(json!({"doc": "d1", "detail": "svg"}));
    assert_eq!(svg["details"]["not_supported"], "ppt_read_slides svg on a deck");
    let outline = read(json!({"doc": "d1", "detail": "outline", "slides": ["s:256", 1]}));
    assert_eq!(outline["summary"], "Outline of slide(s) 1");
    assert!(outline["data"]
        .as_str()
        .unwrap()
        .starts_with("<!-- s:256 layout: Authoring Contract Layout -->\n#\n"));
}
