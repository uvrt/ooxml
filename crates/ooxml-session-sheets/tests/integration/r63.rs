//! Round 63's xlsx frictions (lane r63-xformat), on made-up workbooks: a filter's criteria
//! saved without hiding rows (R3.1, `hide_rows`), a table's cells as `xlsx_format` targets
//! (R3.2), a whole column's format and width copied with `like` (R3.3), the value Excel drops
//! from a merged area's first cell named (R3.5), a span put in a new order in one move (R3.6),
//! and the session's write cap raised or lowered by the application, a call over it or with
//! one bad cell refused whole (R3.9).

use crate::common::{call, call_as, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{CallContext, DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;

/// A blank workbook opened in `s`.
fn blank(s: &Session) -> (DocId, String) {
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: serde_json::Map::new(),
        fill: Vec::new(),
    };
    let new = NewDocument {
        size: None,
        title: None,
        author: None,
        template: None,
        created: "2026-01-05T09:00:00Z",
        locale: None,
        retry: &retry,
    };
    let bytes = SheetsFormat::new(repo_office_tables())
        .new_document(&new, &s.open_env())
        .unwrap();
    let id = s.open(Arc::from(bytes), DocKind::Xlsx, "made-up.xlsx").unwrap();
    let d = id.to_string();
    (id, d)
}

fn part(s: &Session, id: &DocId, name: &str) -> String {
    let bytes = s.snapshot(id).unwrap().package().read(name).unwrap().unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn ok(done: &Value) {
    assert_eq!(done["ok"], json!(true), "{done}");
}

fn hidden_rows(xml: &str) -> Vec<u32> {
    xml.split("<row ")
        .skip(1)
        .filter(|r| r.split('>').next().is_some_and(|head| head.contains(r#"hidden="1""#)))
        .filter_map(|r| r.split('"').nth(1).and_then(|n| n.parse().ok()))
        .collect()
}

/// A register on Sheet1 (A1:B6: Run, Status) and the table Runs (D1:E3: Run, Score).
fn register(s: &Session) -> (DocId, String) {
    let (id, d) = blank(s);
    let rows = json!([
        ["Run", "Status"],
        ["R-1", "Open"],
        ["R-2", "Closed"],
        ["R-3", "open"],
        ["R-4", "Waiting"],
        ["R-5", "Closed"]
    ]);
    let rows: Vec<Value> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| Value::Array(r.as_array().unwrap().iter().map(|t| json!({"text": t})).collect()))
        .collect();
    ok(&call(
        s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Sheet1!A1", "rows": rows}),
    ));
    ok(&call(
        s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Sheet1!D1", "table": true, "name": "Runs", "headers": ["Run", "Score"], "rows": [
            [{"text": "R-1"}, {"number": 3}], [{"text": "R-2"}, {"number": 12}]]}),
    ));
    (id, d)
}

#[test]
fn hide_rows_false_saves_the_criteria_and_leaves_every_row_as_it_was() {
    let s = session();
    let (id, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:B1"], "filter": [{"column": "Status", "values": ["open"]}], "hide_rows": false}),
    );
    ok(&done);
    let filter = &done["data"]["autofilter"];
    assert_eq!(filter["would_hide"], json!(["3", "5:6"]), "{done}");
    assert_eq!(filter["would_hide_rows"], json!(3), "{done}");
    assert!(
        filter.get("hidden").is_none() && filter.get("hidden_rows").is_none(),
        "{done}"
    );
    assert!(done["warnings"].to_string().contains("Reapply"), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    // what Excel keeps for criteria with every row shown (measured: criteria_not_applied_on_open)
    assert!(sheet.contains(r#"<sheetPr filterMode="1"/>"#), "{sheet}");
    assert!(sheet.contains(r#"<filter val="open"/>"#), "{sheet}");
    assert!(hidden_rows(&sheet).is_empty(), "{sheet}");
    // rows the application hid itself stay hidden: hide_rows false touches no row
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!2:2"], "hidden": true}),
    ));
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:B1"], "filter": [{"column": "Status", "values": ["closed"]}], "hide_rows": false}),
    );
    ok(&done);
    assert_eq!(hidden_rows(&part(&s, &id, "xl/worksheets/sheet1.xml")), vec![2]);
    // hide_rows without criteria changes nothing, and says so
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:B1"], "autofilter": "none", "hide_rows": false}),
    );
    ok(&done);
    assert!(done["warnings"].to_string().contains("hide_rows"), "{done}");
}

#[test]
fn a_tables_whole_header_and_column_are_format_targets_at_their_current_ranges() {
    let s = session();
    let (id, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs/header"], "bold": true}),
    );
    ok(&done);
    assert_eq!(done["data"]["cells"], json!({"Sheet1": ["D1:E1"]}), "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs[#Headers]"], "italic": true}),
    );
    assert_eq!(done["data"]["cells"], json!({"Sheet1": ["D1:E1"]}), "{done}");
    // a column: its data cells, as Excel's Runs[Score]
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs[score]"], "number_format": "0.00"}),
    );
    assert_eq!(done["data"]["cells"], json!({"Sheet1": ["E2:E3"]}), "{done}");
    // widths take the table's columns
    let done = call(&s, "xlsx_format", json!({"doc": d, "target": ["t:Runs"], "width": 20}));
    ok(&done);
    assert_eq!(
        done["data"]["widths"],
        json!({"Sheet1!D": 20.832_031_25, "Sheet1!E": 20.832_031_25}),
        "{done}"
    );
    // the whole table's filter is its own, on its header row
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs"], "filter": [{"column": "Score", "op": "gte", "value": "10"}]}),
    );
    ok(&done);
    assert_eq!(done["data"]["autofilter"]["table"], json!("Runs"), "{done}");
    assert!(part(&s, &id, "xl/tables/table1.xml").contains("greaterThanOrEqual"));
    // a range that grows: the table's current range is what t:Runs names
    ok(&call(
        &s,
        "xlsx_write_table",
        json!({"doc": d, "at": "t:Runs", "rows": [[{"text": "R-3"}, {"number": 7}]]}),
    ));
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs[Score]"], "bold": true}),
    );
    assert_eq!(done["data"]["cells"], json!({"Sheet1": ["E2:E4"]}), "{done}");
    // the way out: the columns there are, the forms taken
    let before = part(&s, &id, "xl/worksheets/sheet1.xml");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs[Nope]"], "bold": true}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert!(done.to_string().contains("Run, Score"), "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["t:Runs/#1"], "bold": true}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert!(done.to_string().contains("t:Orders/header"), "{done}");
    assert_eq!(part(&s, &id, "xl/worksheets/sheet1.xml"), before);
}

#[test]
fn a_whole_column_like_copies_its_format_and_width_onto_a_cell_targets_columns() {
    let s = session();
    let (id, d) = register(&s);
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B:B"], "width": 30, "fill": "#FFEEAA"}),
    ));
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!G2:H3"], "like": "Sheet1!B:B"}),
    );
    ok(&done);
    assert_eq!(
        done["data"]["widths"],
        json!({"Sheet1!G": 30.832_031_25, "Sheet1!H": 30.832_031_25}),
        "{done}"
    );
    assert!(part(&s, &id, "xl/styles.xml").contains("FFFFEEAA"));
    // one cell's like stays a cell's format: no width on cells
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!J2"], "like": "Sheet1!B2"}),
    );
    ok(&done);
    assert!(done["data"].get("widths").is_none(), "{done}");
    // two columns are no one source
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!J2"], "like": "Sheet1!B:C"}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert!(done.to_string().contains("Stock!D:D"), "{done}");
}

/// A sheet with A7:A9 merged, "Lot 7" in A7, and B6:D6 merged, "Banner" in B6.
fn merged(s: &Session) -> (DocId, String) {
    let (id, d) = blank(s);
    ok(&call(
        s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Sheet1!A7", "text": "Lot 7"}, {"address": "Sheet1!B6", "text": "Banner"}]}),
    ));
    ok(&call(
        s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A7:A9", "Sheet1!B6:D6"], "merge": true}),
    ));
    (id, d)
}

#[test]
fn deleting_a_merged_areas_first_row_or_column_names_the_value_excel_drops() {
    let s = session();
    let (id, d) = merged(&s);
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "delete", "sheet": "Sheet1", "lines": "7"}),
    );
    ok(&done);
    assert_eq!(
        done["data"]["merged_values_dropped"],
        json!([{"merge": "A7:A9", "now": "A7:A8", "cell": "A7", "value": "Lot 7"}]),
        "{done}"
    );
    // as Excel (measured: delete_row_7): the area kept one shorter, its value gone
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<mergeCell ref="A7:A8"/>"#), "{sheet}");
    ok(&call(&s, "undo", json!({"doc": d})));
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "delete", "sheet": "Sheet1", "lines": "B"}),
    );
    assert_eq!(
        done["data"]["merged_values_dropped"],
        json!([{"merge": "B6:D6", "now": "B6:C6", "cell": "B6", "value": "Banner"}]),
        "{done}"
    );
    // a delete that keeps the first cell drops nothing
    ok(&call(&s, "undo", json!({"doc": d})));
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "delete", "sheet": "Sheet1", "lines": "9"}),
    );
    ok(&done);
    assert!(done["data"].get("merged_values_dropped").is_none(), "{done}");
}

#[test]
fn a_span_put_in_a_new_order_is_one_undo_step_and_its_references_follow() {
    let s = session();
    let (id, d) = blank(&s);
    ok(&call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [
            {"address": "Sheet1!A1", "text": "First"}, {"address": "Sheet1!B1", "text": "Second"},
            {"address": "Sheet1!C1", "text": "Third"}, {"address": "Sheet1!A2", "number": 1},
            {"address": "Sheet1!B2", "number": 2}, {"address": "Sheet1!C2", "number": 3},
            {"address": "Sheet1!E2", "formula": "=A2*100+B2*10+C2"}]}),
    ));
    let before = part(&s, &id, "xl/worksheets/sheet1.xml");
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "move", "sheet": "Sheet1", "lines": "A:C", "order": ["C", "A", "B"]}),
    );
    ok(&done);
    assert_eq!(done["data"]["action"], json!("order"), "{done}");
    assert_eq!(done["data"]["order"], json!(["C", "A", "B"]), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    // the cells went with their columns, the formula with its cells
    assert!(sheet.contains("B2*100+C2*10+A2"), "{sheet}");
    let read = call(&s, "xlsx_read", json!({"doc": d, "target": "Sheet1!A1:C1"}));
    assert!(
        read.to_string().find("Third") < read.to_string().find("First"),
        "{read}"
    );
    ok(&call(&s, "undo", json!({"doc": d})));
    assert_eq!(part(&s, &id, "xl/worksheets/sheet1.xml"), before, "one undo step");
    // the order they are in already changes nothing
    let done = call(
        &s,
        "xlsx_rows_columns",
        json!({"doc": d, "action": "move", "sheet": "Sheet1", "lines": "A:C", "order": ["A", "B", "C"]}),
    );
    ok(&done);
    assert!(done["changed"].as_array().is_none_or(Vec::is_empty), "{done}");
    // not each line once: refused with the span's lines as the way out
    for (order, before) in [
        (json!(["C", "A"]), Value::Null),
        (json!(["C", "A", "A"]), Value::Null),
        (json!(["C", "A", "B"]), json!("D")),
    ] {
        let mut arguments = json!({"doc": d, "action": "move", "sheet": "Sheet1", "lines": "A:C", "order": order});
        if !before.is_null() {
            arguments["before"] = before;
        }
        let done = call(&s, "xlsx_rows_columns", arguments);
        assert_eq!(done["ok"], json!(false), "{done}");
        assert_eq!(done["error"]["field"], json!("order"), "{done}");
    }
    assert_eq!(part(&s, &id, "xl/worksheets/sheet1.xml"), before);
}

#[test]
fn the_cells_a_write_may_hold_are_the_sessions_and_a_refused_write_writes_nothing() {
    let s = session();
    let (id, d) = merged(&s);
    let cells = |n: usize| -> Vec<Value> {
        (0..n)
            .map(|i| json!({"address": format!("Sheet1!F{}", i + 1), "number": i}))
            .collect()
    };
    // the model's default: 5,000
    let done = call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells(5_001)}));
    assert_eq!(done["ok"], json!(false), "{done}");
    assert_eq!(done["error"]["details"]["limit"], json!(5_000), "{done}");
    assert_eq!(
        done["error"]["details"]["setting"],
        json!("max_cells_per_write"),
        "{done}"
    );
    // an application's session raised it
    let mut raised = CallContext::default();
    raised.limits.cells_per_write = 6_000;
    ok(&call_as(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": cells(5_001)}),
        &raised,
    ));
    let mut table = vec![json!(["N"])];
    table.extend((0..5_500).map(|i| json!([i])));
    let rows: Vec<Value> = table
        .iter()
        .map(|r| {
            Value::Array(
                r.as_array()
                    .unwrap()
                    .iter()
                    .map(|v| json!({"number": v.as_i64().unwrap_or(0)}))
                    .collect(),
            )
        })
        .collect();
    ok(&call_as(
        &s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Sheet1!H1", "rows": rows}),
        &raised,
    ));
    // one refused cell at the end of a long write: nothing of it written
    let before = part(&s, &id, "xl/worksheets/sheet1.xml");
    let mut many: Vec<Value> = (0..5_800)
        .map(|i| json!({"address": format!("Sheet1!K{}", i + 1), "number": i}))
        .collect();
    many.push(json!({"address": "Sheet1!A8", "text": "inside a merged area"}));
    let done = call_as(&s, "xlsx_set_cells", json!({"doc": d, "cells": many}), &raised);
    assert_eq!(done["ok"], json!(false), "{done}");
    assert_eq!(part(&s, &id, "xl/worksheets/sheet1.xml"), before);
}
