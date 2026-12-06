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
    let done = call(
        s,
        "xlsx_set_cells",
        json!({"doc": doc, "cells": [{"address": address, "number": number}]}),
    );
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
    let empty = shown(&s, &d, "Stock!K3");
    // the first write invalidates the calculation (the workbook part, the chain): shared
    write(&s, &d, "Stock!K2", 2);
    let two = shown(&s, &d, "Stock!K2");
    write(&s, &d, "Stock!K3", 3);
    write(&s, &d, "Totals!K2", 4);
    let totals = shown(&s, &d, "Totals!K2");
    let undone = call(&s, "undo", json!({"doc": d, "scope": "Stock"}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(shown(&s, &d, "Stock!K3"), empty);
    assert_eq!(
        (shown(&s, &d, "Stock!K2"), shown(&s, &d, "Totals!K2")),
        (two, totals.clone())
    );
    // Stock's next latest change also changed the parts every sheet shares: entangled
    let again = call(&s, "undo", json!({"doc": d, "scope": "Stock"}));
    assert_eq!(again["error"]["code"], json!("entangled"), "{again}");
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

/// A sheet Stock whose Excel table's header row is row 1.
const TABLE_BOOK: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/026bcf8aac56258c170a1153b46297f22da9d8ecf02421e211d27bee5890b701.xlsx");

#[test]
fn a_tables_header_is_refused_with_the_read_of_it_as_way_out_and_nothing_changes() {
    // 0.1's guard (cells.py _guards): a header's text is its column's name, which no
    // set_cells write renames; a tool that renames a table column is a Phase 5+ candidate
    let s = session();
    let id = s.open(Arc::from(TABLE_BOOK), DocKind::Xlsx, "table.xlsx").unwrap();
    let d = id.to_string();
    let before = shown(&s, &d, "Stock!A1");
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Stock!A1", "text": "Renamed"}]}),
    );
    assert_eq!(done["ok"], json!(false), "{done}");
    assert_eq!(done["error"]["details"]["code"], json!("table_header"), "{done}");
    assert_eq!(done["error"]["try_call"]["tool"], json!("xlsx_read"), "{done}");
    assert_eq!(
        done["error"]["try_call"]["arguments"]["target"],
        json!("Stock!A1"),
        "{done}"
    );
    assert_eq!(shown(&s, &d, "Stock!A1"), before);
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
}

/// Stock (an Excel table, C5 a formula), Notes (protected, no cell unlocked) and Returns.
const PROTECTED_BOOK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/af8d00178e71aa7ca550852fb14aeb923fc1217c5440b44fd2c650fa0b6cc2a8.xlsx"
);

fn refused_code(done: &Value) -> &str {
    assert_eq!(done["ok"], json!(false), "{done}");
    done["error"]["details"]["code"].as_str().unwrap_or_default()
}

#[test]
fn a_protected_sheets_locked_cells_are_refused_with_its_unlocked_cells_and_the_way_out() {
    // measured: Excel leaves a locked cell of a protected sheet as it is (protection-excel.json)
    let s = session();
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let done = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": "Returns!B3", "number": 1}, {"address": "Notes!C3", "number": 1}]}),
    );
    assert_eq!(refused_code(&done), "protected");
    let message = done["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("(sheet Notes's sheetProtection): only unlocked cells are written; it has no unlocked cells"),
        "{message}"
    );
    assert!(message.ends_with("(Notes!C3)"), "{message}");
    assert_eq!(
        done["error"]["try_call"]["arguments"]["target"],
        json!("Notes!C3"),
        "{done}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
}

#[test]
fn the_hosts_write_policy_refuses_cells_and_formulas_outside_it() {
    use ooxml_tools_sheets::config::{policy, SessionConfig};
    let s = session();
    let config = SessionConfig {
        tables: None,
        policies: vec![
            policy(&json!({"cells": ["Stock!C2:C5", "Returns!"], "formulas": false})).unwrap(),
            policy(&json!({"cells": ["Stock!C:C"], "replace_formulas": false})).unwrap(),
        ],
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    let id = s.open(Arc::from(PROTECTED_BOOK), DocKind::Xlsx, "book.xlsx").unwrap();
    let d = id.to_string();
    let set = |cell: Value| call(&s, "xlsx_set_cells", json!({"doc": d, "cells": [cell]}));
    // narrowed: Returns is in the first policy only
    assert_eq!(
        refused_code(&set(json!({"address": "Returns!B3", "number": 1}))),
        "not_writable"
    );
    assert_eq!(
        refused_code(&set(json!({"address": "Stock!B3", "text": "x"}))),
        "not_writable"
    );
    assert_eq!(
        refused_code(&set(json!({"address": "Stock!C3", "formula": "=1+1"}))),
        "formulas_not_allowed"
    );
    let over = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "replace_formulas": true, "cells": [{"address": "Stock!C5", "number": 1}]}),
    );
    assert_eq!(refused_code(&over), "formulas_not_allowed");
    assert!(
        over["error"]["message"]
            .as_str()
            .unwrap()
            .contains("the policy writes over none"),
        "{over}"
    );
    assert_eq!(s.snapshot(&id).unwrap().number(), 0);
    write(&s, &d, "Stock!C3", 7);
    assert_eq!(s.snapshot(&id).unwrap().number(), 1);
}
