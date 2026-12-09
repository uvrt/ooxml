//! Shapes of one slide as the store keys them (phase 4 CF-D2): a writer's step on one shape is
//! taken back from under another writer's step on another shape of the same slide, and a step
//! that read the whole slide after it still holds it (entangled).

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
    // a new shape reads the whole slide (the ids in use): it is not read by shape
    let shape = json!({"doc": d, "slide": "s:256", "items": [{"preset": "textbox", "text": "b", "box": {"x": 10, "y": 10, "w": 100, "h": 40}}]});
    let second = call_as(&s, "ppt_add_shape", shape, &b);
    assert_eq!(second["ok"], json!(true), "{second}");
    let undone = call_as(&s, "undo", json!({"doc": d}), &a);
    assert_eq!(undone["ok"], json!(false), "{undone}");
}
