#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{merged, numbers, renumber, slide_number, Kept};
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, ShapeId, Sheet};
use ooxml_tools::{ErrorCode, Refusal};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);
const PRES: &str = "ppt/presentation.xml";

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap()
}

/// The deck with `p:presentation@firstSlideNum` set to `first`.
fn first_at(first: &str) -> Deck {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let text = String::from_utf8(package.read(PRES).unwrap().unwrap().to_vec()).unwrap();
    let text = text.replacen(
        "<p:presentation ",
        &format!("<p:presentation firstSlideNum=\"{first}\" "),
        1,
    );
    Deck::read(package.with_bytes(PRES, Arc::from(text.into_bytes()))).unwrap()
}

#[test]
fn a_reference_writes_the_number_the_slide_number_field_shows() {
    let deck = deck();
    let (text, fields) = slide_number(&deck, "s:258").unwrap();
    assert_eq!(text, "3");
    assert_eq!(Value::Object(fields), json!({"slide": 258}));
    // leading zeros name the same slide, as Python's int() reads them
    assert_eq!(slide_number(&deck, "s:0258").unwrap().0, "3");
    // firstSlideNum moves every number; one that is not a whole number counts from 1
    assert_eq!(slide_number(&first_at("5"), "s:259").unwrap().0, "8");
    assert_eq!(slide_number(&first_at("0"), "s:256").unwrap().0, "0");
    assert_eq!(slide_number(&first_at("x"), "s:256").unwrap().0, "1");
}

#[test]
fn a_number_a_shape_or_a_missing_slide_is_refused_with_the_slides() {
    let deck = deck();
    let slides = [json!("s:256"), json!("s:257"), json!("s:258"), json!("s:259")];
    let error = slide_number(&deck, "3").unwrap_err();
    assert_eq!(error.code(), ErrorCode::Refusal(Refusal::InvalidArguments));
    assert_eq!(
        error.message(),
        "{{slide:3}}: a slide reference names the slide, not its number (that is what it writes); slide 3 is \
         s:258: write {{slide:s:258}}"
    );
    assert_eq!(error.way_out().unwrap().valid_options(), slides);
    let error = slide_number(&deck, "257.2").unwrap_err();
    assert_eq!(
        error.message(),
        "{{slide:257.2}}: 257.2 is a shape; a slide reference names a slide: {{slide:s:257}}"
    );
    let error = slide_number(&deck, "9").unwrap_err();
    assert_eq!(
        error.message(),
        "{{slide:9}} names no slide: write {{slide:s:<id>}} or a $ref to a slide"
    );
    let error = slide_number(&deck, "s:999").unwrap_err();
    assert_eq!(error.code(), ErrorCode::Refusal(Refusal::NotFound));
    assert_eq!(error.message(), "{{slide:s:999}}: the deck has no slide s:999");
    assert_eq!(error.way_out().unwrap().valid_options(), slides);
}

/// A text keeping `facts` on 256.2.
fn kept(text: &str, facts: Value) -> Kept {
    Kept {
        part: "ppt/slides/slide1.xml".into(),
        shape: ShapeId {
            sheet: Sheet::Slide(256),
            local: "2".into(),
        },
        cell: None,
        text: text.into(),
        facts: facts.as_array().unwrap().clone(),
    }
}

fn fact(slide: u32, text: &str, at: usize) -> Value {
    json!({"source": format!("slide:s:{slide}"), "slide": slide, "text": text, "p": 0, "at": at})
}

#[test]
fn a_longer_number_moves_the_facts_after_it() {
    let now: BTreeMap<u32, i64> = [(265, 10), (264, 9)].into();
    let text = kept(
        "Part 9 and 8 (d)",
        json!([fact(265, "9", 5), fact(264, "8", 11),
               {"source": "d:x/y", "text": "d", "p": 0, "at": 14}]),
    );
    let done = renumber(&text, &now).unwrap();
    assert_eq!(done.text, "Part 10 and 9 (d)");
    assert_eq!(
        Value::from(done.facts),
        json!([fact(265, "10", 5), fact(264, "9", 12),
               {"source": "d:x/y", "text": "d", "p": 0, "at": 15}])
    );
    assert_eq!(
        Value::from(done.changes),
        json!([{"shape": "256.2", "slide": "s:265", "text": "10", "was": "9"},
               {"shape": "256.2", "slide": "s:264", "text": "9", "was": "8"}])
    );
}

#[test]
fn a_gone_slide_keeps_its_last_number_and_is_marked_once() {
    let now: BTreeMap<u32, i64> = [(256, 1)].into();
    let text = kept("Appendix: 3", json!([fact(258, "3", 10)]));
    let done = renumber(&text, &now).unwrap();
    assert_eq!(done.text, "Appendix: 3");
    let mut gone = fact(258, "3", 10);
    gone["gone"] = json!(true);
    assert_eq!(Value::from(done.facts.clone()), json!([gone.clone()]));
    assert_eq!(
        Value::from(done.changes),
        json!([{"shape": "256.2", "slide": "s:258", "text": "3", "gone": true}])
    );
    // marked, it is left alone
    assert!(renumber(&kept("Appendix: 3", json!([gone])), &now).is_none());
}

#[test]
fn numbers_already_current_or_overlapping_facts_change_nothing() {
    let deck = deck();
    let now = numbers(&deck);
    assert!(renumber(&kept("See 3", json!([fact(258, "3", 4)])), &now).is_none());
    let overlapping = kept("See 34", json!([fact(258, "34", 4), fact(259, "4", 5)]));
    assert!(renumber(&overlapping, &now).is_none());
}

#[test]
fn a_calls_edits_list_their_net() {
    let change = |text: &str, was: &str| json!({"shape": "256.2", "slide": "s:258", "text": text, "was": was});
    let other = json!({"shape": "260.2", "slide": "s:259", "text": "4", "was": "3"});
    // moved later, then back: nothing to list; a second edit's own shape kept
    assert_eq!(
        merged(vec![change("4", "3")], vec![change("3", "4"), other.clone()]),
        vec![other.clone()]
    );
    assert_eq!(
        merged(vec![change("4", "3")], vec![change("5", "4")]),
        vec![change("5", "3")]
    );
}
