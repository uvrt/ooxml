//! `xlsx_set_cells` of a few cells into a large made-up sheet (efficiency step E3): the
//! sheet's tree is never built, neither of the version written to nor of the version made,
//! and the next call writes on from the rows the first one left; what is saved is what the
//! same calls save where the sheet is read as a tree.

use crate::common::{call, session};
use ooxml_opc::{Package, PartVersion};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_sheets::{NewBook, NewCell, NewValue};
use serde_json::{json, Value};
use std::sync::Arc;

const PART: &str = "xl/worksheets/sheet1.xml";

/// The ledger's rows: 20,000 cells.
const ROWS: u32 = 2_000;

/// A made-up ledger of `rows` rows of 10 cells: texts and numbers.
fn book(rows: u32) -> Vec<u8> {
    let rows = (1..=rows)
        .map(|r| {
            let cells = (1..=10)
                .map(|column| NewCell {
                    column,
                    value: if column % 2 == 0 {
                        NewValue::Number(f64::from(r * column))
                    } else {
                        NewValue::Text(format!("item{}", (r + column) % 97))
                    },
                    style: 0,
                })
                .collect();
            (r, cells)
        })
        .collect();
    NewBook {
        sheet: "Data".into(),
        rows,
        dimension: String::new(),
        formats: Vec::new(),
    }
    .write()
    .unwrap()
}

fn package(s: &Session, d: &DocId) -> Package {
    s.snapshot(d).unwrap().package().clone()
}

fn set(s: &Session, d: &DocId, cells: Value) -> Value {
    let done = call(s, "xlsx_set_cells", json!({"doc": d.to_string(), "cells": cells}));
    assert_eq!(done["ok"], json!(true), "{done}");
    done
}

/// A hundred cells: numbers and texts over existing rows, new cells past the last column and
/// new rows past the last row.
fn hundred(round: u32) -> Value {
    let cells: Vec<Value> = (0..100u32)
        .map(|i| {
            let row = 1 + (i * 397 + round * 13) % ROWS;
            match i % 4 {
                0 => json!({"address": format!("Data!B{row}"), "number": i}),
                1 => json!({"address": format!("Data!C{row}"), "text": format!("made-up {round} {i}")}),
                2 => json!({"address": format!("Data!L{row}"), "number": f64::from(i) / 4.0}),
                _ => json!({"address": format!("Data!A{}", ROWS + i + round * 100), "text": "new row"}),
            }
        })
        .collect();
    Value::Array(cells)
}

#[test]
fn a_few_cells_set_in_a_large_sheet_never_build_its_tree() {
    let bytes = book(ROWS);
    let s = session();
    let d = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "ledger.xlsx")
        .unwrap();
    let opened = package(&s, &d);
    // a whole read first: its facts are carried to the version the write makes
    let read = call(&s, "xlsx_read", json!({"doc": d.to_string(), "target": "Data!A1:J40"}));
    assert_eq!(read["ok"], json!(true), "{read}");
    set(
        &s,
        &d,
        json!([{"address": "Data!B2", "number": 7}, {"address": "Data!L3", "text": "x"}]),
    );
    for round in 0..3 {
        set(&s, &d, hundred(round));
    }
    let made = package(&s, &d);
    assert!(matches!(made.part(PART), Some(PartVersion::Pieces(_))));
    assert!(!opened.holds_tree(PART), "the opened sheet's tree was built");
    assert!(!made.holds_tree(PART), "the written sheet's tree was built");
    let saved = s.save(&d).unwrap();

    // the same calls where the opened version holds the sheet's tree save the same bytes
    let t = session();
    let e = t
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "ledger.xlsx")
        .unwrap();
    package(&t, &e).tree(PART).unwrap();
    assert!(package(&t, &e).holds_tree(PART));
    let read = call(&t, "xlsx_read", json!({"doc": e.to_string(), "target": "Data!A1:J40"}));
    assert_eq!(read["ok"], json!(true), "{read}");
    set(
        &t,
        &e,
        json!([{"address": "Data!B2", "number": 7}, {"address": "Data!L3", "text": "x"}]),
    );
    for round in 0..3 {
        set(&t, &e, hundred(round));
    }
    assert!(matches!(package(&t, &e).part(PART), Some(PartVersion::Tree(_))));
    assert_eq!(saved, t.save(&e).unwrap());
}

/// The reads of a version: cells across the old and the new rows, the book described, a
/// text found.
fn reads(s: &Session, d: &DocId) -> Vec<Value> {
    let doc = d.to_string();
    let asks = [
        ("xlsx_read", json!({"doc": doc, "target": "Data!A1:L60"})),
        ("xlsx_read", json!({"doc": doc, "target": "Data!A1950:L2400"})),
        ("describe", json!({"doc": doc})),
        ("find_text", json!({"doc": doc, "text": "made-up 2"})),
    ];
    asks.into_iter()
        .map(|(tool, arguments)| {
            let answer = call(s, tool, arguments);
            assert_eq!(answer["ok"], json!(true), "{tool}: {answer}");
            answer
        })
        .collect()
}

/// The calls of [`a_few_cells_set_in_a_large_sheet_never_build_its_tree`] and then reads, one
/// more write and the reads again: the version each read saw, the answers, and the save.
fn written_and_read(as_tree: bool) -> (Vec<Package>, Vec<Value>, Vec<u8>) {
    let bytes = book(ROWS);
    let s = session();
    let d = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "ledger.xlsx")
        .unwrap();
    if as_tree {
        package(&s, &d).tree(PART).unwrap();
    }
    set(
        &s,
        &d,
        json!([{"address": "Data!B2", "number": 7}, {"address": "Data!L3", "text": "x"}]),
    );
    let mut versions = Vec::new();
    let mut answers = Vec::new();
    for round in 0..4 {
        set(&s, &d, hundred(round));
        if round >= 2 {
            versions.push(package(&s, &d));
            answers.extend(reads(&s, &d));
        }
    }
    (versions, answers, s.save(&d).unwrap())
}

#[test]
fn a_held_sheet_reads_as_its_tree_reads() {
    let (held, held_answers, held_saved) = written_and_read(false);
    let (tree, tree_answers, tree_saved) = written_and_read(true);
    assert!(held
        .iter()
        .all(|p| matches!(p.part(PART), Some(PartVersion::Pieces(_)))));
    assert!(tree.iter().all(|p| matches!(p.part(PART), Some(PartVersion::Tree(_)))));
    assert_eq!(held_answers.len(), tree_answers.len());
    for (held, tree) in held_answers.iter().zip(&tree_answers) {
        assert_eq!(held, tree);
    }
    assert_eq!(held_saved, tree_saved);
}
