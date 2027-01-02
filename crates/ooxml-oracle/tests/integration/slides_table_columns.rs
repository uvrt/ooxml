//! `ppt_edit_table`'s `fit_columns` through a host, on made-up tables: every term on one line, which column
//! gives where the table is too narrow, merged cells, icons, a group, and the refusals (decision
//! table-columns-2026-12-30).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::{self, run, said};
use crate::slides_host::{call, session, session_with};
use crate::slides_table_places::grid;
use crate::slides_tiles::{ok, part, DECK};
use ooxml_fonts::testing::office_with_own_open_sans;
use ooxml_host::HostSession;
use ooxml_session_slides::SlidesFormat;
use serde_json::{json, Value};

/// On the blank slide `$s` the table `$t`, WIDTH pt wide: a header and four rows of 12 pt from 100 down.
const TABLE: &str = r#"
    ppt_add_slide {"layout": "Blank", "ref": "s"}
    ppt_add_table {"slide": "$s", "box": {"x": 40, "y": 100, "w": WIDTH, "h": 0}, "size": 12, "ref": "t",
     "data": [["Work stream name", "Level", "Responsible owner", "Term"],
      ["Renew the lamps along the northern towpath", "High", "Depot north", "0–3 months"],
      ["Count the keys", "Low", "Mara Quill", "3–6 months"],
      ["Oil the hinges of all doors before winter", "Medium", "Depot south", "6–12 months"],
      ["Ask for an earlier round of the bins", "High", "Tobin Ferrow", "0–3 months"]]}"#;

fn table(width: u32) -> HostSession {
    let s = session(DECK);
    run(&s, &TABLE.replace("WIDTH", &width.to_string()));
    s
}

/// `ppt_edit_table` with `given`: `fit_columns`, on `$t`, where that says no other.
fn edit(s: &HostSession, given: &str) -> Value {
    let mut arguments = json!({"doc": "d1", "action": "fit_columns", "target": "$t"});
    let given: Value = serde_json::from_str(given).unwrap();
    let all = arguments.as_object_mut().unwrap();
    all.extend(given.as_object().unwrap().clone());
    call(s, "ppt_edit_table", arguments)
}

fn numbers(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}

/// What each step of `edges` is, to a tenth.
fn steps(edges: &Value) -> Vec<f64> {
    let steps = numbers(edges);
    let step = |pair: &[f64]| ((pair[1] - pair[0]) * 10.0).round() / 10.0;
    steps.windows(2).map(step).collect()
}

/// `given` done, told as the table is drawn, and done again changing nothing: what it tells.
fn fitted(s: &HostSession, given: &str) -> Value {
    let told = edit(s, given);
    assert_eq!(told["ok"], json!(true), "{told:#}");
    assert_eq!(steps(&grid(s, 0)["column_x"]), numbers(&told["data"]["widths"]));
    let again = edit(s, given);
    let same = (&again["changed"], &again["version"], &again["data"]["widths"]);
    assert_eq!(same, (&json!([]), &told["version"], &told["data"]["widths"]), "{given}");
    told["data"].clone()
}

/// The rows' heights once each is as tall as its text.
fn rows(s: &HostSession) -> Vec<f64> {
    ok(
        s,
        "ppt_edit_table",
        json!({"doc": "d1", "action": "fit_rows", "target": "$t"}),
    );
    steps(&grid(s, 0)["row_y"])
}

#[test]
fn every_text_on_one_line_and_one_column_takes_the_rest() {
    let s = table(640);
    let told = fitted(&s, r#"{"rest": 0}"#);
    assert_eq!(told, json!({"widths": [383.2, 57.1, 119.0, 80.7]}));
    assert_eq!(rows(&s), [21.6; 5]);
    // without it the table gets as wide as its texts
    let told = fitted(&s, "{}");
    assert_eq!(told, json!({"widths": [246.8, 57.1, 119.0, 80.7]}));
    assert_eq!(rows(&s), [21.6; 5]);
    // some of the columns: the others stay, and so does the table's width with a rest among them
    let s = table(640);
    let told = fitted(&s, r#"{"columns": [3, 1, 0], "rest": 0}"#);
    assert_eq!(told, json!({"widths": [342.2, 57.1, 160.0, 80.7]}));
}

#[test]
fn a_header_breaks_between_words_then_the_widest_column_gives() {
    let s = table(480);
    let told = fitted(&s, r#"{"rest": 0}"#);
    assert_eq!(told["wraps"], json!([2]));
    let after = rows(&s);
    assert_eq!((after[0], &after[1..]), (36.0, &[21.6; 4][..]));
    let checks = run(&s, r#"check {"slides": ["$s"]}"#);
    assert_eq!(said(&checks, "/data/broken_word"), &Value::Null);
    let s = table(440);
    let told = fitted(&s, r#"{"rest": 0}"#);
    assert_eq!(told["wraps"], json!([0, 2]));
    // the terms keep their line: no other row than the longest name's is higher
    assert_eq!(rows(&s), [36.0, 36.0, 21.6, 21.6, 21.6]);
}

#[test]
fn no_word_is_cut_the_table_gets_wider_and_says_by_how_much() {
    let s = table(180);
    let told = edit(&s, "{}")["data"].clone();
    let total: f64 = numbers(&told["widths"]).iter().sum();
    let past = told["past"].as_f64().unwrap();
    assert!((total - 180.0 - past).abs() < 0.06 && past > 10.0, "{told}");
    assert!(said(&told, "/note").as_str().unwrap().contains("smaller text"));
    let checks = run(&s, r#"check {"slides": ["$s"]}"#);
    assert_eq!(said(&checks, "/data/broken_word"), &Value::Null);
    let again = edit(&s, "{}");
    assert_eq!(
        (&again["changed"], &again["data"]["widths"]),
        (&json!([]), &told["widths"])
    );
}

/// The columns, then the rows down to a line, in one batch and one undo step.
#[test]
fn columns_then_rows_end_where_they_are_asked_to() {
    let s = table(440);
    let before = part(&s, "slides/slide4");
    let ops = json!({"ops": [
        {"tool": "ppt_edit_table", "arguments": {"doc": "d1", "target": "$t", "action": "fit_columns", "rest": 0}},
        {"tool": "ppt_edit_table", "arguments": {"doc": "d1", "target": "$t", "action": "fit_rows", "end": 300}}]});
    let told = ok(&s, "batch", ops.clone());
    assert_eq!(numbers(&grid(&s, 0)["row_y"]).last(), Some(&300.0));
    let news = &told["data"]["ops"];
    assert_eq!(
        news[0]["data"].as_object().unwrap().keys().collect::<Vec<_>>(),
        ["widths", "wraps"]
    );
    assert_eq!(ok(&s, "batch", ops)["version"], told["version"]);
    run(&s, "undo {}");
    assert!(part(&s, "slides/slide4") == before);
}

#[test]
fn a_merged_cell_has_room_for_its_words_and_widens_no_column_with_its_line() {
    let s = table(640);
    let merged = r#"
    ppt_edit_table {"target": "$t", "action": "set_cells", "cells": [{"row": 2, "col": 1, "text": "A long line over two of the columns, and more"},
     {"row": 2, "col": 2, "text": ""}]}
    ppt_edit_table {"target": "$t", "action": "merge", "span": {"row": 2, "col": 1, "to_col": 2}}"#;
    run(&s, merged);
    assert_eq!(
        fitted(&s, r#"{"rest": 0}"#)["widths"],
        json!([383.2, 57.1, 119.0, 80.7])
    );
    let long = r#"
    ppt_set_text {"items": [{"target": "$t/cell2,1", "text": "Harbourmastersassistantsrepresentative"}]}"#;
    run(&s, long);
    let widths = numbers(&fitted(&s, r#"{"rest": 0}"#)["widths"]);
    assert_eq!((widths[1], widths[3]), (57.1, 80.7));
    assert!(widths[2] > 119.0, "{widths:?}");
    let checks = run(&s, r#"check {"slides": ["$s"]}"#);
    assert_eq!(said(&checks, "/data/broken_word"), &Value::Null);
}

/// A column of icons is as wide as they need, one without anything stays, and the icons stay with their cells.
#[test]
fn icons_have_room_and_go_along() {
    let s = slides_cell_icons::after(DECK, &[slides_cell_icons::TABLE, slides_cell_icons::MARKS]);
    let told = fitted(&s, r#"{"rest": 1}"#);
    // 18 pt of icon, its insets and the spare
    assert_eq!(told["widths"], json!([32.6, 327.4]));
    let checks = run(&s, r#"check {"slides": ["$s"]}"#);
    assert_eq!(said(&checks, "/data/icons"), &Value::Null);
    let bare = slides_cell_icons::after(DECK, &[slides_cell_icons::TABLE]);
    assert_eq!(fitted(&bare, r#"{"rest": 1}"#)["widths"], json!([60.0, 300.0]));
    // beside a text at the other side the icon has a place of its own
    let beside = r#"
    ppt_add_picture {"items": [{"image": "b1", "target": "$t/cell1,1", "anchor": "right", "size": 12}]}"#;
    let longer = r#"
    ppt_set_text {"items": [{"target": "$t/cell1,1", "text": "Plan the route"}]}"#;
    run(&bare, longer);
    let without = numbers(&fitted(&bare, "{}")["widths"])[1];
    run(&bare, beside);
    // (a table without a rest gets no wider than it is for its lines, only for its words)
    edit(&bare, r#"{"action": "set_widths", "sizes": [60, 300]}"#);
    let with = numbers(&fitted(&bare, "{}")["widths"])[1];
    assert!((with - without - 12.0).abs() < 0.11, "{without} {with}");
}

#[test]
fn a_group_or_a_turn_changes_no_width() {
    let s = table(640);
    let want = json!([383.2, 57.1, 119.0, 80.7]);
    run(&s, r#"ppt_set_shape {"items": [{"targets": ["$t"], "rotation": 30}]}"#);
    assert_eq!(edit(&s, r#"{"rest": 0}"#)["data"]["widths"], want);
    let s = table(640);
    let group = r#"
    ppt_add_shape {"slide": "$s", "items": [{"preset": "rect", "box": {"x": 40, "y": 400, "w": 40, "h": 40}, "ref": "r"}]}
    ppt_arrange {"targets": ["$t", "$r"], "action": "group"}"#;
    run(&s, group);
    assert_eq!(fitted(&s, r#"{"rest": 0}"#)["widths"], want);
}

#[test]
fn a_call_that_cannot_be_is_refused_with_one_that_can() {
    let s = table(640);
    for (given, field, words) in [
        (r#"{"rest": 7}"#, "rest", "no column 7; the table has 4 (columns 0-3)"),
        (
            r#"{"columns": [1, 4]}"#,
            "columns",
            "no column 4; the table has 4 (columns 0-3)",
        ),
        (r#"{"columns": [1, 3], "rest": 0}"#, "rest", "rest 0 is not in columns"),
        (r#"{"targets": ["256.2"]}"#, "targets", "one call for each"),
    ] {
        let refused = edit(&s, given)["error"].clone();
        assert_eq!(refused["field"], json!(field), "{refused:#}");
        assert!(refused["message"].as_str().unwrap().contains(words), "{refused:#}");
    }
    let refused = edit(&s, r#"{"columns": [1, 3], "rest": 0}"#)["error"].clone();
    let arguments = refused["try_call"]["arguments"].clone();
    assert_eq!(arguments["columns"], json!([0, 1, 3]));
    ok(&s, "ppt_edit_table", arguments);
    // other words for the same
    for (given, note) in [
        (r#"{"fill_column": 0}"#, "fill_column read as rest"),
        (r#"{"action": "set_widths", "rest": 0}"#, "read as fit_columns"),
        (
            r#"{"rest": 0, "end": 300}"#,
            "end is for fit_rows; fit_columns ignored it",
        ),
    ] {
        let told = edit(&s, given);
        let warning = said(&told, "/warnings/0").as_str().unwrap_or_default();
        assert!(warning.contains(note), "{told:#}");
        assert_eq!(told["data"]["widths"], json!([383.2, 57.1, 119.0, 80.7]));
    }
}

/// How wide `fit_columns` makes the column of `case`, a table of that one term, on `s`.
fn column_for(s: &HostSession, case: &Value) -> f64 {
    run(s, r#"ppt_add_slide {"layout": "Blank", "ref": "s"}"#);
    let table = json!({"doc": "d1", "slide": "$s", "box": {"x": 40, "y": 100, "w": 280, "h": 0}, "ref": "t",
        "size": case["size"], "data": [[case["text"]]]});
    ok(s, "ppt_add_table", table);
    run(
        s,
        r#"ppt_edit_table {"target": "$t", "action": "set_flags", "flags": {"first_row": false}}"#,
    );
    let format = json!({"target": "$t", "font": case["face"], "bold": case["bold"]});
    ok(s, "ppt_format_text", json!({"doc": "d1", "items": [format]}));
    numbers(&fitted(s, "{}")["widths"])[0]
}

/// PowerPoint keeps each measured term on one line in the column `fit_columns` makes for it, and breaks it in
/// one a fifth of a point narrower than our layout needs. In Open Sans the widths tried were those the Mac's 3.003
/// needs, as an application supplies it here; the package's own go by Windows' version, and Windows breaks no term in
/// one as wide as they make or wider.
#[test]
fn powerpoint_breaks_no_term_in_a_column_made_for_it() {
    let observed = include_str!("../../powerpoint/observations/table-columns.json");
    let observed: Value = serde_json::from_str(observed).unwrap();
    let cases = observed["cases"].as_object().unwrap();
    for (name, case) in cases {
        let (ours, theirs) = (numbers(&case["ours"]), numbers(&case["model"]));
        assert_eq!((theirs[0], theirs[4]), (ours[0], ours[4]), "{name}");
        assert!(theirs[0] > theirs[4], "{name}");
        // the Windows machine has Open Sans 1.101, which is kerned; the Mac and our bundle have 3.003, which is not
        let lines = numbers(&case["windows"]);
        let narrow = if name == "open-sans-14-kerned" { 1.0 } else { 2.0 };
        assert_eq!((lines[0], lines[4]), (narrow, 1.0), "{name}");
        // (a cell merged over columns widens none)
        if name.ends_with("-over") {
            continue;
        }
        let width = if case["face"] == "Open Sans" {
            let ours = column_for(&session(DECK), case);
            for (tried, lines) in numbers(&case["widths"]).iter().zip(&lines) {
                assert!(*tried < ours || *lines == 1.0, "{name}: {ours}, broken at {tried}");
            }
            let supplied = SlidesFormat::new(office_with_own_open_sans());
            column_for(&session_with(DECK, supplied), case)
        } else {
            column_for(&session(DECK), case)
        };
        assert!((width - numbers(&case["widths"])[4]).abs() < 0.01, "{name}: {width}");
    }
    assert_eq!(cases.len(), 12);
}
