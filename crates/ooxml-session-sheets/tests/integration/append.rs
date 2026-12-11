//! `xlsx_write_table` at `t:<table>`: rows appended to a table as 0.1.43 appends them, on a
//! made-up `Orders` table (A1:D5, a totals row, its `Total` column calculated, C4 formatted).

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::{DocId, DocKind, Session};
use serde_json::{json, Value};
use std::sync::Arc;

/// `Orders` over A1:D5: a header, three data rows, a totals row (SUBTOTAL), `Total` calculated
/// (`Orders[[#This Row],[Qty]]*Orders[[#This Row],[Price]]`), C4 a date format; F1 sums it.
const ORDERS: &[u8] = include_bytes!("../data/append-orders.xlsx");
const SHEET: &str = "xl/worksheets/sheet1.xml";
const TABLE: &str = "xl/tables/table1.xml";

/// `ORDERS` with each `(part, from, to)` text replaced once, opened in a new session.
fn opened(edits: &[(&str, &str, &str)]) -> (Session, DocId) {
    let mut package = Package::open(Arc::from(ORDERS), &Limits::default()).unwrap();
    for (part, from, to) in edits {
        let text = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        assert!(text.contains(from), "{part} lacks {from}");
        package = package.with_bytes(part, Arc::from(text.replacen(from, to, 1).into_bytes()));
    }
    let bytes = package.save().unwrap();
    let s = session();
    let id = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "orders.xlsx")
        .unwrap();
    (s, id)
}

fn append(s: &Session, d: &DocId, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["doc"] = json!(d.to_string());
    call(s, "xlsx_write_table", arguments)
}

/// The head version's `part`, as text.
fn part(s: &Session, d: &DocId, part: &str) -> String {
    String::from_utf8(s.snapshot(d).unwrap().package().read(part).unwrap().unwrap().to_vec()).unwrap()
}

/// The workbook as saved, kept for Excel to open (excel/probes/round61_written_probe.py).
fn keep(bytes: &[u8], name: &str) {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("r61-append-{name}.xlsx"));
    std::fs::write(path, bytes).unwrap();
}

/// The refusal's code, field and addresses.
fn refused(done: &Value) -> (String, String, Value) {
    assert_eq!(done["ok"], json!(false), "{done}");
    let e = &done["error"];
    (
        e["details"]["code"]
            .as_str()
            .unwrap_or(e["code"].as_str().unwrap())
            .to_owned(),
        e["field"].as_str().unwrap_or_default().to_owned(),
        e["details"]["addresses"].clone(),
    )
}

#[test]
fn rows_appended_grow_the_table_fill_its_calculated_column_and_move_its_totals_row() {
    let (s, d) = opened(&[]);
    let before = s.snapshot(&d).unwrap().package().save().unwrap();
    let rows = json!([[{"text": "Chair"}, {"number": 2}, {"number": 20}], [{"text": "Shelf"}, {}, {"number": 35.5}]]);
    let done = append(&s, &d, json!({"at": "t:orders", "rows": rows, "headers": ["x"]}));
    assert_eq!(done["ok"], json!(true), "{done}");
    let data = &done["data"];
    assert_eq!(
        [
            &data["range"],
            &data["table"],
            &data["table_range"],
            &data["totals"],
            &data["filled"]
        ],
        [
            &json!("Orders!A5:D6"),
            &json!("Orders"),
            &json!("Orders!A1:D7"),
            &json!("Orders!A7:D7"),
            &json!(["Total"])
        ]
    );
    assert_eq!(done["summary"], json!("Appended 2 row(s) to Orders: Orders!A5:D6"));
    assert_eq!(
        done["warnings"],
        json!(["headers ignored: the table's columns name its cells"])
    );
    let table = part(&s, &d, TABLE);
    assert!(
        table.contains(r#"ref="A1:D7""#) && table.contains(r#"<autoFilter ref="A1:D6"/>"#),
        "{table}"
    );
    let sheet = part(&s, &d, SHEET);
    assert!(
        sheet.contains(r#"<c r="D7"><f>SUBTOTAL(109,Orders[Total])</f>"#),
        "{sheet}"
    );
    assert!(
        sheet.contains(r#"<c r="A7" t="s">"#),
        "the totals label moved down: {sheet}"
    );
    assert!(
        sheet.contains(r#"<c r="D5"><f>Orders[[#This Row],[Qty]]*Orders[[#This Row],[Price]]</f>"#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"<c r="C5" s="1">"#), "the format above: {sheet}");
    keep(&s.snapshot(&d).unwrap().package().save().unwrap(), "totals");
    assert_eq!(call(&s, "undo", json!({"doc": d.to_string()}))["ok"], json!(true));
    assert_eq!(s.snapshot(&d).unwrap().package().save().unwrap(), before);
}

#[test]
fn what_lies_below_or_refers_to_the_totals_row_is_refused_with_nothing_changed() {
    let row = json!([[{"text": "Chair"}, {"number": 2}, {"number": 20}]]);
    let two = json!([[{"text": "Chair"}], [{"text": "Shelf"}]]);
    let note = r#"<row r="7"><c r="B7"><v>1</v></c></row></sheetData>"#;
    let (s, d) = opened(&[(SHEET, "</sheetData>", note)]);
    let done = append(&s, &d, json!({"at": "t:Orders", "rows": two}));
    assert_eq!(refused(&done), ("not_empty".into(), "at".into(), json!(["Orders!B7"])));
    assert_eq!(
        append(&s, &d, json!({"at": "t:Orders", "rows": row}))["ok"],
        json!(true)
    );

    let by_address = r#"<c r="F1"><f>D5*2</f><v>1</v></c>"#;
    let (s, d) = opened(&[(
        SHEET,
        r#"<c r="F1"><f>SUM(Orders[Total])</f><v>146.5</v></c>"#,
        by_address,
    )]);
    let done = append(&s, &d, json!({"at": "t:Orders", "rows": row}));
    assert_eq!(
        refused(&done),
        ("totals_referenced".into(), "rows".into(), json!(["Orders!F1"]))
    );
    let message = done["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("something refers to the table's totals row by address"),
        "{message}"
    );
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);

    let whole = r#"<c r="F1"><f>SUM(D:D)</f><v>1</v></c>"#;
    let (s, d) = opened(&[(SHEET, r#"<c r="F1"><f>SUM(Orders[Total])</f><v>146.5</v></c>"#, whole)]);
    assert_eq!(
        append(&s, &d, json!({"at": "t:Orders", "rows": row}))["ok"],
        json!(true),
        "a whole column follows"
    );

    let protection = r#"</sheetData><sheetProtection sheet="1"/>"#;
    let (s, d) = opened(&[(SHEET, "</sheetData>", protection)]);
    let done = append(&s, &d, json!({"at": "t:Orders", "rows": row}));
    assert_eq!(
        refused(&done),
        ("protected".into(), "rows".into(), json!(["Orders!A1:D5"]))
    );
    assert_eq!(
        done["error"]["try_call"]["arguments"]["at"],
        json!("Orders!A6"),
        "{done}"
    );
}

#[test]
fn a_target_or_rows_that_name_no_append_are_refused_in_01s_words() {
    let (s, d) = opened(&[]);
    let done = append(&s, &d, json!({"at": "t:Nope", "rows": [[{"text": "a"}]]}));
    assert_eq!(refused(&done), ("bad_address".into(), "at".into(), json!(["t:Nope"])));
    let message = done["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("no table 'Nope'; the tables are ['Orders']"),
        "{message}"
    );
    let wide = json!([[{"text": "a"}, {"text": "b"}, {"text": "c"}, {"text": "d"}, {"text": "e"}]]);
    let done = append(&s, &d, json!({"at": "t:Orders", "rows": wide}));
    assert_eq!(refused(&done), ("bad_value".into(), "rows".into(), json!(["rows[0]"])));
    let done = append(&s, &d, json!({"at": "t:Orders", "rows": []}));
    assert_eq!(refused(&done), ("bad_value".into(), "rows".into(), json!(["t:Orders"])));
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
}

/// Made-up row `n` of `Orders`' three given columns: an item, a quantity and a price.
fn order(n: usize) -> Value {
    json!([{"text": format!("Item {n}")}, {"number": n % 7}, {"number": n as f64 / 4.0}])
}

/// Undo stays exact across many appends (r61-append): the versions now share their rows'
/// chunks, so each one undo brings back must still save as it was saved.
#[test]
fn undo_and_redo_of_many_appends_bring_back_each_version_exactly() {
    let (s, d) = opened(&[]);
    let saved = |s: &Session| s.save(&d).unwrap();
    let mut versions = vec![saved(&s)];
    let appends = 12;
    for n in 0..appends {
        let rows: Vec<Value> = (n * 40..n * 40 + 40).map(order).collect();
        let done = append(&s, &d, json!({"at": "t:Orders", "rows": rows}));
        assert_eq!(done["ok"], json!(true), "{done}");
        versions.push(saved(&s));
    }
    keep(&versions[appends], "many");
    let undo = |s: &Session, redo: bool| {
        let done = call(s, "undo", json!({"doc": d.to_string(), "redo": redo}));
        assert_eq!(done["ok"], json!(true), "{done}");
    };
    for k in 1..=5 {
        undo(&s, false);
        assert!(saved(&s) == versions[appends - k], "undo {k}");
    }
    undo(&s, true);
    assert!(saved(&s) == versions[appends - 4], "redo");
    // a plain cell edit between appends, and undo back across it
    let base = saved(&s);
    let set = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d.to_string(), "cells": [{"address": "Orders!H1", "number": 5}]}),
    );
    assert_eq!(set["ok"], json!(true), "{set}");
    let edited = saved(&s);
    let rows: Vec<Value> = (900..940).map(order).collect();
    assert_eq!(
        append(&s, &d, json!({"at": "t:Orders", "rows": rows}))["ok"],
        json!(true)
    );
    undo(&s, false);
    assert!(saved(&s) == edited, "the append undone");
    undo(&s, false);
    assert!(saved(&s) == base, "the cell edit undone");
    undo(&s, false);
    assert!(saved(&s) == versions[appends - 5], "an append before it undone");
}
