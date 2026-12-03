//! The workbook read model's side of the differential (`python/xlsx_reads_diff.py`): what
//! `ooxml-sheets` reads of a workbook, in the shape xlsx-agent 0.1's dump has -- its sheets,
//! date system, calculation flags, defined names, tables, and per sheet that holds cells its
//! used range, merged areas and every cell, typed.
//!
//! `xlsx-reads FILE...` writes one JSON line per file; the oracle test `xlsx_reads` compares
//! the repository's workbooks with 0.1's frozen dump.

use ooxml_opc::Limits;
use ooxml_sheets::book::{HeldCells, NotARange};
use ooxml_sheets::cells::{read_cells, CellData, ReadSettings, TypedCell};
use ooxml_sheets::{Area, SheetsError, Workbook};
use serde_json::{json, Value};
use std::sync::Arc;

fn reference(area: Option<Area>) -> Value {
    area.and_then(|a| a.reference().ok()).map_or(Value::Null, Value::from)
}

fn data(v: &CellData) -> Value {
    match v {
        CellData::Blank => Value::Null,
        CellData::Integer(n) => i64::try_from(*n).map_or_else(|_| Value::from(n.to_string()), Value::from),
        CellData::Float(f) => json!(f),
        CellData::Text(t) => Value::from(t.as_str()),
        CellData::Bool(b) => Value::from(*b),
    }
}

fn cell(c: &TypedCell) -> Value {
    let formula = c.formula.as_ref();
    json!([
        c.address,
        data(&c.v),
        c.t.as_str(),
        c.issue.map(|i| i.as_str()),
        formula.is_some(),
        formula.map(|f| f.cache.as_str()),
        c.format.as_deref(),
        c.serial,
        formula.and_then(|f| f.text.clone()),
        formula.and_then(|f| f.shared_from.clone()),
        formula.and_then(|f| f.array.clone()),
        formula.is_some_and(|f| f.volatile),
        c.hidden,
        c.at_limit,
    ])
}

/// What the read model reads of the workbook `bytes`, named `file`.
///
/// # Errors
/// A part's XML error.
pub fn read(file: &str, bytes: Vec<u8>) -> Result<Value, SheetsError> {
    let workbook = match Workbook::open_checked(Arc::from(bytes), &Limits::default()) {
        Ok(workbook) => workbook,
        Err(SheetsError::Refused(refused)) => return Ok(json!({"file": file, "refused": refused.code()})),
        Err(other) => return Err(other),
    };
    let sheets: Vec<Value> = workbook
        .sheets()
        .iter()
        .map(|s| json!({"name": s.name, "id": s.id, "state": s.state, "type": s.kind}))
        .collect();
    let names: Vec<Value> = workbook
        .defined_names()?
        .iter()
        .map(|n| {
            let (range, reason) = match &n.range {
                Ok(range) => (Value::from(range.to_string()), Value::Null),
                Err(why) => (Value::Null, Value::from(NotARange::as_str(*why))),
            };
            json!({"name": n.name, "scope": n.scope, "hidden": n.hidden, "builtin": n.builtin,
                   "range": range, "reason": reason, "formula": n.formula})
        })
        .collect();
    let tables: Vec<Value> = workbook
        .tables()?
        .iter()
        .map(|t| {
            json!({"name": t.name, "object_name": t.object_name, "id": t.id, "sheet": t.sheet,
                   "area": reference(t.area), "header_rows": t.header_rows, "totals_rows": t.totals_rows,
                   "columns": t.columns, "totals": t.totals, "auto_filter": reference(t.auto_filter),
                   "kind": t.kind, "flags": t.flags.iter().map(|(c, a)| json!([c, a])).collect::<Vec<_>>()})
        })
        .collect();
    let settings = ReadSettings::default();
    let mut cells = serde_json::Map::new();
    for sheet in workbook.sheets().iter().filter(|s| s.holds_cells() && s.part.is_some()) {
        let mut values = Vec::new();
        let facts = read_cells(&workbook, sheet, &settings, &mut |c| {
            values.push(cell(&c));
            true
        })?;
        let merges: Vec<Value> = facts.merges.iter().map(|m| reference(Some(*m))).collect();
        cells.insert(
            sheet.name.clone(),
            json!({"used": reference(facts.used), "merges": merges, "values": values}),
        );
    }
    Ok(json!({
        "file": file,
        "sheets": sheets,
        "date1904": workbook.date1904(),
        "calculation": workbook.calculation().flags(),
        "names": names,
        "tables": tables,
        "cells": cells,
    }))
}

/// The best of `runs` timings, in milliseconds, of opening `bytes`, of reading each sheet's
/// first 100 rows (`window`: the part read no further than the block holding its 100th row), and
/// of reading every cell of every sheet; and what the stores hold after the whole read.
///
/// # Errors
/// A part's XML error.
pub fn bench(bytes: &[u8], runs: usize) -> Result<Bench, SheetsError> {
    let mut best = Bench {
        open: f64::MAX,
        window: f64::MAX,
        cells: f64::MAX,
        held: HeldCells::default(),
    };
    let settings = ReadSettings::default();
    let ms = |start: std::time::Instant| start.elapsed().as_secs_f64() * 1e3;
    for _ in 0..runs {
        let start = std::time::Instant::now();
        let workbook = Workbook::open_checked(Arc::from(bytes), &Limits::default())?;
        best.open = best.open.min(ms(start));
        let start = std::time::Instant::now();
        for sheet in workbook.sheets().iter().filter(|s| s.holds_cells()) {
            read_cells(&workbook, sheet, &settings, &mut |c| c.cell.row <= 100)?;
        }
        best.window = best.window.min(ms(start));
        let workbook = Workbook::open_checked(Arc::from(bytes), &Limits::default())?;
        let start = std::time::Instant::now();
        let mut count = 0usize;
        for sheet in workbook.sheets().iter().filter(|s| s.holds_cells()) {
            read_cells(&workbook, sheet, &settings, &mut |_| {
                count += 1;
                true
            })?;
        }
        best.cells = best.cells.min(ms(start));
        best.held = workbook.held_cells();
        std::hint::black_box(count);
    }
    Ok(best)
}

/// [`bench`]'s timings and what the stores hold.
pub struct Bench {
    /// Opening the workbook.
    pub open: f64,
    /// Reading each sheet's first 100 rows, on a fresh open.
    pub window: f64,
    /// Reading every cell, on a fresh open.
    pub cells: f64,
    /// What the stores hold after reading every cell.
    pub held: HeldCells,
}

/// `xlsx-reads FILE...`: one JSON line per file, named by its file name; `xlsx-reads --bench
/// FILE...`: each file's open and full-read times instead.
///
/// # Errors
/// A file that cannot be read, or a part's XML error.
pub fn run(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("--bench") {
        for path in args.iter().skip(1) {
            let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            let b = bench(&bytes, 6).map_err(|e| format!("{path}: {e}"))?;
            let held = b.held;
            let per_cell = |n: usize| n as f64 / held.cells.max(1) as f64;
            println!(
                "{path}: open {:.1} ms, first 100 rows of each sheet {:.1} ms, every cell read {:.1} ms; {} cells: text {} B, index {} B, decoded {} B ({:.1} B a cell; the text {:.1} B a cell)",
                b.open,
                b.window,
                b.cells,
                held.cells,
                held.text,
                held.index,
                held.decoded,
                per_cell(held.decoded),
                per_cell(held.text)
            );
        }
        return Ok(());
    }
    for path in args {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let name = std::path::Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path);
        let line = read(name, bytes).map_err(|e| format!("{path}: {e}"))?;
        println!("{line}");
    }
    Ok(())
}
