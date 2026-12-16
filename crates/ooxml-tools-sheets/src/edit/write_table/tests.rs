//! `xlsx_write_table`'s cells as 0.1's `_cell` reads them.

use super::{cell_of, rows_of, Given};
use crate::args::{CellIn, TableRows};
use serde_json::{json, Value};

/// The cells of `rows` as the typed field takes them.
fn taken(rows: &Value) -> TableRows {
    TableRows::of_value(rows).unwrap_or_default()
}

/// One cell as taken.
fn cell(given: Value) -> CellIn {
    taken(&json!([[given]])).rows()[0][0].clone()
}

#[test]
fn a_cell_is_one_value_or_a_blank() {
    assert_eq!(cell_of(&cell(json!({}))).ok(), Some(None));
    assert_eq!(cell_of(&cell(json!({"blank": true}))).ok(), Some(None));
    assert_eq!(cell_of(&cell(json!({"text": ""}))).ok(), Some(None));
    assert_eq!(
        cell_of(&cell(json!({"text": "a", "blank": false}))).ok(),
        Some(Some(Given::Text("a".into())))
    );
    assert_eq!(
        cell_of(&cell(json!({"number": 2}))).ok(),
        Some(Some(Given::Number(2.0)))
    );
    assert_eq!(
        cell_of(&cell(json!({"number": 9_007_199_254_740_993_u64}))).ok(),
        Some(Some(Given::Inexact))
    );
    assert_eq!(
        cell_of(&cell(json!({"date": "2026-01-05"}))).ok(),
        Some(Some(Given::Date("2026-01-05".into(), None)))
    );
    let two = cell_of(&cell(json!({"text": "a", "blank": true})))
        .err()
        .map(|e| e.message().to_owned());
    assert_eq!(
        two.as_deref(),
        Some("give one of text, number, bool, date, formula, blank, markdown (2 given)")
    );
}

#[test]
fn a_refused_cell_names_its_place() {
    let rows = taken(&json!([[{"text": "a"}], [{}, {"bool": true, "number": 1}]]));
    let error = rows_of(Some(&rows)).err();
    assert_eq!(error.as_ref().and_then(|e| e.field()), Some("rows[1][1]"));
    assert_eq!(rows_of(None).ok().map(|r| r.len()), Some(0));
}
