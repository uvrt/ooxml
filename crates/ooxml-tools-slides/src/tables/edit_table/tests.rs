#![allow(clippy::unwrap_used)]

use super::find_label;
use crate::args::EditTable;
use crate::call::DeckCall;
use crate::recorder::Recorder;
use crate::shapes::one_stamp_prefix;
use crate::tables::edit_table;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_tools::{Outcome, ToolArgs, ToolError};
use serde_json::{json, Value};
use std::sync::Arc;

/// plan.pptx with three tables on slide 256 (`256.3` 4x3 labelled, `256.4` 4x4 with two
/// merges, `256.5` 1x1), made by pptx-agent 0.1.27 (ph4-t2/t4b1/ref/make_deck.py).
const DECK: &[u8] = include_bytes!("edit-in.pptx");
/// 0.1.27's `ppt_edit_table` structure actions on it (ph4-t2/t4b1/ref/ref_edit_table.py): each
/// case's arguments, its reply or refusal, and its target frame as written.
const REFERENCE: &str = include_str!("edit_table-0.1.json");
const SLIDE: &str = "ppt/slides/slide1.xml";

/// The cases the host answers before the tool: a `from` source it cannot find.
const HOST: [&str; 2] = ["from_other_action", "from_and_cells"];

/// `arguments` run through the handler: the reply (or refusal) and the target frame written.
fn run(arguments: &Value) -> (Result<Value, ToolError>, Option<String>) {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package);
    let given = arguments.as_object().unwrap().clone();
    let limits = ooxml_tools::Limits::default();
    let call = DeckCall {
        deck: &deck,
        doc: "d1",
        tool: "ppt_edit_table",
        arguments: &given,
        baseline: &[],
        language: "en-US",
        limits: &limits,
        date: "2026-01-05T09:00:00Z",
        editor: Some(&recorder),
        batch: false,
        written: &[],
        blobs: None,
        pictures: ooxml_tools_pictures::PictureInputs {
            assets: None,
            kept: None,
            fonts: None,
        },
    };
    let reply = EditTable::accept(arguments.clone(), Some("pptx")).and_then(|(args, _)| {
        let result = edit_table(&args, &call);
        match result.outcome {
            Outcome::Done(done) => Ok(json!({
                "summary": done.summary,
                "changed": done.changed,
                "data": done.data,
                "warnings": result.warnings,
            })),
            Outcome::Failed(error) => Err(error),
        }
    });
    let local = arguments["target"]
        .as_str()
        .unwrap()
        .split('.')
        .nth(1)
        .unwrap_or_default();
    // the slide as the edit wrote it, else as it was (an edit that changed nothing)
    let slide = recorder
        .parts()
        .into_iter()
        .find(|(name, _)| name == SLIDE)
        .and_then(|(_, bytes)| bytes)
        .unwrap_or_else(|| deck.package().read(SLIDE).unwrap().unwrap().to_vec());
    let text = String::from_utf8(slide).unwrap();
    let frame = frame_of(&text, local).map(one_stamp_prefix);
    (reply, frame)
}

/// The graphic frame `local` of a slide's XML.
fn frame_of<'t>(slide: &'t str, local: &str) -> Option<&'t str> {
    let at = slide.find(&format!("<p:cNvPr id=\"{local}\""))?;
    let from = slide[..at].rfind("<p:graphicFrame>")?;
    let to = at + slide[at..].find("</p:graphicFrame>")? + "</p:graphicFrame>".len();
    slide.get(from..to)
}

#[test]
fn tables_are_edited_as_0_1_edits_them() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        if HOST.contains(&name) {
            continue;
        }
        let expected = &case["reply"];
        let (reply, frame) = run(&case["arguments"]);
        if expected["ok"] == json!(false) {
            let error = reply.err().unwrap_or_else(|| panic!("{name}: no refusal"));
            assert_eq!(
                error.message(),
                expected["error"]["message"].as_str().unwrap(),
                "{name}"
            );
            assert_eq!(
                error.code().as_str(),
                expected["error"]["code"].as_str().unwrap(),
                "{name}"
            );
            assert_eq!(error.field(), expected["error"]["field"].as_str(), "{name}");
            continue;
        }
        let reply = reply.unwrap_or_else(|e| panic!("{name}: {}", e.message()));
        assert_eq!(reply["summary"], expected["summary"], "{name}");
        assert_eq!(reply["changed"], expected["changed"], "{name}");
        assert_eq!(reply["data"], expected["data"], "{name}");
        if let Some(written) = case["frame"].as_str() {
            assert_eq!(frame.as_deref(), Some(one_stamp_prefix(written).as_str()), "{name}");
        }
    }
}

#[test]
fn the_actions_still_waiting_are_not_supported() {
    for action in [
        "set_widths",
        "set_heights",
        "fit_rows",
        "format_cells",
        "set_style",
        "set_flags",
    ] {
        let (reply, _) = run(&json!({"doc": "d1", "target": "256.3", "action": action}));
        let error = reply.unwrap_err();
        assert!(error.details().contains_key("not_supported"), "{action}");
    }
    let (reply, _) = run(&json!({"doc": "d1", "target": "256.3", "action": "set_cells",
                                 "cells": [{"row": 0, "col": 0, "text": "{{slide:s:256}}"}]}));
    assert!(reply.unwrap_err().details().contains_key("not_supported"));
}

#[test]
fn a_refusal_carries_the_way_out() {
    let (reply, _) = run(&json!({"doc": "d1", "target": "256.3", "action": "delete_row", "index": 9}));
    let error = reply.unwrap_err();
    assert_eq!(
        error.way_out().unwrap().valid_options(),
        [json!({"rows": 4, "columns": 3})]
    );
    let (reply, _) = run(&json!({"doc": "d1", "target": "256.4", "action": "merge",
                                 "span": {"row": 2, "col": 2, "to_row": 3, "to_col": 3}}));
    let options = reply.unwrap_err().way_out().unwrap().valid_options().to_vec();
    assert!(options.contains(&json!({"row": 1, "col": 1, "to_row": 2, "to_col": 2})));
    let (reply, _) = run(&json!({"doc": "d1", "target": "256.3", "action": "set_cells",
                                 "cells": [{"row_label": "Profit", "col": 1, "text": "1"}]}));
    let names: Vec<Value> = ["Item", "Revenue", "Ｃｏｓｔ", "Margin"].map(Value::from).to_vec();
    assert_eq!(reply.unwrap_err().way_out().unwrap().valid_options(), names.as_slice());
}

#[test]
fn labels_match_strictly_then_loosely() {
    let texts: Vec<String> = ["Item", "Revenue\n", "Ｃｏｓｔ", "Straße", "", "dup", "Dup"]
        .map(String::from)
        .to_vec();
    assert_eq!(find_label("revenue", &texts, "row", "t").ok(), Some(1));
    assert_eq!(find_label("  Revenue ", &texts, "row", "t").ok(), Some(1));
    assert_eq!(find_label("cost", &texts, "row", "t").ok(), Some(2));
    assert_eq!(find_label("STRASSE", &texts, "row", "t").ok(), Some(3));
    // exact first: one exact hit wins over loose ones
    assert_eq!(find_label("dup", &texts, "row", "t").ok(), Some(5));
    let texts: Vec<String> = ["dup", "DUP"].map(String::from).to_vec();
    let error = find_label("Dup", &texts, "row", "t").unwrap_err();
    assert_eq!(
        error.message(),
        "t: 'Dup' names 2 rows (0, 1); give the position instead, or make the labels unique"
    );
}
