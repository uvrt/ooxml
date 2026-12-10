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
    // a new shape fitted to its text reads the whole slide: it is not read by shape
    let shape = json!({"doc": d, "slide": "s:256", "items": [{"preset": "textbox", "text": "b", "fit_height": true, "box": {"x": 10, "y": 10, "w": 100, "h": 40}}]});
    let second = call_as(&s, "ppt_add_shape", shape, &b);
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
