#![allow(clippy::unwrap_used)]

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
/// 0.1.27's sizing, format, style and flag actions on it (ph4-t2/t4b1/ref/ref_edit_table2.py):
/// each case's steps before it, its arguments, its reply or refusal, and its frame as written.
const REFERENCE_LOOK: &str = include_str!("edit_table2-0.1.json");
const SLIDE: &str = "ppt/slides/slide1.xml";

/// The cases the host answers before the tool: a `from` source it cannot find.
const HOST: [&str; 2] = ["from_other_action", "from_and_cells"];

/// `arguments` run through the handler: the reply (or refusal) and the target frame written.
fn run(arguments: &Value) -> (Result<Value, ToolError>, Option<String>) {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    run_on(&package, arguments).0
}

/// `arguments` run through the handler on `package`: the reply (or refusal), the target
/// frame written, and the package as the edit left it.
fn run_on(package: &Package, arguments: &Value) -> ((Result<Value, ToolError>, Option<String>), Package) {
    let package = package.clone();
    let deck = Deck::read(package.clone()).unwrap();
    let recorder = Recorder::new(package.clone());
    let given = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        editor: Some(&recorder),
        ..DeckCall::bare(&deck, "ppt_edit_table", &given)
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
    let mut after = package;
    for (name, bytes) in recorder.parts() {
        if let Some(bytes) = bytes {
            after = after.with_bytes(&name, Arc::from(bytes));
        }
    }
    ((reply, frame), after)
}

/// The graphic frame `local` of a slide's XML.
fn frame_of<'t>(slide: &'t str, local: &str) -> Option<&'t str> {
    let at = slide.find(&format!("<p:cNvPr id=\"{local}\""))?;
    let from = slide[..at].rfind("<p:graphicFrame>")?;
    let to = at + slide[at..].find("</p:graphicFrame>")? + "</p:graphicFrame>".len();
    slide.get(from..to)
}

/// 0.1's frame of the case `name`, as tall as its rows are where a cell over two of them needs
/// more than they give (decision table-row-spans-2026-12-26).
fn as_tall(name: &str, written: &str) -> String {
    let written = one_stamp_prefix(written);
    match name {
        "insert_in_merge" => written.replace("cy=\"2103120\"", "cy=\"2194560\""),
        "insert_at_merge_top" => written.replace("cy=\"2103120\"", "cy=\"2560320\""),
        "heights_merged" => written.replace("cy=\"1737360\"", "cy=\"2194560\""),
        "format_border_side" | "format_both" => as_drawn(&written),
        _ => written,
    }
}

/// 0.1's frame with its lines as PowerPoint draws them (decision table-lines-written-2026-12-29):
/// one of width 0 no line, one without a colour the text's, and none on the covered cell.
fn as_drawn(written: &str) -> String {
    let text = r#"<a:solidFill><a:schemeClr val="tx1"/></a:solidFill>"#;
    let mut out = written.to_owned();
    for tag in ["lnL", "lnR", "lnT", "lnB"] {
        let none = format!("<a:{tag}><a:noFill/></a:{tag}>");
        out = out.replace(&format!(r#"<a:{tag} w="0">{text}</a:{tag}>"#), &none);
        for width in [12_700, 25_400] {
            let line = format!(r#"<a:{tag} w="{width}">{text}</a:{tag}>"#);
            out = out.replace(&format!(r#"<a:{tag} w="{width}"/>"#), &line);
        }
    }
    let Some(covered) = out.find("<a:tc hMerge=") else {
        return out;
    };
    let from = covered + out[covered..].find("<a:tcPr>").unwrap();
    let to = from + out[from..].find("</a:tcPr>").unwrap() + "</a:tcPr>".len();
    out.replace_range(from..to, "<a:tcPr/>");
    out
}

/// The cases whose text makes a row taller.
const TALLER: [&str; 1] = ["cells_position"];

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
        let mut reply = reply.unwrap_or_else(|e| panic!("{name}: {}", e.message()));
        // the rows a text made taller, which 0.1 did not tell (decision text-room-2026-12-26)
        let rows = reply["data"].as_object_mut().unwrap().remove("row_changes");
        assert_eq!(rows.is_some(), TALLER.contains(&name), "{name}: {rows:?}");
        assert_eq!(reply["summary"], expected["summary"], "{name}");
        assert_eq!(reply["changed"], expected["changed"], "{name}");
        assert_eq!(reply["data"], expected["data"], "{name}");
        if let Some(written) = case["frame"].as_str() {
            assert_eq!(frame.as_deref(), Some(as_tall(name, written).as_str()), "{name}");
        }
    }
}

#[test]
fn tables_are_sized_formatted_and_styled_as_0_1_does_it() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE_LOOK).unwrap();
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let mut package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
        for step in case["before"].as_array().unwrap() {
            let ((reply, _), after) = run_on(&package, step);
            reply.unwrap_or_else(|e| panic!("{name}: a step before: {}", e.message()));
            package = after;
        }
        let ((reply, frame), _) = run_on(&package, &case["arguments"]);
        let expected = &case["reply"];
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
            assert_eq!(frame.as_deref(), Some(as_tall(name, written).as_str()), "{name}");
        }
    }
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

/// The labels' finder as `ppt_edit_table` calls it.
fn find_label(label: &str, texts: &[String], what: &str, place: &str) -> Result<usize, ooxml_tools::ToolError> {
    crate::labels::find_label(label, texts, what, place, &|k| k.to_string(), "ppt_edit_table")
}
