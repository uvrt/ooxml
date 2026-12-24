//! Where a table's rows end: at the first row holding neither a value nor a formula, declared or
//! detected, so that a table has the same rows before its workbook's formulas are calculated and
//! after. Every name and figure is made up.

use crate::common::{call, parts, session, sheet, zipped, KEPT};
use ooxml_session::{DocKind, Session, SessionError};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;

const HEAD: &[&str] = &["Code", "Qty"];
const A: &[&str] = &["a", "1"];
/// Formulas, each with the value a program saves of it.
const FORMULAS: &[&str] = &["=\"k\"&amp;ROW()|k3", "=ROW()+1|4"];
/// Filled down below the data: calculated to an empty text (`@@`).
const FILLED: &[&str] = &["=IF(D9=\"\",\"\",D9)|@@", "=IF(D9=\"\",\"\",1)|@@"];
/// Cells with a style and nothing else.
const NONE: &[&str] = &["{2}@", "{2}@"];

/// A session with `lines` declared over the sheet `S` (`None`: nothing declared).
fn declaring(more: Option<Value>) -> Session {
    let s = session();
    if let Some(Value::Object(more)) = more {
        let mut table = json!({"name": "lines", "sheets": "S", "header_row": 1, "columns": "A:B"});
        table.as_object_mut().unwrap().extend(more);
        let tables = Some(declarations(&table).unwrap());
        let policies = Vec::new();
        s.format_settings()
            .set(DocKind::Xlsx, Arc::new(SessionConfig { tables, policies }));
    }
    s
}

/// `rows`, each formula with its saved value.
fn valued(rows: &[&[&str]], calc: &str) -> Vec<u8> {
    let styled = r#" t="inlineStr"><is><t>@</t></is></c>"#;
    let sheet = sheet(rows).replace(styled, "/>").replace("<v>@@</v>", "<v></v>");
    zipped(parts(&[("S", sheet)], calc))
}

/// `rows`, no formula with a saved value.
fn made<'a>(rows: &[&[&'a str]], calc: &str) -> Vec<u8> {
    let bare = |row: &&[&'a str]| -> Vec<&'a str> { row.iter().map(|c| c.split('|').next().unwrap()).collect() };
    let rows: Vec<Vec<&str>> = rows.iter().map(bare).collect();
    valued(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>(), calc)
}

/// The regions `describe` lists of `bytes`: each one's address, cells, rows and flags.
fn regions(more: Option<Value>, bytes: Vec<u8>) -> Value {
    let s = declaring(more);
    let d = s.open(Arc::from(bytes), DocKind::Xlsx, "made-up.xlsx").unwrap();
    let reply = call(&s, "describe", json!({"doc": d.to_string()}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let of = |r: &Value| json!([r["address"], r["range"], r["rows"], r["flags"]]);
    reply["data"]["regions"].as_array().unwrap().iter().map(of).collect()
}

/// `bytes` as a session saves them after an edit away from the table.
fn saved(bytes: Vec<u8>) -> Vec<u8> {
    let s = session();
    let d = s.open(Arc::from(bytes), DocKind::Xlsx, "made-up.xlsx").unwrap();
    let cells = json!([{"address": "S!H1", "text": "x"}]);
    let done = call(&s, "xlsx_set_cells", json!({"doc": d.to_string(), "cells": cells}));
    assert_eq!(done["ok"], json!(true), "{done}");
    s.save(&d).unwrap()
}

#[test]
fn a_table_has_the_same_rows_before_its_formulas_have_values_and_after() {
    let cases: &[(&[&[&str]], &str, u32)] = &[
        (&[HEAD, FORMULAS, FORMULAS, FORMULAS], "S!A1:B4", 3),
        (&[HEAD, A, FORMULAS, A], "S!A1:B4", 3),
        (&[HEAD, A, FORMULAS], "S!A1:B3", 2),
        (&[HEAD, A, FILLED, FILLED], "S!A1:B4", 3),
        (&[HEAD, A, FILLED, A], "S!A1:B4", 3),
        (&[HEAD, A, &["", "=SUM(B2:B2)|1"]], "S!A1:B3", 2),
        // a cell with a style alone holds nothing
        (&[HEAD, A, NONE, NONE], "S!A1:B2", 1),
    ];
    for (rows, range, count) in cases {
        for (more, address) in [
            (Some(json!({})), "t:lines"),
            (Some(json!({"capacity": 6})), "t:lines"),
            (None, "t:S!A1"),
        ] {
            let expected = json!([[address, range, count, null]]);
            for bytes in [
                made(rows, ""),
                saved(made(rows, "")),
                valued(rows, ""),
                valued(rows, KEPT),
            ] {
                assert_eq!(regions(more.clone(), bytes), expected, "{rows:?} {more:?}");
            }
        }
    }
}

#[test]
fn saved_values_stay_and_what_lies_below_the_end_is_said_where_only_formulas_are() {
    // another program's file, and one Excel saved last: a value and a formula without one beside it
    for calc in ["", KEPT] {
        let rows: &[&[&str]] = &[HEAD, A, &["=\"k\"&amp;1|k1", "=1+1|2"], &["=\"k\"&amp;2", "=1+2"]];
        assert_eq!(
            regions(None, valued(rows, calc)),
            json!([["t:S!A1", "S!A1:B4", 3, null]])
        );
    }
    let gap: &[&[&str]] = &[HEAD, A, NONE, FORMULAS];
    let flags = json!([{"code": "rows_below", "address": "S!A4"}]);
    let found = regions(Some(json!({})), made(gap, ""));
    assert_eq!(found[0], json!(["t:lines", "S!A1:B2", 1, flags]));
    // a formula in a column hidden from the model is a row's, and not told of below the end
    let hides = || Some(json!({"fields": [{"column": "A"}, {"column": "B", "hidden": true}]}));
    let found = regions(hides(), made(&[HEAD, A, &["", "=1+1"]], ""));
    assert_eq!(found[0][2], json!(2), "{found}");
    let found = regions(hides(), made(&[HEAD, A, NONE, &["", "=1+1"]], ""));
    assert_eq!((&found[0][2], &found[0][3]), (&json!(1), &Value::Null), "{found}");
}

#[test]
fn rows_of_formulas_without_a_key_are_refused_and_the_way_to_leave_them_out_said() {
    let total: &[&str] = &["", "=SUM(B2:B3)|3"];
    let refused = |more: Value, bytes: Vec<u8>| {
        let mut table = json!({"key": "Code"});
        table.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        match declaring(Some(table)).open(Arc::from(bytes), DocKind::Xlsx, "made-up.xlsx") {
            Err(SessionError::Refused(error)) => {
                let error = error.to_json();
                assert_eq!(error["details"]["code"], json!("no_key"));
                let said = error["message"].as_str().unwrap();
                Some(said.split_once("the first at ").unwrap().1.to_owned())
            }
            Err(other) => panic!("{other:?}"),
            Ok(_) => None,
        }
    };
    let rows: &[&[&str]] = &[HEAD, A, &["b", "2"], total];
    let said = "S!A4; 1 of these rows hold only formulas; if the last of them are no data rows, last_row: 3";
    for bytes in [made(rows, ""), saved(made(rows, "")), valued(rows, KEPT)] {
        assert_eq!(
            refused(json!({}), bytes.clone()),
            Some(format!("{said} leaves them out"))
        );
        let more = json!({"capacity": 6});
        let instead = format!("{said} in place of capacity leaves them out");
        assert_eq!(refused(more, bytes.clone()), Some(instead));
        assert_eq!(refused(json!({"last_row": 3}), bytes.clone()), None);
        // a header found by its text takes no last_row
        let more = json!({"header_row": {"match": ["Code", "Qty"]}});
        assert_eq!(
            refused(more, bytes),
            Some("S!A4; 1 of these rows hold only formulas".into())
        );
    }
    // keys calculated to an empty text, and such a row between others
    let filled: &[&[&str]] = &[HEAD, total, A, FILLED, FILLED];
    assert_eq!(
        refused(json!({}), made(filled, "")),
        Some(
            "S!A2; 2 of these 3 cells have a calculated value; 3 of these rows hold only formulas; if the last \
             of them are no data rows, last_row: 3 leaves them out"
                .into()
        )
    );
    // a row with a value typed in is no such row
    let typed: &[&[&str]] = &[HEAD, A, &["", "5"]];
    assert_eq!(refused(json!({}), made(typed, "")), Some("S!A3".into()));
}
