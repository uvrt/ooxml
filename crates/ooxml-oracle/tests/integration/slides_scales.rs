//! `style_by_value` and `check`'s scale on a deck through a host, against pptx-agent 0.1.27
//! (`scales-0.1.json`, recorded from the frozen reference by ph4-t7d/ref/ref_scales.py on a
//! made-up deck, the dataset `d:scores` kept by the application): each case's replies and the
//! parts its steps changed -- every kind of target, ranges, exact values and texts, labels,
//! the scope, a batch, undo and the refusals.
//!
//! A paragraph that is not there is refused with those that are, counted from p0 (round 74), where
//! 0.1 said how many. One case departs on purpose (`deck-scale-cell-of-no-table-2026-12-09`): a cell of a shape
//! that is no table is skipped as not a table, where 0.1 failed with an internal error.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::datasets::DatasetEntry;
use ooxml_session::DocId;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::{json, Map, Value};
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
const REFERENCE: &str = include_str!("../data/scales-0.1.json");

fn host() -> ooxml_host::HostSession {
    let s = session(DECK);
    let text = |t: &str| Cell::Text(t.to_owned());
    let rows = vec![
        vec![text("Alpha"), Cell::Float(3.5), text("fine")],
        vec![text("Beta"), Cell::Int("4".into()), text("ok")],
        vec![text("Gamma"), Cell::Float(1.25), text("late")],
        vec![text("Delta"), text("n/a"), text("")],
    ];
    let columns = vec!["check".into(), "rating".into(), "note".into()];
    let scores = Dataset::new(columns, rows).unwrap().with_keys(1).unwrap();
    s.keep_datasets(vec![DatasetEntry::new("scores", Arc::new(scores), None)])
        .unwrap();
    s
}

/// `bytes` with each id stamp spelled `pa:`, as the reference's are (0.1 wrote `nsN:`).
fn stamped(bytes: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    let mut out = text.to_owned();
    for n in 0..10 {
        out = out.replace(
            &format!("<ns{n}:id xmlns:ns{n}=\"https://github.com/uvrt/pptx-agent/2026/ids\""),
            "<pa:id xmlns:pa=\"https://github.com/uvrt/pptx-agent/2026/ids\"",
        );
    }
    out.into_bytes()
}

/// Each part of the deck's package now, but its properties, its id stamps spelled `pa:`.
fn parts(s: &ooxml_host::HostSession) -> Map<String, Value> {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    let package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    package
        .part_names()
        .into_iter()
        .filter(|n| !n.starts_with("docProps/"))
        .map(|n| {
            let bytes = stamped(&package.read(&n).unwrap().unwrap());
            let hex: String = ooxml_base::sha256::sha256(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            (n, json!({"sha256": hex, "len": bytes.len()}))
        })
        .collect()
}

#[test]
fn values_are_styled_and_checked_by_a_scale_as_0_1_does() {
    let said = "256.2 has 1 paragraphs; no p9";
    assert!(REFERENCE.contains(said));
    let now = "256.2 has 1 paragraph, p0; no p9 (paragraphs count from p0)";
    let cases: Vec<Value> = serde_json::from_str(&REFERENCE.replace(said, now)).unwrap();
    assert_eq!(cases.len(), 40);
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        let s = host();
        let start = parts(&s);
        for (index, (step, want)) in case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["replies"].as_array().unwrap())
            .enumerate()
        {
            let at = format!("{name} step {index}");
            let mut arguments = step["arguments"].clone();
            if step["tool"] == "batch" {
                // (0.1 answered every batch whole)
                arguments["detail"] = json!("full");
            }
            let reply = call(&s, step["tool"].as_str().unwrap(), arguments);
            if name.contains("0.1 fails") {
                let skipped = &reply["data"]["targets"][0]["skipped"];
                assert_eq!(
                    skipped, "256.2 is not a table: a cell is <table>/cell1,2",
                    "{at}: {reply:#}"
                );
                continue;
            }
            assert_eq!(reply["ok"], want["ok"], "{at}: {reply:#}");
            let keys = ["error", "summary", "changed", "warnings", "data", "doc", "version"];
            for key in keys {
                let (mine, theirs) = (&reply[key], &want[key]);
                if key == "error" && !theirs.is_null() {
                    for field in ["code", "message", "field"] {
                        assert_eq!(mine[field], theirs[field], "{at}: error {field}: {reply:#}");
                    }
                    continue;
                }
                assert_eq!(mine, theirs, "{at}: {key}");
            }
        }
        let now = parts(&s);
        let changed: Vec<&String> = now.keys().filter(|n| start.get(*n) != now.get(*n)).collect();
        let wanted = case["parts"].as_object().unwrap();
        let listed: Vec<&String> = wanted
            .keys()
            .filter(|k| !matches!(k.as_str(), "added" | "removed"))
            .collect();
        assert_eq!(changed, listed, "{name}: parts changed");
        for part in listed {
            if part.ends_with(".xml") && part != "[Content_Types].xml" {
                assert_eq!(now[part], wanted[part], "{name}: {part}");
            }
        }
    }
}

/// A value beside other text in its shape (`Alpha`, then its rating) is read as its own text;
/// a label would replace the rest, and two values of one shape have no one step.
#[test]
fn a_value_that_is_part_of_a_text_is_styled_by_its_own() {
    let s = host();
    let item = |target: &str, text: &str| json!({"target": target, "text": text});
    let text = "{{d:scores/Alpha/check}}\n{{d:scores/Alpha/rating}} of 5";
    let written = call(
        &s,
        "ppt_set_text",
        json!({"doc": "d1", "items": [item("256.2", text), item("256.3", "{{d:scores/Beta/rating}}")]}),
    );
    assert_eq!(written["ok"], json!(true), "{written:#}");
    let scale = |targets: Value| {
        json!({"targets": targets, "steps": [{"fill": "F8696B", "min": 0, "label": "Low"},
            {"fill": "63BE7B", "min": 3, "label": "High"}]})
    };
    let run = |tool: &str, scale: Value| {
        let reply = call(&s, tool, json!({"doc": "d1", "scale": scale}));
        assert_eq!(reply["ok"], json!(true), "{reply:#}");
        reply
    };
    let rating = json!(["{{d:scores/*/rating}}"]);
    let mut labels = scale(rating.clone());
    labels["show"] = json!("label");
    labels["targets"] = json!(["{{d:scores/Alpha/rating}}"]);
    let why = |reply: &Value| reply["data"]["targets"][0]["skipped"].as_str().unwrap().to_owned();
    let skipped = why(&run("style_by_value", labels));
    assert!(skipped.contains("a label would replace all of its text"), "{skipped}");
    let both = json!(["{{d:scores/Alpha/rating}}", "{{d:scores/Alpha/check}}"]);
    let two = run("style_by_value", scale(both));
    assert!(why(&two).contains("256.2 holds 2 values the targets name"), "{two:#}");
    assert_eq!(two["changed"], json!([]));
    let styled = run("style_by_value", scale(rating.clone()));
    assert_eq!(
        (
            &styled["data"]["targets"][0]["value"],
            &styled["data"]["targets"][0]["step"]
        ),
        (&json!("3.5"), &json!(2))
    );
    assert_eq!(
        styled["changed"],
        json!(["256.2", "256.3", "257.2/cell3,1"]),
        "{styled:#}"
    );
    let checked = run("check", scale(rating));
    assert_eq!(checked["data"]["scale"]["right"], json!(3), "{checked:#}");
}
