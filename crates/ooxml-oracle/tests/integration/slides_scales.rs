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
use ooxml_host::CallAs;
use ooxml_opc::{Limits, Package};
use ooxml_session::datasets::DatasetEntry;
use ooxml_session::{DocId, DocKind};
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

/// `bytes` with each id stamp spelled `pa:`, as the reference's are (0.1 wrote `nsN:`), and without
/// the scale a shape or table keeps (decision scale-kept-on-shape-2027-01-02), which 0.1 wrote nowhere.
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
    const KEPT: &str = r#"<a:ext uri="urn:uvrt:pptx-agent:scales:v1">"#;
    while let Some((before, rest)) = out.split_once(KEPT) {
        let (_, after) = rest.split_once("</a:ext>").unwrap();
        out = format!("{before}{after}");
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

/// A scale of two steps on `targets`.
fn two_steps(name: &str, targets: Value) -> Value {
    json!({"doc": "d1", "scale": {"name": name, "targets": targets,
        "steps": [{"fill": "F8696B", "min": 0}, {"fill": "63BE7B", "min": 3}]}})
}

fn ok(s: &ooxml_host::HostSession, tool: &str, arguments: Value) -> Value {
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{tool}: {reply:#}");
    reply
}

/// What `check` tells of the template of `doc`.
fn template(s: &ooxml_host::HostSession, doc: &str) -> Value {
    ok(s, "check", json!({"doc": doc, "include": ["template"]}))["data"]["template"].clone()
}

/// How often the saved deck says `what` on its slides.
fn said(s: &ooxml_host::HostSession, what: &str) -> usize {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    let package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    let slides = package
        .part_names()
        .into_iter()
        .filter(|name| name.starts_with("ppt/slides/slide"));
    let times = slides.map(|name| {
        String::from_utf8_lossy(&package.read(&name).unwrap().unwrap())
            .matches(what)
            .count()
    });
    times.sum()
}

const KEPT: &str = "<uvs:scale ";

/// The colours of a scale are told as its own, in the session, saved and opened again, on a slide
/// duplicated and in another deck; a value changed since is told with the scale; undo takes the record
/// back.
#[test]
fn check_tells_a_scales_colours_from_a_fill_by_hand() {
    let s = host();
    let item = |target: &str, text: &str| json!({"target": target, "text": text});
    let tile = item("256.2", "{{d:scores/Alpha/check}}\n{{d:scores/Alpha/rating}} of 5");
    ok(&s, "ppt_set_text", json!({"doc": "d1", "items": [tile]}));
    let off = |found: &Value| {
        found["cells"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|cell| cell.get("scale").is_some())
            .count()
    };
    let before = template(&s, "d1");
    assert_eq!(before.get("scales"), None);

    // (the tile's rating beside its name, the other shape that has it, and a table's column)
    let targets = json!([
        "{{d:scores/Alpha/rating}}",
        "257.2/cell1,1",
        "257.2/cell2,1",
        "257.2/cell3,1"
    ]);
    ok(&s, "style_by_value", two_steps("Score", targets));
    let follows = json!([{"scale": "Score", "cells": 3, "shapes": 2, "slides": [1, 2]}]);
    let found = template(&s, "d1");
    assert_eq!((&found["scales"], off(&found)), (&follows, 0), "{found:#}");
    assert_eq!(said(&s, KEPT), 3);

    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    s.open(Arc::from(saved.data.as_slice()), DocKind::Pptx, "again.pptx")
        .unwrap();
    assert_eq!(template(&s, "d2")["scales"], follows);
    s.open(Arc::from(DECK), DocKind::Pptx, "other.pptx").unwrap();
    let import = json!({"doc": "d3", "action": "import", "source_doc": "d1", "slide": "s:257", "layout": "source"});
    ok(&s, "ppt_manage_slides", import);
    assert_eq!(template(&s, "d3")["scales"][0]["cells"], 3);
    ok(
        &s,
        "ppt_manage_slides",
        json!({"doc": "d2", "action": "duplicate", "slide": "s:257"}),
    );
    assert_eq!(template(&s, "d2")["scales"][0]["cells"], 6);

    // another value in a colour of the scale is told; a colour of its own is as before
    let low =
        json!({"doc": "d1", "target": "257.2", "action": "set_cells", "cells": [{"row": 1, "col": 1, "text": "1"}]});
    ok(&s, "ppt_edit_table", low);
    let found = template(&s, "d1");
    assert_eq!((&found["scales"][0]["cells"], off(&found)), (&json!(2), 1), "{found:#}");
    ok(&s, "undo", json!({"doc": "d1"}));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!((said(&s, KEPT), template(&s, "d1")), (0, before));
}

/// Two writers' scales on one slide, and on one table, are both kept; on two shapes, the first is taken
/// back without the second.
#[test]
fn two_writers_scales_lose_nothing_and_are_taken_back_apart() {
    let who = |name: &str| CallAs {
        context: Some(Map::from_iter([("agent".to_owned(), json!(name))])),
        ..CallAs::default()
    };
    let run = |s: &ooxml_host::HostSession, name: &str, tool: &str, arguments: Value| {
        let reply = Value::Object(s.call(tool, arguments, &who(name)).unwrap().to_json());
        assert_eq!(reply["ok"], json!(true), "{name} {tool}: {reply:#}");
    };
    for (one, other) in [("256.2", "256.6"), ("257.2/cell1,1", "257.2/cell2,1")] {
        for _ in 0..5 {
            let s = host();
            std::thread::scope(|scope| {
                for (name, scale, target) in [("ann", "Score", one), ("bob", "Risk", other)] {
                    let (s, run) = (&s, &run);
                    scope.spawn(move || run(s, name, "style_by_value", two_steps(scale, json!([target]))));
                }
            });
            assert_eq!(said(&s, KEPT), 2, "{one}");
        }
    }
    // the first taken back after the second
    let s = host();
    run(&s, "ann", "style_by_value", two_steps("Score", json!(["256.2"])));
    run(&s, "bob", "style_by_value", two_steps("Risk", json!(["256.6"])));
    run(&s, "ann", "undo", json!({"doc": "d1"}));
    let found = template(&s, "d1");
    assert_eq!(
        found["scales"],
        json!([{"scale": "Risk", "shapes": 1, "slides": [1]}]),
        "{found:#}"
    );
}

/// A fill set by hand to another step's colour is told with the scale; in a batch the scale's colours
/// are kept and told as alone.
#[test]
fn a_fill_set_by_hand_is_told_and_a_batch_keeps_the_scale() {
    let s = host();
    let style = two_steps("Score", json!(["256.2", "257.2/cell1,1", "257.2/cell2,1"]));
    let ops = json!([{"tool": "style_by_value", "arguments": style}]);
    ok(&s, "batch", json!({"ops": ops}));
    let found = template(&s, "d1");
    assert_eq!(
        found["scales"],
        json!([{"scale": "Score", "cells": 2, "shapes": 1, "slides": [1, 2]}]),
        "{found:#}"
    );
    // (4.5 is green)
    let cells = json!({"doc": "d1", "target": "257.2", "action": "format_cells",
        "rows": [1], "columns": [1], "fill": "#F8696B"});
    ok(&s, "ppt_edit_table", cells);
    let found = template(&s, "d1");
    assert_eq!(found["scales"][0]["cells"], 1, "{found:#}");
    let told = found["cells"].as_array().unwrap();
    assert!(
        told.iter()
            .any(|cell| cell["own"] == "fill #F8696B" && cell["scale"] == "Score"),
        "{found:#}"
    );
}

/// A deck coloured before shapes kept their scale: the same call again changes no colour and has them
/// keep it, one step to undo; once more is no change.
#[test]
fn an_older_decks_colours_are_known_once_the_scale_is_applied_again() {
    let s = host();
    let style = two_steps("Score", json!(["256.2", "257.2/cell1,1", "257.2/cell2,1"]));
    ok(&s, "style_by_value", style.clone());
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    let mut package = Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap();
    for part in ["ppt/slides/slide1.xml", "ppt/slides/slide2.xml"] {
        package = package.with_bytes(part, Arc::from(stamped(&package.read(part).unwrap().unwrap())));
    }
    let older = package.save().unwrap();
    s.open(Arc::from(&older[..]), DocKind::Pptx, "older.pptx").unwrap();
    assert_eq!(template(&s, "d2").get("scales"), None);
    let mut again = style;
    again["doc"] = json!("d2");
    let reply = ok(&s, "style_by_value", again.clone());
    assert_eq!(reply["changed"], json!(["256.2", "257.2"]), "{reply:#}");
    assert!(
        reply["warnings"][0].as_str().unwrap().contains("keep the scale now"),
        "{reply:#}"
    );
    assert_eq!(template(&s, "d2")["scales"][0]["cells"], 2);
    let more = ok(&s, "style_by_value", again);
    assert_eq!(
        (&more["version"], &more["changed"]),
        (&reply["version"], &json!([])),
        "{more:#}"
    );
    ok(&s, "undo", json!({"doc": "d2"}));
    assert_eq!(template(&s, "d2").get("scales"), None);
}
