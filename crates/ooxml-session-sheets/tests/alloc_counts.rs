//! The workbook tools' allocations on small made-up books, counted (efficiency audit E9,
//! PR-time guard): each tool's Rust allocations, counted by a counting global allocator, are
//! held to fixed bounds.  A whole-sheet tree built for a small write (H2: about 6 B per byte of
//! sheet XML) or a read that copies the sheet fails here, deterministically, without timing.
//!
//! A program of its own (not a module of tests/integration): the global allocator counts the
//! whole process, so this program runs one test, single-threaded, and nothing else.
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "integration/common.rs"]
#[allow(dead_code)]
mod common;

use common::{call, session};
use ooxml_session::DocKind;
use ooxml_sheets::{NewBook, NewCell, NewValue};
use serde_json::{json, Value};
use stats_alloc::{Region, StatsAlloc, INSTRUMENTED_SYSTEM};
use std::alloc::System;
use std::io::Write;
use std::sync::Arc;

#[global_allocator]
static COUNTED: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

/// The made-up sheet's name.
const SHEET: &str = "Stock";

/// A made-up stock list of `rows` rows of 6 cells: texts and numbers.
fn book(rows: u32) -> Vec<u8> {
    let text = |column: u32, value: String| NewCell {
        column,
        value: NewValue::Text(value),
        style: 0,
    };
    let number = |column: u32, value: f64| NewCell {
        column,
        value: NewValue::Number(value),
        style: 0,
    };
    let cells = (1..=rows)
        .map(|r| {
            let row = vec![
                text(1, format!("item{r:05}")),
                text(2, ["north", "south", "east", "west"][r as usize % 4].to_owned()),
                number(3, f64::from(r % 97)),
                number(4, f64::from(r * 7 % 1000) / 4.0),
                number(5, f64::from(46_000 + r % 365)),
                text(6, if r % 5 == 0 { "reorder" } else { "ok" }.to_owned()),
            ];
            (r, row)
        })
        .collect();
    NewBook {
        sheet: SHEET.into(),
        rows: cells,
        dimension: format!("A1:F{rows}"),
        formats: Vec::new(),
    }
    .write()
    .unwrap()
}

/// What one step allocated: bytes and allocations (reallocations included).
#[derive(Debug, Clone, Copy)]
struct Made {
    bytes: usize,
    allocations: usize,
}

fn counted<T>(step: impl FnOnce() -> T) -> (T, Made) {
    let region = Region::new(COUNTED);
    let out = step();
    let change = region.change();
    (
        out,
        Made {
            bytes: change.bytes_allocated,
            allocations: change.allocations + change.reallocations,
        },
    )
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// Every step on a book of `rows` rows: (step, what it allocated).
fn steps(rows: u32) -> Vec<(&'static str, Made)> {
    let bytes: Arc<[u8]> = Arc::from(book(rows));
    let s = session();
    let mut out = Vec::new();
    let (id, made) = counted(|| s.open(bytes.clone(), DocKind::Xlsx, "stock.xlsx").unwrap());
    out.push(("open", made));
    let d = id.to_string();
    let mut step = |name: &'static str, tool: &str, args: Value| {
        let (_, made) = counted(|| ok(call(&s, tool, args)));
        out.push((name, made));
    };
    step("describe", "describe", json!({"doc": d}));
    step(
        "xlsx_read",
        "xlsx_read",
        json!({"doc": d, "target": format!("{SHEET}!A1:F20")}),
    );
    step(
        "xlsx_set_cells (first)",
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": format!("{SHEET}!H2"), "number": 1},
                                   {"address": format!("{SHEET}!H3"), "formula": "=H2*2"}]}),
    );
    step(
        "xlsx_set_cells (next)",
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": format!("{SHEET}!H4"), "number": 2}]}),
    );
    s.close(&id).unwrap();
    out
}

/// The rows of the small book (about 95 KB of sheet XML) and of the big one (four times).
const ROWS: u32 = 500;

/// Each step's most allocations and bytes on the small book: about 1.25 times the higher of
/// what was measured on macOS and on the Linux runner (2026-12-20, debug builds; within 0.2%
/// of each other), rounded up.
const MOST: [(&str, usize, usize); 5] = [
    // measured 2,100 allocations, 531,382 bytes (macOS); 2,099 and 531,158 (Linux)
    ("open", 2_700, 670_000),
    // measured 28,338 and 1,145,957; 28,334 and 1,145,677
    ("describe", 36_000, 1_440_000),
    // measured 3,767 and 236,524; 3,765 and 236,396
    ("xlsx_read", 4_800, 300_000),
    // measured 8,699 and 1,257,393; 8,686 and 1,256,305: the first write still builds the
    // sheet's tree (H2, about 7 B per byte of sheet XML more at four times the rows); the
    // bound holds it there
    ("xlsx_set_cells (first)", 10_900, 1_580_000),
    // measured 1,049 and 166,836; 1,043 and 166,196
    ("xlsx_set_cells (next)", 1_320, 210_000),
];

/// The steps whose allocations must not follow the sheet's size: at four times the rows at
/// most this many times the small book's bytes and allocations (measured 1.0 and 1.27).
const FLAT: [&str; 2] = ["xlsx_read", "xlsx_set_cells (next)"];
const FLAT_MOST: f64 = 1.5;

#[test]
fn each_tool_allocates_within_its_bound_on_a_small_book() {
    // Once before counting: what a process makes once (tables, caches) is not a call's.
    drop(steps(50));
    let small = steps(ROWS);
    let big = steps(ROWS * 4);
    let mut over = Vec::new();
    for (((name, made), (_, made4)), (named, most_allocations, most_bytes)) in small.iter().zip(&big).zip(MOST) {
        assert_eq!(*name, named);
        // Straight to stderr, past the test harness's capture: the counts are in every CI log.
        writeln!(
            std::io::stderr(),
            "{name}: {} allocations, {} bytes at {ROWS} rows; {} allocations, {} bytes at {} rows",
            made.allocations,
            made.bytes,
            made4.allocations,
            made4.bytes,
            ROWS * 4
        )
        .unwrap();
        if made.allocations > most_allocations || made.bytes > most_bytes {
            over.push(format!(
                "{name}: {} allocations, {} bytes, past {most_allocations} and {most_bytes}",
                made.allocations, made.bytes
            ));
        }
        let grew = |a: usize, b: usize| b as f64 > a as f64 * FLAT_MOST;
        if FLAT.contains(name) && (grew(made.allocations, made4.allocations) || grew(made.bytes, made4.bytes)) {
            over.push(format!(
                "{name} follows the sheet's size: {made:?} at {ROWS} rows, {made4:?} at four times"
            ));
        }
    }
    assert_eq!(small.len(), MOST.len());
    assert!(over.is_empty(), "{}", over.join("\n"));
}
