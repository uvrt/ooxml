//! Workbook edits through a session end to end: `xlsx_set_cells` served, undone and redone,
//! and undone by sheet (`undo`'s `scope`, the workbook's SheetScopes).

use crate::common::{call, session};
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

/// Three sheets: Stock (sheet1), Lists (sheet2, hidden) and Totals (sheet3).
const BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/155bae52529c383e3182a1a898c210ce41dc51474bfa5569ae81b2a9841f3841.xlsx"
);

fn write(s: &ooxml_session::Session, doc: &str, address: &str, number: i64) {
    let done = call(s, "xlsx_set_cells", json!({"doc": doc, "cells": [{"address": address, "number": number}]}));
    assert_eq!(done["ok"], json!(true), "{done}");
}

fn shown(s: &ooxml_session::Session, doc: &str, address: &str) -> Value {
    let read = call(s, "xlsx_read", json!({"doc": doc, "target": address}));
    assert_eq!(read["ok"], json!(true), "{read}");
    read["data"].clone()
}

#[test]
fn set_cells_edits_are_undone_and_redone_in_order() {
    let s = session();
    let d = s.open(Arc::from(BOOK), DocKind::Xlsx, "book.xlsx").unwrap().to_string();
    let empty = shown(&s, &d, "Stock!K2");
    write(&s, &d, "Stock!K2", 2);
    write(&s, &d, "Totals!K2", 3);
    let (stock, totals) = (shown(&s, &d, "Stock!K2"), shown(&s, &d, "Totals!K2"));
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_ne!(shown(&s, &d, "Totals!K2"), totals);
    assert_eq!(shown(&s, &d, "Stock!K2"), stock);
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(shown(&s, &d, "Stock!K2"), empty);
    let redone = call(&s, "undo", json!({"doc": d, "redo": true, "steps": 2}));
    assert_eq!(redone["ok"], json!(true), "{redone}");
    assert_eq!((shown(&s, &d, "Stock!K2"), shown(&s, &d, "Totals!K2")), (stock, totals));
}

#[test]
fn a_sheets_changes_are_undone_from_under_a_later_change_to_another_sheet() {
    let s = session();
    let d = s.open(Arc::from(BOOK), DocKind::Xlsx, "book.xlsx").unwrap().to_string();
    let empty = shown(&s, &d, "Stock!K2");
    write(&s, &d, "Stock!K2", 2);
    write(&s, &d, "Totals!K2", 3);
    let totals = shown(&s, &d, "Totals!K2");
    let undone = call(&s, "undo", json!({"doc": d, "scope": "Stock"}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(shown(&s, &d, "Stock!K2"), empty);
    assert_eq!(shown(&s, &d, "Totals!K2"), totals);
    // nothing of Stock's left to take: refused, nothing changed
    let again = call(&s, "undo", json!({"doc": d, "scope": "Stock"}));
    assert_eq!(again["ok"], json!(false), "{again}");
    assert_eq!(shown(&s, &d, "Totals!K2"), totals);
    let unknown = call(&s, "undo", json!({"doc": d, "scope": "Nope"}));
    assert_eq!(unknown["ok"], json!(false), "{unknown}");
}

#[test]
fn undo_takes_a_sheet_scope_described_for_workbooks() {
    let s = session();
    let spec = s.registry().undo_spec();
    let scope = spec.arguments.property("scope").unwrap();
    assert_eq!(scope.intent.kinds, vec!["xlsx".to_owned()]);
    assert_eq!(
        scope.schema.description.as_deref(),
        Some("A sheet's (Sales) changes only. Default: the latest, anywhere.")
    );
}
