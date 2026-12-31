//! `xlsx_format`'s AutoFilter (round 61, r61-filter), on made-up registers: the repro (no
//! tool set a sheet AutoFilter; only xlsx_query had `where`), value lists, comparisons and
//! days, a table's own filter, `none`, and the refusals with their way out. What is written
//! is what Excel for Mac 16.106 wrote for the same filters (excel/observations/filter-excel.json).

use crate::common::{call, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;

/// A blank workbook opened in `s`.
pub(super) fn blank(s: &Session) -> DocId {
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
    s.open(Arc::from(bytes), DocKind::Xlsx, "register.xlsx").unwrap()
}

/// A blank workbook opened in `s`, with a register on Sheet1 (A1:D7): Run, Status, Signed
/// (dates), Score; row 8 empty, A9 a note below the register.
fn register(s: &Session) -> (DocId, String) {
    let id = blank(s);
    let d = id.to_string();
    let rows = [
        ("R-1", "Open", "2026-01-05", 3.0),
        ("R-2", "Closed", "2026-01-07", 12.0),
        ("R-3", "open", "2026-02-10", 25.0),
        ("R-4", "Waiting", "2025-12-31", 7.0),
        ("R-5", "", "2026-01-05", 10.0),
        ("R-6", "Closed", "2026-03-01", 20.0),
    ];
    let mut cells = vec![json!([{"text": "Run"}, {"text": "Status"}, {"text": "Signed"}, {"text": "Score"}])];
    for (run, status, signed, score) in rows {
        let status = if status.is_empty() {
            json!({"blank": true})
        } else {
            json!({"text": status})
        };
        cells.push(json!([{"text": run}, status, {"date": signed}, {"number": score}]));
    }
    let done = call(
        s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Sheet1!A1", "rows": cells}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let done = call(
        s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Sheet1!A9", "text": "Below"}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    (id, d)
}

fn part(s: &Session, id: &DocId, name: &str) -> String {
    let bytes = s.snapshot(id).unwrap().package().read(name).unwrap().unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The workbook saved to `$FILTER_OUT/<name>.xlsx` where that is set: the files the Excel
/// probe opens (excel/probes/filter_probe.py --ours), to see Excel open them without repair.
fn export(s: &Session, id: &DocId, name: &str) {
    if let Some(dir) = std::env::var_os("FILTER_OUT") {
        let bytes = s.snapshot(id).unwrap().package().save().unwrap();
        std::fs::write(std::path::Path::new(&dir).join(format!("{name}.xlsx")), bytes).unwrap();
    }
}

fn hidden_rows(xml: &str) -> Vec<u32> {
    xml.split("<row ")
        .skip(1)
        .filter(|r| r.split('>').next().is_some_and(|head| head.contains(r#"hidden="1""#)))
        .filter_map(|r| r.split('"').nth(1).and_then(|n| n.parse().ok()))
        .collect()
}

fn refused_code(done: &Value) -> String {
    done["error"]["details"]["code"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn the_repro_a_register_gets_a_filter_row_and_the_rows_excluded_are_hidden() {
    let s = session();
    let (id, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "filter": [{"column": "Status", "values": ["open", ""]}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let filter = &done["data"]["autofilter"];
    assert_eq!(filter["range"], json!("Sheet1!A1:D7"), "{done}");
    assert_eq!(filter["hidden"], json!(["3", "5", "7"]), "{done}");
    assert_eq!(filter["hidden_rows"], json!(3), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<sheetPr filterMode="1"/>"#), "{sheet}");
    assert!(
        sheet.contains(r#"<autoFilter ref="A1:D7"><filterColumn colId="1"><filters blank="1"><filter val="open"/></filters></filterColumn></autoFilter>"#),
        "{sheet}"
    );
    assert_eq!(hidden_rows(&sheet), vec![3, 5, 7]);
    export(&s, &id, "values");
    let book = part(&s, &id, "xl/workbook.xml");
    assert!(
        book.contains(
            r#"<definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Sheet1!$A$1:$D$7</definedName>"#
        ),
        "{book}"
    );
    // off: the filter and filterMode go, every row of it shown, the name stays (as Excel)
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "autofilter": "none"}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["autofilter"]["shown"], json!(["3", "5", "7"]), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        !sheet.contains("autoFilter") && !sheet.contains("filterMode"),
        "{sheet}"
    );
    assert!(hidden_rows(&sheet).is_empty(), "{sheet}");
    assert!(part(&s, &id, "xl/workbook.xml").contains("_xlnm._FilterDatabase"));
    // again: a no-op, not an error
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "autofilter": "none"}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["changed"], json!(0), "{done}");
}

#[test]
fn comparisons_and_days_are_written_and_applied_as_excel_does() {
    let s = session();
    let (id, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "filter": [
            {"column": "Score", "op": "gt", "value": "5", "op2": "lt", "value2": "20"},
            {"column": "C", "values": ["2026-01-05", "2026-01-07"]},
        ]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<filterColumn colId="2"><filters><dateGroupItem year="2026" month="1" day="5" dateTimeGrouping="day"/><dateGroupItem year="2026" month="1" day="7" dateTimeGrouping="day"/></filters></filterColumn><filterColumn colId="3"><customFilters and="1"><customFilter operator="greaterThan" val="5"/><customFilter operator="lessThan" val="20"/></customFilters></filterColumn>"#),
        "{sheet}"
    );
    // R-2 (12, 1/7) and R-5 (10, 1/5) pass
    assert_eq!(hidden_rows(&sheet), vec![2, 4, 5, 7], "{done}");
    export(&s, &id, "days_and_comparison");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "filter": [{"column": "Run", "op": "contains", "value": "-1"}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<customFilters><customFilter val="*-1*"/></customFilters>"#),
        "{sheet}"
    );
    assert_eq!(hidden_rows(&sheet), vec![3, 4, 5, 6, 7], "{done}");
}

#[test]
fn a_tables_header_row_sets_the_tables_own_filter() {
    let s = session();
    let (id, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "autofilter": "none"}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let table = call(
        &s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Sheet1!F1", "table": true, "name": "Runs", "headers": ["Run", "Score"], "rows": [
            [{"text": "A"}, {"number": 1}], [{"text": "B"}, {"number": 30}]
        ]}),
    );
    assert_eq!(table["ok"], json!(true), "{table}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!F1:G1"], "filter": [{"column": "Score", "op": "gte", "value": "10"}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["autofilter"]["table"], json!("Runs"), "{done}");
    let table = part(&s, &id, "xl/tables/table1.xml");
    assert!(
        table.contains(r#"<autoFilter ref="F1:G3"><filterColumn colId="1"><customFilters><customFilter operator="greaterThanOrEqual" val="10"/></customFilters></filterColumn></autoFilter>"#),
        "{table}"
    );
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("filterMode"), "{sheet}");
    assert_eq!(hidden_rows(&sheet), vec![2], "{sheet}");
    export(&s, &id, "table");
    // a range meeting the table is refused with the way out
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!F2:G2"], "autofilter": "on"}),
    );
    assert_eq!(refused_code(&done), "filter_table", "{done}");
    assert!(
        done["error"]["message"].as_str().unwrap().contains("Sheet1!F1:G1"),
        "{done}"
    );
}

#[test]
fn an_unknown_column_is_refused_naming_the_columns_and_nothing_changes() {
    let s = session();
    let (id, d) = register(&s);
    let before = s.snapshot(&id).unwrap().number();
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "filter": [{"column": "Owner", "values": ["Ann"]}]}),
    );
    assert_eq!(refused_code(&done), "filter_column", "{done}");
    assert!(
        done["error"]["message"].as_str().unwrap().contains("Status (B)"),
        "{done}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), before);
}

#[test]
fn one_cell_targets_the_whole_header_and_a_lone_equality_is_a_value_list() {
    // Excel's object model: one header cell filters the region around it; a target inside a
    // sheet's filter is that filter; `=12` is written as a one-value list, `<>` as notEqual " "
    let s = session();
    let (id, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B1"], "filter": [{"column": "Score", "op": "eq", "value": "12"}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["autofilter"]["range"], json!("Sheet1!A1:D7"), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<filterColumn colId="3"><filters><filter val="12"/></filters></filterColumn>"#),
        "{sheet}"
    );
    assert_eq!(hidden_rows(&sheet), vec![2, 4, 5, 6, 7]);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!B1:C1"], "filter": [{"column": "Status", "op": "ne", "value": ""}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["autofilter"]["range"], json!("Sheet1!A1:D7"), "{done}");
    assert_eq!(done["data"]["autofilter"]["shown"], json!(["2", "4:5", "7"]), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<customFilters><customFilter operator="notEqual" val=" "/></customFilters>"#),
        "{sheet}"
    );
    assert_eq!(hidden_rows(&sheet), vec![6]);
    // undo takes the step back whole
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(
        hidden_rows(&part(&s, &id, "xl/worksheets/sheet1.xml")),
        vec![2, 4, 5, 6, 7]
    );
}

#[test]
fn values_and_a_comparison_on_one_column_are_refused_with_the_way_out() {
    let s = session();
    let (_, d) = register(&s);
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:D1"], "filter": [{"column": "Score", "values": ["3"], "op": "gt", "value": "1"}]}),
    );
    assert_eq!(refused_code(&done), "bad_filter", "{done}");
    assert_eq!(done["error"]["try_call"]["tool"], json!("xlsx_format"), "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A20"], "autofilter": "on"}),
    );
    assert_eq!(refused_code(&done), "filter_range", "{done}");
}

#[test]
fn a_protected_sheet_refuses_the_filter_naming_both_ways_out_and_its_allow_works() {
    let s = session();
    let (id, d) = register(&s);
    let filter = json!({"doc": d, "target": ["Sheet1!A1:D1"], "filter": [{"column": "Status", "values": ["open"]}]});
    let done = call(
        &s,
        "xlsx_manage_sheets",
        json!({"doc": d, "action": "protect", "sheet": "Sheet1"}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    let before = s.snapshot(&id).unwrap().number();
    let done = call(&s, "xlsx_format", filter.clone());
    assert_eq!(refused_code(&done), "protected", "{done}");
    let message = done["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("xlsx_manage_sheets action unprotect") && message.contains("allow autofilter"),
        "{done}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), before);
    assert!(!part(&s, &id, "xl/worksheets/sheet1.xml").contains("<autoFilter"));
    // the second way out, as the refusal names it: protected again allowing autofilter
    for action in [
        json!({"action": "unprotect"}),
        json!({"action": "protect", "allow": ["autofilter"]}),
    ] {
        let mut args = action;
        args["doc"] = json!(d);
        args["sheet"] = json!("Sheet1");
        let done = call(&s, "xlsx_manage_sheets", args);
        assert_eq!(done["ok"], json!(true), "{done}");
    }
    let done = call(&s, "xlsx_format", filter);
    assert_eq!(done["ok"], json!(true), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"autoFilter="0""#), "{sheet}");
    assert!(sheet.contains(r#"<autoFilter ref="A1:D7">"#), "{sheet}");
}

/// Booleans in a value list match by their shown `TRUE` or `FALSE`, as Excel in en_US matches
/// them (filter-excel.json values_boolean and custom_bool: `TRUE` and `=TRUE` both keep the TRUE
/// cells and write `<filter val="TRUE"/>`); a comparison of a boolean is not measured and is
/// refused with the value list as the way out.
#[test]
fn a_boolean_column_filters_by_its_shown_true_or_false() {
    let s = session();
    let (id, d) = register(&s);
    let mut cells = vec![json!({"address": "Sheet1!E1", "text": "Done"})];
    for (row, done) in [(2, true), (3, false), (4, true), (5, false), (6, true), (7, false)] {
        cells.push(json!({"address": format!("Sheet1!E{row}"), "bool": done}));
    }
    let done = call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells}));
    assert_eq!(done["ok"], json!(true), "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:E1"], "filter": [{"column": "Done", "values": ["TRUE"]}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["3", "5", "7"]), "{done}");
    assert!(done["data"]["autofilter"].get("unmatched").is_none(), "{done}");
    let sheet = part(&s, &id, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<filterColumn colId="4"><filters><filter val="TRUE"/></filters></filterColumn>"#),
        "{sheet}"
    );
    // eq TRUE is the same one-value list, as Excel writes =TRUE; false, case aside, the others
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:E1"], "filter": [{"column": "Done", "op": "eq", "value": "false"}]}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["2", "4", "6"]), "{done}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!A1:E1"], "filter": [{"column": "Done", "op": "gt", "value": "A"}]}),
    );
    assert_eq!(refused_code(&done), "filter_unmeasured", "{done}");
    let message = done["error"].to_string();
    assert!(message.contains(r#"[\"TRUE\"]"#), "{message}");
}

/// A workbook with the texts under the header `Name` in Sheet1!A1 (`locale` its session's).
fn names(s: &Session, texts: &[&str]) -> (DocId, String) {
    let (id, d) = register(s);
    let mut rows = vec![json!([{"text": "Name"}, {"text": "Kind"}])];
    rows.extend(texts.iter().map(|t| json!([{"text": t}, {"text": "x"}])));
    let done = call(
        s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Sheet1!H1", "rows": rows}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    (id, d)
}

fn filtered(s: &Session, d: &str, filter: Value) -> Value {
    call(
        s,
        "xlsx_format",
        json!({"doc": d, "target": ["Sheet1!H1:I1"], "filter": filter}),
    )
}

#[test]
fn text_is_ordered_as_excel_orders_it() {
    let s = session();
    let (_, d) = names(&s, &["Émile", "Öl", "Nina", "Zoë", "Straße", " Olga"]);
    // n < nina < öl < olga < straße < zoë, the space before Olga aside
    let done = filtered(&s, &d, json!([{"column": "Name", "op": "gt", "value": "n"}]));
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["2"]), "{done}");
    let done = filtered(&s, &d, json!([{"column": "Name", "op": "eq", "value": "stra?e"}]));
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["2:5", "7"]), "{done}");
    let done = filtered(&s, &d, json!([{"column": "Name", "values": ["strasse", "olga"]}]));
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["2:5"]), "{done}");
    assert!(done["data"]["autofilter"].get("unmatched").is_none(), "{done}");
}

#[test]
fn a_comparison_windows_answers_otherwise_is_refused_once_with_the_call_that_works() {
    let s = session();
    let (id, d) = names(&s, &["co-op", "coop", "Jean-Luc", "co-opa", "n", "co-oz", "co-ou"]);
    let before = part(&s, &id, "xl/worksheets/sheet1.xml");
    let done = filtered(&s, &d, json!([{"column": "Name", "op": "gte", "value": "coop"}]));
    assert_eq!(refused_code(&done), "filter_unmeasured", "{done}");
    let said = done.to_string();
    for part in [
        "4 of 7 rows",
        "Sheet1!H2, Sheet1!H5, Sheet1!H7, ...",
        "hyphen",
        r#"\"column\":\"Name\""#,
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert_eq!(part(&s, &id, "xl/worksheets/sheet1.xml"), before);
    // the call it names
    let done = filtered(&s, &d, json!([{"column": "Name", "values": ["co-op", "coop"]}]));
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["4:8"]), "{done}");
    // each cell is compared with the value only: no hyphen decides here
    let done = filtered(&s, &d, json!([{"column": "Name", "op": "lt", "value": "k"}]));
    assert_eq!(done["data"]["autofilter"]["hidden"], json!(["6"]), "{done}");
    // and a row another column leaves out is not asked about
    let done = filtered(
        &s,
        &d,
        json!([{"column": "Name", "op": "gte", "value": "coop"}, {"column": "Kind", "values": ["y"]}]),
    );
    assert_eq!(done["data"]["autofilter"]["hidden_rows"], json!(7), "{done}");
}
