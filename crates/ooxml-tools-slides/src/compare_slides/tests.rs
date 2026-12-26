#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

//! `ppt_compare_slides` against pptx-agent 0.1.27 (ph4-t7b/ref/ref_compare.py: 0.1's own
//! compare tests and made-up extras, each comparison with the deck it was made on): the
//! comparison as `to_json()` gives it, the refusals and the paging.

use super::{compare_slides, comparison};
use crate::args::CompareSlides;
use crate::call::{DeckCall, DeckOthers};
use ooxml_base::Cancel;
use ooxml_opc::{Limits, Package};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::ToolArgs;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const REFERENCE: &str = include_str!("compare-0.1.json");

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn deck(name: &str) -> Deck {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/compare_slides")
        .join(format!("{name}.pptx"));
    let bytes: Arc<[u8]> = Arc::from(std::fs::read(&path).unwrap());
    Deck::read(Package::open(bytes, &Limits::default()).unwrap()).unwrap()
}

fn entry(deck: &Deck, id: u64) -> &SlideEntry {
    deck.slides().iter().find(|s| u64::from(s.id) == id).unwrap()
}

#[test]
fn every_comparison_is_0_1_s() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    let mut wrong = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let at = format!("{index} {}", case["test"]);
        let here = deck(case["deck"].as_str().unwrap());
        let targets: Vec<&SlideEntry> = case["slides"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| entry(&here, id.as_u64().unwrap()))
            .collect();
        let other = case["reference"]["deck"].as_str().map(deck);
        let reference = case["reference"]["slide"].as_u64().map(|id| {
            let from = other.as_ref().unwrap_or(&here);
            (from, entry(from, id), "")
        });
        let none = serde_json::Map::new();
        let measuring = DeckCall::bare(&here, "ppt_compare_slides", &none).measuring();
        let found = comparison(&here, &targets, reference, case["within"].as_f64().unwrap(), measuring)
            .unwrap()
            .to_json();
        let want = &shown_targets(case["data"].clone());
        if found != *want {
            let mut paths = Vec::new();
            differences("", &found, want, &mut paths);
            wrong.push(format!("{at}: {}", paths.join("; ")));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

/// 0.1's comparison with its `ppt_set_shape` fixes naming their shape in `targets`, the one the
/// definition shows (decision `shape-effects-2026-12-24`).
fn shown_targets(mut comparison: Value) -> Value {
    let list = |of: &mut Value, key: &str| {
        let found = of.get_mut(key).and_then(Value::as_array_mut);
        found.map(std::mem::take).unwrap_or_default()
    };
    let mut shapes = list(&mut comparison, "shapes");
    for fix in shapes
        .iter_mut()
        .filter_map(|shape| shape.get_mut("differ")?.as_array_mut())
        .flatten()
        .filter_map(|differ| differ.get_mut("fix"))
        .filter(|fix| fix["tool"] == "ppt_set_shape")
    {
        for item in fix["items"].as_array_mut().unwrap() {
            let item = item.as_object_mut().unwrap();
            let target = item.remove("target").unwrap();
            item.insert("targets".into(), json!([target]));
        }
    }
    comparison["shapes"] = Value::Array(shapes);
    comparison
}

/// Where `got` and `want` differ, as paths with both values (the first few).
fn differences(at: &str, got: &Value, want: &Value, out: &mut Vec<String>) {
    match (got, want) {
        (Value::Object(g), Value::Object(w)) => {
            for key in g.keys().chain(w.keys().filter(|k| !g.contains_key(*k))) {
                let none = Value::Null;
                differences(
                    &format!("{at}.{key}"),
                    g.get(key).unwrap_or(&none),
                    w.get(key).unwrap_or(&none),
                    out,
                );
            }
        }
        (Value::Array(g), Value::Array(w)) if g.len() == w.len() => {
            for (index, (g, w)) in g.iter().zip(w).enumerate() {
                differences(&format!("{at}[{index}]"), g, w, out);
            }
        }
        _ if got != want && out.len() < 4 => out.push(format!("{at}: got {got} want {want}")),
        _ => {}
    }
}

fn call(
    arguments: &Value,
    others: &[(String, Deck)],
    deck: &Deck,
) -> Result<ooxml_tools::Done, ooxml_tools::ToolError> {
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        others: DeckOthers::new(others),
        ..DeckCall::bare(deck, "ppt_compare_slides", &given)
    };
    let (args, _) = CompareSlides::accept(arguments.clone(), Some("pptx")).unwrap();
    compare_slides(&args, &call, &Never)
}

/// The first case of 0.1's `test` whose comparison was made against a reference.
fn case_of(test: &str) -> Value {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    cases.into_iter().find(|c| c["test"].as_str() == Some(test)).unwrap()
}

#[test]
fn a_reference_in_another_deck_is_written_with_its_deck_and_the_reference_alone_is_refused() {
    let case = case_of("test_placeholders_against_a_reference_in_another_deck");
    let report = deck(case["deck"].as_str().unwrap());
    let samples = deck(case["reference"]["deck"].as_str().unwrap());
    let others = vec![("d2".to_owned(), samples)];
    let slides: Vec<String> = case["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| format!("s:{s}"))
        .collect();
    let done = call(
        &json!({"doc": "d1", "slides": slides, "reference": {"doc": "d2", "slide": "s:256"}}),
        &others,
        &report,
    )
    .unwrap();
    let data = done.data.unwrap().into_value();
    assert_eq!(data["reference"], "d2/s:256");
    let entry = data["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "Badge")
        .unwrap();
    assert_eq!(
        entry["reference_shape"].as_str().unwrap().split('.').next(),
        Some("d2/256")
    );
    let first = slides[0].clone();
    let alone = call(
        &json!({"doc": "d1", "slides": [first.clone()], "reference": {"slide": first}}),
        &[],
        &report,
    )
    .unwrap_err();
    assert_eq!(alone.field(), Some("slides"));
    assert!(
        alone.message().contains("is the reference and the only slide listed"),
        "{}",
        alone.message()
    );
    let closed = call(
        &json!({"doc": "d1", "slides": slides, "reference": {"doc": "d9", "slide": "s:256"}}),
        &[],
        &report,
    )
    .unwrap_err();
    assert_eq!(
        (closed.field(), closed.message()),
        (Some("reference.doc"), "d9 is not an open deck")
    );
}

#[test]
fn fifty_shapes_off_alike_are_an_entry_a_value_with_only_beside_them() {
    // (each tile 1 pt low on one slide and 2 on another; one entry a shape, on two pages, in 0.1; paging: ooxml-oracle's slides_same)
    let case = case_of("test_a_long_comparison_pages_by_shape");
    let here = deck(case["deck"].as_str().unwrap());
    let first = call(&json!({"doc": "d1", "slides": [1, 2, 3]}), &[], &here).unwrap();
    assert_eq!(first.next_cursor, None);
    let data = first.data.unwrap().into_value();
    let entries = data["shapes"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    for (entry, value) in entries.iter().zip([11, 12]) {
        assert_eq!(entry["differ"][0]["near"], json!([{"value": value}]));
        assert_eq!(entry["shapes"].as_array().unwrap().len(), 12);
        assert_eq!(entry["more"], json!(38));
        let items = entry["fix"][0]["items"].as_array().unwrap();
        let targets = items.iter().map(|i| i["targets"].as_array().unwrap().len());
        assert_eq!(targets.sum::<usize>(), 50);
    }
    assert!(data.get("only").is_some());
    assert!(
        first
            .summary
            .starts_with("Compared 3 slides: 50 shape(s) matched, 50 differ"),
        "{}",
        first.summary
    );
}

#[test]
fn a_differing_table_is_fixed_by_ppt_edit_table_calls() {
    let case = case_of("test_header_fill_size_widths_insets_and_borders_are_compared_with_fixes");
    let here = deck(case["deck"].as_str().unwrap());
    let slides: Vec<String> = case["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| format!("s:{s}"))
        .collect();
    let done = call(&json!({"doc": "d1", "slides": slides}), &[], &here).unwrap();
    let data = done.data.unwrap().into_value();
    let differ = data["shapes"][0]["differ"].as_array().unwrap();
    let header = differ.iter().find(|d| d["property"] == "header_h").unwrap();
    assert_eq!(header["fix"]["tool"], "ppt_edit_table");
    assert_eq!(header["fix"]["calls"][0]["action"], "set_heights");
    let borders = differ.iter().find(|d| d["property"] == "borders").unwrap();
    assert!(borders.get("fix").is_none(), "{borders}");
}
