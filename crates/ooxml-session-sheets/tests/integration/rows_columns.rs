//! `xlsx_rows_columns` through a session (round 61): the brief's repro -- column B of Controls
//! deleted, Summary's average following the scores -- undone as one step; the tool design
//! rules it touches: intent accepted (rule 1: a sheet prefix in `lines`, `$C`), refusals with
//! the way out and nothing changed (rule 2), `#REF!` counted and placed (rule 4).

use crate::common::call;
use crate::common::session;
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

/// Controls!A1:C3 Id, Note, Score (C-1 3, C-2 4); Summary!A1 =AVERAGE(Controls!C2:C3).
const REPRO: &[u8] = include_bytes!("../../../ooxml-sheets/tests/data/structure/repro.xlsx");

fn xml(s: &ooxml_session::Session, id: &ooxml_session::DocId, part: &str) -> String {
    let bytes = s.snapshot(id).unwrap().package().read(part).unwrap().unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn ok(done: &Value) {
    assert_eq!(done["ok"], json!(true), "{done}");
}

#[test]
fn deleting_the_note_column_keeps_the_average_on_the_scores() {
    let s = session();
    let id = s.open(Arc::from(REPRO), DocKind::Xlsx, "repro.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "delete", "sheet": "Controls", "lines": "B"}),
    );
    ok(&done);
    assert_eq!(done["data"]["ref_formulas"], json!(0), "{done}");
    assert_eq!(done["data"]["lines"], json!(["B"]), "{done}");
    let summary = xml(&s, &id, "xl/worksheets/sheet2.xml");
    assert!(summary.contains("AVERAGE(Controls!B2:B3)"), "{summary}");
    let controls = xml(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(!controls.contains("first"), "{controls}");
    ok(&call(&s, "undo", json!({"doc": d})));
    assert!(xml(&s, &id, "xl/worksheets/sheet2.xml").contains("AVERAGE(Controls!C2:C3)"));
}

#[test]
fn a_deleted_reference_is_counted_and_placed_and_intent_is_taken() {
    let s = session();
    let id = s.open(Arc::from(REPRO), DocKind::Xlsx, "repro.xlsx").unwrap();
    let d = id.to_string();
    // the sheet given in lines (rule 1), $ anchors read as the lines they name
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "delete", "sheet": "", "lines": ["Controls!$C"]}),
    );
    ok(&done);
    assert_eq!(done["data"]["ref_formulas"], json!(1), "{done}");
    assert_eq!(done["data"]["ref_places"], json!(["Summary!A1"]), "{done}");
    assert!(xml(&s, &id, "xl/worksheets/sheet2.xml").contains("AVERAGE(Controls!#REF!)"));
}

#[test]
fn lines_that_are_no_whole_rows_or_columns_are_refused_with_the_forms_and_nothing_changes() {
    let s = session();
    let id = s.open(Arc::from(REPRO), DocKind::Xlsx, "repro.xlsx").unwrap();
    let d = id.to_string();
    let before = xml(&s, &id, "xl/worksheets/sheet1.xml");
    for lines in [json!("B2"), json!(["B", "3"]), json!("C:7")] {
        let done = call(
            &s,
            "xlsx_rows_columns",
            json!({"doc": d, "action": "delete", "sheet": "Controls", "lines": lines}),
        );
        assert_eq!(done["ok"], json!(false), "{done}");
        assert_eq!(done["error"]["field"], json!("lines"), "{done}");
        assert!(done["error"]["message"].as_str().unwrap().contains("C:E"), "{done}");
    }
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "insert", "sheet": "Controls", "lines": ["B", "D"]}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "delete", "sheet": "Nowhere", "lines": "B"}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert_eq!(xml(&s, &id, "xl/worksheets/sheet1.xml"), before);
}

#[test]
fn rows_inserted_move_what_follows() {
    let s = session();
    let id = s.open(Arc::from(REPRO), DocKind::Xlsx, "repro.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "insert", "sheet": "Controls", "lines": "2:3"}),
    );
    ok(&done);
    assert_eq!(done["data"]["count"], json!(2), "{done}");
    assert!(xml(&s, &id, "xl/worksheets/sheet2.xml").contains("AVERAGE(Controls!C4:C5)"));
}

/// The move lane's repro: Controls returned as Note, Id, Owner, Score; Summary averages the
/// scores, counts the owners and the whole block; the name Scores is the scores.
const RETURNED: &[u8] = include_bytes!("../../../ooxml-sheets/tests/data/structure/returned.xlsx");

/// The text of each cell of row `row` on Controls, in column order.
fn heads(s: &ooxml_session::Session, id: &ooxml_session::DocId) -> String {
    let controls = xml(s, id, "xl/worksheets/sheet1.xml");
    let row = controls.split("<row ").nth(1).unwrap_or_default();
    row.split("<t>")
        .skip(1)
        .map(|t| t.split("</t>").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn a_returned_sheet_is_moved_back_to_the_template_order_with_its_references() {
    let s = session();
    let id = s.open(Arc::from(RETURNED), DocKind::Xlsx, "returned.xlsx").unwrap();
    let d = id.to_string();
    assert_eq!(heads(&s, &id), "Note,Id,Owner,Score");
    // Id before Note, then Score before Note: Excel's own steps (structure-excel.json, returned)
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "move", "sheet": "Controls", "lines": "B", "before": "A"}),
    );
    ok(&done);
    assert_eq!(done["data"]["before"], json!("A"), "{done}");
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "move", "sheet": "", "lines": "Controls!D:D", "before": "$B"}),
    );
    ok(&done);
    assert_eq!(done["data"]["ref_formulas"], json!(0), "{done}");
    assert_eq!(heads(&s, &id), "Id,Score,Note,Owner");
    let summary = xml(&s, &id, "xl/worksheets/sheet2.xml");
    assert!(summary.contains("AVERAGE(Controls!B2:B4)"), "{summary}");
    assert!(summary.contains("COUNTA(Controls!D2:D4)"), "{summary}");
    // Excel's own result: a range over the block keeps only what its ends keep
    // (structure-excel.json, returned)
    assert!(summary.contains("COUNTA(Controls!C1:D4)"), "{summary}");
    let workbook = xml(&s, &id, "xl/workbook.xml");
    assert!(workbook.contains("Controls!$B$2:$B$4"), "{workbook}");
    assert!(xml(&s, &id, "xl/worksheets/sheet1.xml").contains("sqref=\"D2:D4\""));
    ok(&call(&s, "undo", json!({"doc": d})));
    assert_eq!(heads(&s, &id), "Id,Note,Owner,Score");
}

#[test]
fn a_move_to_where_the_lines_are_changes_nothing_and_a_bad_move_says_the_way_out() {
    let s = session();
    let id = s.open(Arc::from(RETURNED), DocKind::Xlsx, "returned.xlsx").unwrap();
    let d = id.to_string();
    let before = xml(&s, &id, "xl/worksheets/sheet1.xml");
    // rule 3: already there
    for to in ["B", "D"] {
        let done = call(
            &s,
            "xlsx_rows_columns",
            json!({"doc": d, "action": "move", "sheet": "Controls", "lines": "B:C", "before": to}),
        );
        ok(&done);
        assert!(done["changed"].as_array().is_none_or(Vec::is_empty), "{done}");
        assert_eq!(done["data"]["count"], json!(0), "{done}");
    }
    // rule 2: inside itself, no before, before of the other kind, before for an insert
    let refused = |args: Value, field: &str| {
        let done = call(&s, "xlsx_rows_columns", args);
        assert_eq!(done["ok"], json!(false), "{done}");
        assert_eq!(done["error"]["field"], json!(field), "{done}");
        done
    };
    let done = refused(
        json!({"doc": d, "action": "move", "sheet": "Controls", "lines": "A:C", "before": "B"}),
        "lines",
    );
    assert_eq!(done["error"]["details"]["code"], json!("move_into_itself"), "{done}");
    refused(
        json!({"doc": d, "action": "move", "sheet": "Controls", "lines": "B"}),
        "before",
    );
    refused(
        json!({"doc": d, "action": "move", "sheet": "Controls", "lines": "B", "before": "3"}),
        "before",
    );
    refused(
        json!({"doc": d, "action": "insert", "sheet": "Controls", "lines": "B", "before": "A"}),
        "before",
    );
    refused(
        json!({"doc": d, "action": "move", "sheet": "Controls", "lines": ["B", "D"], "before": "A"}),
        "lines",
    );
    assert_eq!(xml(&s, &id, "xl/worksheets/sheet1.xml"), before);
}
