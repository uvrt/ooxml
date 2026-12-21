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
    book_of(rows, true)
}

/// [`book`], each row's first text its own (`unique`: the shared-string table grows with the
/// rows) or one of a hundred (the table the same at any size).
fn book_of(rows: u32, unique: bool) -> Vec<u8> {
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
                text(1, format!("item{:05}", if unique { r } else { r % 100 })),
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
    // the first write on a version just opened: nothing read before it, so its facts and its
    // rows come from its own pass (efficiency E3, part 2). Its texts repeat: the shared-string
    // table, indexed whole at a version's first write, is the workbook's, not the sheet's
    let id = s
        .open(Arc::from(book_of(rows, false)), DocKind::Xlsx, "stock.xlsx")
        .unwrap();
    let (_, made) = counted(|| {
        ok(call(
            &s,
            "xlsx_set_cells",
            json!({"doc": id.to_string(), "cells": [{"address": format!("{SHEET}!H2"), "number": 1},
                                                    {"address": format!("{SHEET}!H3"), "formula": "=H2*2"}]}),
        ))
    });
    out.push(("xlsx_set_cells (first, opened)", made));
    // a read right after it, on the version it made: the used range (a range read is clipped
    // to it) and the other facts told by the write's pass and carried, the sheet not read again
    let (_, made) = counted(|| {
        ok(call(
            &s,
            "xlsx_read",
            json!({"doc": id.to_string(), "target": format!("{SHEET}!A1:F20")}),
        ))
    });
    out.push(("xlsx_read (after the first write)", made));
    // and the next write, on the version it made: its facts from that version's pieces and
    // the array blocks carried, the sheet not read again
    let (_, made) = counted(|| {
        ok(call(
            &s,
            "xlsx_set_cells",
            json!({"doc": id.to_string(), "cells": [{"address": format!("{SHEET}!H4"), "number": 2}]}),
        ))
    });
    out.push(("xlsx_set_cells (next, opened)", made));
    s.close(&id).unwrap();
    out
}

/// What a read right after the first write on a version just opened allocates on a book of
/// `rows` rows ([`steps`]' "xlsx_read (after the first write)" alone).
fn read_after_first_write(rows: u32) -> Made {
    let s = session();
    let id = s
        .open(Arc::from(book_of(rows, false)), DocKind::Xlsx, "stock.xlsx")
        .unwrap();
    let d = id.to_string();
    ok(call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": format!("{SHEET}!H2"), "number": 1}]}),
    ));
    let (_, made) = counted(|| {
        ok(call(
            &s,
            "xlsx_read",
            json!({"doc": d, "target": format!("{SHEET}!A1:F20")}),
        ))
    });
    s.close(&id).unwrap();
    made
}

/// The rows of the books the read after the first write is weighed on for growth (about
/// 1.2 MB of sheet XML): past what a read of the first rows reads ahead whatever the sheet's
/// size -- the text scan's window (1 MiB) and the store's block (1,024 rows) -- so the growth
/// measured is the read's, not the read-ahead's filling up.
const READ_ROWS: u32 = 6_000;

/// The rows of the small book (about 95 KB of sheet XML) and of the big one (four times).
const ROWS: u32 = 500;

/// Each step's most allocations and bytes on the small book: about 1.25 times the higher of
/// what was measured on macOS and on the Linux runner (debug builds; within 0.2% of each
/// other), rounded up. Re-measured 2026-12-21 (efficiency E3 part 2) where that lane changed
/// them: describe and the writes read a row's number without a copy, a number without a copy
/// (`py_float`), and a first write reads no cell again for the facts it checks or carries.
const MOST: [(&str, usize, usize); 8] = [
    // measured 2,100 allocations, 531,382 bytes (macOS); 2,099 and 531,158 (Linux)
    ("open", 2_700, 670_000),
    // measured 7,908 and 985,733; 7,904 and 985,453
    ("describe", 9_890, 1_240_000),
    // measured 3,767 and 236,524; 3,765 and 236,396
    ("xlsx_read", 4_800, 300_000),
    // measured 3,928 and 1,108,602; 5,665 and 1,364,284: no tree, its rows by the plain
    // pass; the shared-string table indexed whole (it grows with this book's rows)
    ("xlsx_set_cells (first)", 7_100, 1_710_000),
    // measured 1,049 and 166,836; 1,043 and 166,196
    ("xlsx_set_cells (next)", 1_320, 210_000),
    // measured 1,968 and 924,094; 2,500 and 981,528: the whole facts told from the row
    // pass (the shared strings and styles read for them, as a whole pass reads them)
    ("xlsx_set_cells (first, opened)", 3_130, 1_230_000),
    // measured 4,563 and 711,953; 4,559 and 711,673: the facts a range read needs, told by
    // the write's pass and carried (a whole pass made it follow the sheet's size)
    ("xlsx_read (after the first write)", 5_710, 890_000),
    // measured 916 and 155,274; 1,058 and 166,612
    ("xlsx_set_cells (next, opened)", 1_330, 210_000),
];

/// The steps whose allocations must not follow the sheet's size: at four times the rows at
/// most this many times the small book's bytes and allocations (measured 1.0 and 1.27; the
/// first write on a version just opened 1.03 and 1.28, the next 1.0 and 1.28; the read after
/// that first write, weighed on books of [`READ_ROWS`], 1.0 and 1.0).
const FLAT: [&str; 4] = [
    "xlsx_read",
    "xlsx_set_cells (next)",
    "xlsx_set_cells (first, opened)",
    "xlsx_set_cells (next, opened)",
];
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
    let (read, read4) = (read_after_first_write(READ_ROWS), read_after_first_write(READ_ROWS * 4));
    writeln!(
        std::io::stderr(),
        "xlsx_read (after the first write): {read:?} at {READ_ROWS} rows; {read4:?} at {} rows",
        READ_ROWS * 4
    )
    .unwrap();
    let grew = |a: usize, b: usize| b as f64 > a as f64 * FLAT_MOST;
    if grew(read.allocations, read4.allocations) || grew(read.bytes, read4.bytes) {
        over.push(format!(
            "xlsx_read (after the first write) follows the sheet's size: {read:?} at {READ_ROWS} rows, {read4:?} at four times"
        ));
    }
    assert_eq!(small.len(), MOST.len());
    assert!(over.is_empty(), "{}", over.join("\n"));
}
