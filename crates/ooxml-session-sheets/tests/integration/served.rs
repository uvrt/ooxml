//! Calculated values as `xlsx_read` serves them, through a session: which cells get one, how
//! it is typed and shown, what the reply says of those not calculated, and what it never says
//! of a cell hidden from the model. Every name and figure is made up.

use crate::common::{call, call_as, opened, read, session, sheet, values};
use ooxml_session::{CallContext, CancelToken, DocKind, Session};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;

const FULL: &str = r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#;

#[test]
fn a_calculated_value_is_typed_and_shown_as_a_saved_one() {
    let s = session();
    let made = [
        "=A1/2",
        "{1}=B1/4",
        "{2}=C1+1",
        "=D1&amp;\" on *time*\"",
        "=A1>1",
        "=A1/0",
    ];
    let made = [&made[..], &["{4}=C1*0+1.5", "{2}=0-5", "=A1/8"]].concat();
    let rows = sheet(&[&["84", "0.5", "46027.25", "12:00"], &made]);
    let d = opened(&s, &[("Stock", rows)], "");
    let more = json!({"formats": true, "formulas": true, "markdown": true});
    let data = read(&s, &d, "Stock!A2:I2", more);
    let row = data["rows"][0].as_array().unwrap();
    assert_eq!(
        row[1],
        json!({"a": "Stock!B2", "v": 0.125, "t": "percent", "formula": true, "cache": "calculated", "format": "0.00%", "f": "B1/4"})
    );
    let fields = ["v", "t", "serial", "issue", "format", "f"];
    let told: Value = row.iter().map(|c| fields.map(|f| c[f].clone()).to_vec()).collect();
    assert_eq!(
        told,
        json!([
            [42, "number", null, null, "General", "A1/2"],
            [0.125, "percent", null, null, "0.00%", "B1/4"],
            ["2026-01-06", "date", 46028.25, null, "m/d/yy", "C1+1"],
            [
                "12:00 on \\*time\\*",
                "text",
                null,
                null,
                "General",
                "D1&\" on *time*\""
            ],
            [true, "bool", null, null, "General", "A1>1"],
            ["#DIV/0!", "error", null, null, "General", "A1/0"],
            ["PT36H0M0S", "time", 1.5, null, "[h]:mm", "C1*0+1.5"],
            [-5, "number", null, "date_out_of_range", "m/d/yy", "0-5"],
            [10.5, "number", null, null, "General", "A1/8"]
        ])
    );
    let calculated = |c: &Value| (&c["formula"], &c["cache"]) == (&json!(true), &json!("calculated"));
    assert!(row.iter().all(calculated), "{row:?}");
    assert!(data.get("not_calculated").is_none(), "{data}");
}

#[test]
fn a_saved_value_stays_until_an_edit_and_then_only_where_it_cannot_be_calculated() {
    let s = session();
    // saved by another program, and wrong; F1 has no saved value and rests on one
    let rows = || sheet(&[&["2", "=A1*10|7", "=B1+1|8", "=NOPE(A1)|9", "=D1+1", "=C1+A1"]]);
    let d = opened(&s, &[("S", rows())], "");
    let data = read(&s, &d, "S!A1:F1", json!({}));
    assert_eq!(values(&data), json!([[2, 7, 8, 9, 10, 10]]));
    let cell = |k: usize| data["rows"][0][k].clone();
    assert_eq!(
        cell(1),
        json!({"a": "S!B1", "v": 7, "t": "number", "formula": true, "cache": "cached_unverified"})
    );
    assert_eq!(
        cell(5),
        json!({"a": "S!F1", "v": 10, "t": "number", "formula": true, "cache": "calculated", "inputs": "cached_unverified"})
    );
    // manual calculation: the same, said as today
    let manual = opened(&s, &[("S", rows())], r#"<calcPr calcId="191029" calcMode="manual"/>"#);
    let row = read(&s, &manual, "S!A1:F1", json!({}))["rows"][0].clone();
    assert_eq!(
        (&row[1]["cache"], &row[5]["inputs"]),
        (&json!("invalidated"), &json!("invalidated"))
    );

    let edit = json!({"doc": d, "cells": [{"address": "S!A1", "number": 3}]});
    assert_eq!(call(&s, "xlsx_set_cells", edit)["ok"], json!(true));
    let data = read(&s, &d, "S!A1:F1", json!({}));
    assert_eq!(values(&data), json!([[3, 30, 31, null, null, 34]]));
    let row = &data["rows"][0];
    assert_eq!(
        row[3],
        json!({"a": "S!D1", "v": null, "t": "blank", "formula": true, "cache": "absent", "issue": "no_cached_value"})
    );
    assert_eq!(
        row[4],
        json!({"a": "S!E1", "v": null, "t": "blank", "formula": true, "cache": "absent", "issue": "no_cached_value"})
    );
    assert_eq!(
        data["not_calculated"],
        json!([{"reason": "unknown_function", "name": "NOPE", "at": "S!D1", "count": 2, "outdated": 1}])
    );
    assert_eq!(call(&s, "undo", json!({"doc": d}))["ok"], json!(true));
    assert_eq!(
        values(&read(&s, &d, "S!A1:F1", json!({}))),
        json!([[2, 7, 8, 9, 10, 10]])
    );
}

/// A session with the table `lines` declared over `Lines!A:D`, its header in row 1.
fn declared(fields: &Value) -> Session {
    let s = session();
    let tables = declarations(&json!({"name": "lines", "sheets": "Lines", "header_row": 1, "fields": fields}));
    let config = SessionConfig {
        tables: Some(tables.unwrap()),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    s
}

/// Lines with a code, a quantity, a formula of it and a text formula; `gap` in the hidden or
/// shown last column of the second.
fn lines(gap: &str) -> String {
    sheet(&[
        &["Code", "Qty", "Double", "Label"],
        &["L-1", "2", "=B2*2", "=\"no: \"&amp;A2"],
        &["L-2", "3", "=B3*2", gap],
        &["L-3", "4", "=NOPE()", "=\"no: \"&amp;A4"],
    ])
}

#[test]
fn every_form_of_a_read_gives_it_and_a_columns_rules_clean_it() {
    let plain = json!([{"column": "A", "id": "code"}, {"column": "B", "id": "qty"}, {"column": "C", "id": "double"},
        {"column": "D", "id": "label", "clean": {"strip": "^no: "}}]);
    let s = declared(&plain);
    let d = opened(&s, &[("Lines", lines("=\"no: \"&amp;A3"))], "");
    for (target, more, expected) in [
        ("Lines!C2", json!({"cells_only": true}), json!([[4]])),
        (
            "Lines!C2:D3",
            json!({"cells_only": true}),
            json!([[4, "no: L-1"], [6, "no: L-2"]]),
        ),
        ("Lines!C2", json!({}), json!([["L-1", 2, 4, "L-1"]])),
        ("Lines!C:C", json!({}), json!([["Double"], [4], [6], [null]])),
        (
            "t:lines",
            json!({}),
            json!([["L-1", 2, 4, "L-1"], ["L-2", 3, 6, "L-2"], ["L-3", 4, null, "L-3"]]),
        ),
        ("t:lines[double]", json!({}), json!([[4], [6], [null]])),
        ("t:lines/L-2/double", json!({"key": "code"}), json!([[6]])),
        (
            "t:lines/#2",
            json!({"columns": ["label", "double"]}),
            json!([["L-2", 6]]),
        ),
    ] {
        let data = read(&s, &d, target, more);
        assert_eq!(values(&data), expected, "{target}: {data}");
    }
    let data = read(&s, &d, "t:lines", json!({}));
    assert_eq!(data["cleaned"]["count"], json!(3), "{data}");
    assert_eq!(
        data["not_calculated"],
        json!([{"reason": "unknown_function", "name": "NOPE", "at": "Lines!C4", "count": 1}])
    );
}

#[test]
fn a_merged_areas_rows_follow_its_first_cells_calculated_value() {
    let s = session();
    let rows = sheet(&[
        &["Group", "Id"],
        &["=1+1|9", "a"],
        &["", "b"],
        &["=NOPE()", "c"],
        &["", "d"],
        &["=3+3", "e"],
    ]);
    let rows = rows + r#"<mergeCells count="2"><mergeCell ref="A2:A3"/><mergeCell ref="A4:A5"/></mergeCells>"#;
    let d = opened(&s, &[("S", rows)], FULL);
    let data = read(&s, &d, "t:S!A1[Group]", json!({}));
    assert_eq!(values(&data), json!([[2], [2], [null], [null], [6]]), "{data}");
    assert_eq!(data["rows"][1][0], json!({"a": "S!A3", "v": 2, "t": "number"}));
    assert_eq!(data["not_calculated"][0]["count"], json!(1));
}

#[test]
fn nothing_is_said_of_a_hidden_cell_not_even_whether_it_is_saved() {
    let hiding = json!([{"column": "A", "id": "code"}, {"column": "B", "id": "qty"},
        {"column": "C", "id": "double"}, {"column": "D", "hidden": true}]);
    let array = |hidden: &str| {
        let rows = format!(
            r#"<row r="6"><c r="C6"><f t="array" ref="C6:D6">B2:C2*1</f><v>1</v></c><c r="D6">{hidden}</c><c r="F6"><f>C6+1</f></c><c r="G6"><f>D2</f></c><c r="H6"><f>SUM(A2:D4)</f></c></row></sheetData>"#
        );
        lines("=NOPE(1)").replace("</sheetData>", &rows)
    };
    let replies = ["<v>5</v>", "", "<f>NOPE(2)</f>"].map(|hidden| {
        let s = declared(&hiding);
        // saved by another program: what an array fills counts as saved
        let d = opened(&s, &[("Lines", array(hidden))], "");
        let mut replies = Vec::new();
        for target in ["Lines!A1:H6", "t:lines", "Lines!D6", "Lines!F6:H6"] {
            replies.push(read(&s, &d, target, json!({"cells_only": !target.starts_with('t')})));
        }
        replies
    });
    assert_eq!(replies[0], replies[1]);
    assert_eq!(replies[0], replies[2]);
    let all = &replies[0][0];
    assert_eq!(all["rows"][1][3], json!({"a": "Lines!D2", "withheld": true}));
    assert_eq!(
        all["not_calculated"],
        json!([
            {"reason": "unknown_function", "name": "NOPE", "at": "Lines!C4", "count": 1},
            {"reason": "unsupported", "name": "array_formula", "at": "Lines!C6", "count": 1},
            {"reason": "withheld", "at": "Lines!G6", "count": 2},
        ])
    );
}

#[test]
fn a_term_only_a_formula_joins_is_told_by_no_value() {
    let s = session();
    let config = SessionConfig {
        tables: Some(declarations(&json!([{"redact": ["Acme", "re:9{3}"], "with": "[x]"}])).unwrap()),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    // a comparison of two pieces shown tells nothing they do not; one that names the term does.
    // A number is as a saved one of its value is, whatever pattern its digits match
    let rows = sheet(&[
        &["Ac", "me", "99", "999"],
        &[
            "=A1&amp;B1",
            "=C1&amp;9",
            "=IF(A2=\"x\",1,0)",
            "=IF(A1&amp;B1=\"x\",1,0)",
            "=IF(A1&amp;B1=\"Acme\",1,0)",
            "=\"no \"&amp;A1",
        ],
        &["=C1*10+9", "=999|999", "{3}=C1*10+9", "{3}999"],
    ]);
    let d = opened(&s, &[("S", rows)], "");
    let data = read(&s, &d, "S!A2:F2", json!({}));
    assert_eq!(values(&data), json!([[null, null, null, 0, null, "no Ac"]]), "{data}");
    let why = &data["not_calculated"];
    assert_eq!(
        (&why[0]["reason"], &why[0]["count"]),
        (&json!("withheld"), &json!(4)),
        "{data}"
    );
    let data = read(&s, &d, "S!A3:D3", json!({}));
    let shown = |c: usize| {
        let cell = &data["rows"][0][c];
        (
            cell["v"].clone(),
            cell["t"].clone(),
            cell["text"].clone(),
            cell["shown"].clone(),
        )
    };
    assert_eq!(shown(0), shown(1), "{data}");
    assert_eq!(shown(2), shown(3), "{data}");
}

#[test]
fn many_reasons_keep_to_a_quarter_of_the_page_and_are_counted() {
    let s = session();
    let names = |r: usize| (0..6).map(|c| format!("=MADE.UP.{r}.{c}(1)")).collect::<Vec<_>>();
    let made: Vec<Vec<String>> = (1..=40).map(names).collect();
    let made: Vec<Vec<&str>> = made.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let rows: Vec<&[&str]> = made.iter().map(Vec::as_slice).collect();
    let d = opened(&s, &[("S", sheet(&rows))], "");
    for chars in [1_000, 3_000, 24_000] {
        let (mut cursor, mut seen) = (Value::Null, 0);
        loop {
            let mut arguments = json!({"doc": d, "target": "S!A1:F40", "max_chars": chars});
            if !cursor.is_null() {
                arguments["cursor"] = cursor;
            }
            let reply = call(&s, "xlsx_read", arguments);
            let data = &reply["data"];
            assert!(data.to_string().chars().count() <= chars, "{chars}: {data}");
            let cells = data["rows"].to_string().matches("\"a\":").count();
            let listed = data["not_calculated"].as_array().map_or(0, Vec::len);
            assert!(listed <= 10 && (listed == cells.min(10) || chars < 24_000), "{listed}");
            let cut = data["cut"]["not_calculated"].as_u64().unwrap_or(0);
            assert_eq!(listed + usize::try_from(cut).unwrap(), cells);
            seen += cells;
            cursor = reply["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        assert_eq!(seen, 240, "{chars}");
    }
}

#[test]
fn a_cancelled_read_ends_in_its_error() {
    let s = session();
    let d = opened(&s, &[("S", sheet(&[&["1", "=A1+1"]]))], "");
    let token = CancelToken::new();
    token.cancel();
    let context = CallContext {
        cancel: Some(Arc::new(token)),
        ..CallContext::default()
    };
    let reply = call_as(&s, "xlsx_read", json!({"doc": d, "target": "S!A1:B1"}), &context);
    assert_eq!(
        (&reply["ok"], &reply["error"]["code"]),
        (&json!(false), &json!("timeout")),
        "{reply}"
    );
    assert_eq!(values(&read(&s, &d, "S!A1:B1", json!({}))), json!([[1, 2]]));
}
