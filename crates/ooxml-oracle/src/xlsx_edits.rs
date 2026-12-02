//! The workbook writer's side of the edits differential (`python/xlsx_edits_diff.py`): each
//! workbook's edits made by `ooxml-sheets`' `WorkbookWriter`, the outcome of each and the
//! package saved, for comparison with ooxml-edit's, part by part.
//!
//! `xlsx-edits EDITS.jsonl OUT_DIR` writes `<n>.json` (the outcomes) and `<n>.xlsx`.

use ooxml_opc::Limits;
use ooxml_sheets::write::{Cached, CellWrite, WorkbookWriter};
use ooxml_sheets::{Cell, SheetsError};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

fn cached(spec: &Value) -> Option<Cached> {
    let (kind, value) = spec.as_object()?.iter().next()?;
    Some(match kind.as_str() {
        "number" => Cached::Number(value.as_f64()?),
        "text" => Cached::Text(value.as_str()?.to_owned()),
        _ => Cached::Bool(value.as_bool()?),
    })
}

fn value(spec: &Value) -> Option<CellWrite> {
    if spec.is_null() {
        return Some(CellWrite::Blank);
    }
    let object = spec.as_object()?;
    if let Some(text) = object.get("formula") {
        return Some(CellWrite::Formula {
            text: text.as_str()?.to_owned(),
            cached: object.get("cached").and_then(cached),
        });
    }
    let (kind, value) = object.iter().next()?;
    Some(match kind.as_str() {
        "number" => CellWrite::Number(value.as_f64()?),
        "text" => CellWrite::Text(value.as_str()?.to_owned()),
        _ => CellWrite::Bool(value.as_bool()?),
    })
}

fn translate(text: &str, rows: i64, columns: i64) -> Result<String, SheetsError> {
    Ok(format!("({text})+0*{rows}+0*{columns}"))
}

/// One op's outcome, as the Python side writes it.
fn apply(writer: &mut WorkbookWriter, op: &Value) -> Result<Value, SheetsError> {
    let kind = op["op"].as_str().unwrap_or_default();
    if kind == "full_calc" {
        return Ok(Value::Bool(writer.request_full_calculation()));
    }
    let sheet = op["sheet"].as_str().unwrap_or_default();
    let cell = Cell::parse(op["cell"].as_str().unwrap_or_default())?;
    Ok(match kind {
        "write" => {
            let written = value(&op["value"]).unwrap_or(CellWrite::Blank);
            let style = op
                .get("style")
                .and_then(Value::as_u64)
                .and_then(|s| u32::try_from(s).ok());
            Value::Bool(writer.write(sheet, cell, &written, style)?)
        }
        "set_style" => Value::Bool(writer.set_style(
            sheet,
            cell,
            op["style"].as_u64().and_then(|s| u32::try_from(s).ok()).unwrap_or(0),
        )?),
        _ => {
            let changed = writer.release_shared(sheet, cell, &translate, &[])?;
            Value::from(
                changed
                    .iter()
                    .map(|c| c.reference().unwrap_or_default())
                    .collect::<Vec<_>>(),
            )
        }
    })
}

/// The workbook `bytes` with `ops` made by the Rust writer: each op's outcome, as the
/// Python side writes it (a refusal as `{"refused": ...}`), and the package saved (the bytes
/// given when nothing changed).
///
/// # Errors
/// A workbook that cannot be opened or saved.
pub fn edit(bytes: &[u8], ops: &[Value]) -> Result<(Vec<Value>, Vec<u8>), SheetsError> {
    let mut writer = WorkbookWriter::open(Arc::from(bytes), &Limits::default())?;
    let outcome = ops
        .iter()
        .map(|op| apply(&mut writer, op).unwrap_or_else(|e| json!({"refused": e.to_string()})))
        .collect();
    let saved = writer.finish()?.unwrap_or_else(|| bytes.to_vec());
    Ok((outcome, saved))
}

/// The best of `runs` timings, in milliseconds, of a workbook opened and saved untouched,
/// and opened, one number written into its first sheet's `A1`, and saved.
///
/// # Errors
/// A workbook that cannot be opened or saved.
pub fn bench(bytes: &[u8], runs: usize) -> Result<(f64, f64), SheetsError> {
    let first = ooxml_sheets::Workbook::open(Arc::from(bytes), &Limits::default())?
        .sheet_names()
        .into_iter()
        .next()
        .unwrap_or_default();
    let (mut untouched, mut edited) = (f64::MAX, f64::MAX);
    for _ in 0..runs {
        let start = std::time::Instant::now();
        let package = ooxml_opc::Package::open(Arc::from(bytes), &Limits::default())?;
        std::hint::black_box(package.save()?);
        untouched = untouched.min(start.elapsed().as_secs_f64() * 1e3);
        let start = std::time::Instant::now();
        let mut writer = WorkbookWriter::open(Arc::from(bytes), &Limits::default())?;
        writer.write(&first, Cell { row: 1, column: 1 }, &CellWrite::Number(42.0), None)?;
        std::hint::black_box(writer.finish()?);
        edited = edited.min(start.elapsed().as_secs_f64() * 1e3);
    }
    Ok((untouched, edited))
}

/// The cells each sheet's ops wrote, those a release changed among them.
#[must_use]
pub fn written_cells(ops: &[Value], outcome: &[Value]) -> std::collections::HashMap<String, Vec<String>> {
    let mut cells: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (op, result) in ops.iter().zip(outcome) {
        let (Some(sheet), Some(cell)) = (op["sheet"].as_str(), op["cell"].as_str()) else {
            continue;
        };
        let entry = cells.entry(sheet.to_owned()).or_default();
        entry.push(cell.to_owned());
        entry.extend(
            result
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_str().map(str::to_owned)),
        );
    }
    cells
}

/// `xlsx-edits EDITS.jsonl OUT_DIR`.
///
/// # Errors
/// A file that cannot be read or written, or a workbook that cannot be opened.
pub fn run(args: &[String]) -> Result<(), String> {
    if let [flag, file] = args {
        if flag == "--bench" {
            let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let (untouched, edited) = bench(&bytes, 5).map_err(|e| format!("{file}: {e}"))?;
            println!("{file}: open and save untouched {untouched:.1} ms, one cell written and saved {edited:.1} ms");
            return Ok(());
        }
    }
    let [edits, out] = args else {
        return Err("usage: xlsx-edits EDITS.jsonl OUT_DIR".to_owned());
    };
    let out = Path::new(out);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(edits).map_err(|e| e.to_string())?;
    for (n, line) in text.lines().enumerate() {
        let case: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let file = case.get("file").and_then(Value::as_str).unwrap_or_default();
        let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
        let ops = case.get("ops").and_then(Value::as_array).cloned().unwrap_or_default();
        let (outcome, saved) = edit(&bytes, &ops).map_err(|e| format!("{file}: {e}"))?;
        let outside = ooxml_sheets::write::outside_footprint(&bytes, &saved, Some(&written_cells(&ops, &outcome)))
            .map_err(|e| format!("{file}: {e}"))?;
        std::fs::write(
            out.join(format!("{n}.json")),
            json!({"file": file, "outcome": outcome, "outside": outside}).to_string(),
        )
        .map_err(|e| e.to_string())?;
        std::fs::write(out.join(format!("{n}.xlsx")), saved).map_err(|e| e.to_string())?;
    }
    Ok(())
}
