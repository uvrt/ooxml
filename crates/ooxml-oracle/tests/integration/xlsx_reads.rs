//! The workbook read model against xlsx-agent 0.1 (Phase 4 E1a): every workbook in the
//! repository, read by `ooxml-sheets` (`ooxml_oracle::xlsx_reads`), equals 0.1's frozen dump
//! of it field by field (`frozen/xlsx-agent/reads.jsonl.gz`, written by
//! `python/xlsx_reads_diff.py freeze` in the frozen reference's environment): sheets, date
//! system, calculation flags, defined names, tables, and per sheet the used range, the merged
//! areas and every cell, typed, with its formula and what its saved value is worth.
//!
//! One difference is admitted, Excel deciding (`stale-saved-values-refused-2026-12-02`): in a
//! workbook Excel recalculates on open (not last saved by a current Excel,
//! `StaleReason::RecalculatedOnOpen`), a saved value 0.1 called `cached_unverified` is
//! `invalidated` (crates/ooxml-oracle/excel/observations/saved-values-excel.json).
//!
//! A second, the user's ruling (`builtin-formats-measured-2026-12-19`): a built-in number
//! format id without a code in the file reads with Excel en-US's measured code where 0.1
//! read ECMA-376's (id 14 `m/d/yy`, not `mm-dd-yy`).

use flate2::read::GzDecoder;
use ooxml_numfmt::Locale;
use ooxml_sheets::book::{BuiltinFormats, Cache, StaleReason};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// The cache field of a cell in a dump (`[a, v, t, issue, formula, cache, ...]`).
const CACHE: usize = 5;
/// The number format code field of a cell in a dump.
const FORMAT: usize = 6;

/// Admits `builtin-formats-measured-2026-12-19` in `expected`: each cell whose format code
/// 0.1 read from ECMA-376's table for a built-in id and `actual` reads as Excel en-US's
/// measured code for the same id; the number admitted.
fn admit_measured_builtins(expected: &mut Value, actual: &Value) -> usize {
    // en-GB has no measured table: it reads ECMA-376's, as 0.1 did.
    let Ok(en_gb) = Locale::new('.', ',', "dmy", "en-GB", ',') else {
        return 0;
    };
    let standard = BuiltinFormats::for_locale(&en_gb);
    let measured = BuiltinFormats::for_locale(&Locale::default());
    let pairs: Vec<(Value, Value)> = (0..82)
        .map(|id| (standard.format(id).code, measured.format(id).code))
        .filter(|(old, new)| old != new)
        .map(|(old, new)| (Value::from(old), Value::from(new)))
        .collect();
    let mut admitted = 0;
    let Some(sheets) = expected.get_mut("cells").and_then(Value::as_object_mut) else {
        return 0;
    };
    for (sheet, found) in sheets.iter_mut() {
        let theirs = actual
            .get("cells")
            .and_then(|c| c.get(sheet))
            .and_then(|s| s.get("values"))
            .and_then(Value::as_array);
        let Some(ours) = found.get_mut("values").and_then(Value::as_array_mut) else {
            continue;
        };
        for (k, cell) in ours.iter_mut().enumerate() {
            let Some(now) = theirs.and_then(|t| t.get(k)).and_then(|c| c.get(FORMAT)) else {
                continue;
            };
            if pairs
                .iter()
                .any(|(old, new)| cell.get(FORMAT) == Some(old) && now == new)
            {
                cell[FORMAT] = now.clone();
                admitted += 1;
            }
        }
    }
    admitted
}

/// Admits `stale-saved-values-refused-2026-12-02` in `expected`: each cell 0.1 called
/// `cached_unverified` that `actual` calls `invalidated`, in a workbook Excel recalculates on
/// open; the number admitted.
fn admit_recalculated(expected: &mut Value, actual: &Value) -> usize {
    let mut admitted = 0;
    let Some(sheets) = expected.get_mut("cells").and_then(Value::as_object_mut) else {
        return 0;
    };
    for (sheet, found) in sheets.iter_mut() {
        let theirs = actual
            .get("cells")
            .and_then(|c| c.get(sheet))
            .and_then(|s| s.get("values"))
            .and_then(Value::as_array);
        let Some(ours) = found.get_mut("values").and_then(Value::as_array_mut) else {
            continue;
        };
        for (k, cell) in ours.iter_mut().enumerate() {
            let now = theirs.and_then(|t| t.get(k)).map(|c| &c[CACHE]);
            if cell[CACHE] == "cached_unverified" && now.is_some_and(|c| c == "invalidated") {
                cell[CACHE] = Value::from("invalidated");
                admitted += 1;
            }
        }
    }
    admitted
}

/// Each difference between two dumps, with its JSON path.
fn differences(expected: &Value, actual: &Value, path: &str, out: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                match (a.get(key), b.get(key)) {
                    (Some(x), Some(y)) => differences(x, y, &format!("{path}/{key}"), out),
                    _ => out.push(format!("{path}/{key}: missing on one side")),
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (k, (x, y)) in a.iter().zip(b).enumerate() {
                differences(x, y, &format!("{path}[{k}]"), out);
            }
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() && a.is_f64() == b.is_f64() => {}
        _ if expected == actual => {}
        _ => out.push(format!("{path}: {expected} != {actual}")),
    }
}

#[test]
fn every_repository_workbook_reads_as_xlsx_agent_0_1_reads_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let frozen = std::fs::File::open(root.join("crates/ooxml-oracle/frozen/xlsx-agent/reads.jsonl.gz")).unwrap();
    let (mut workbooks, mut cells, mut found, mut admitted, mut formats) = (0usize, 0usize, Vec::new(), 0usize, 0usize);
    for line in BufReader::new(GzDecoder::new(frozen)).lines() {
        let mut expected: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let file = expected["file"].as_str().unwrap().to_owned();
        let bytes = std::fs::read(root.join(&file)).unwrap();
        let recalculated = ooxml_sheets::Workbook::open(bytes.clone().into(), &ooxml_opc::Limits::default())
            .is_ok_and(|w| w.calculation().cache() == Cache::Stale(StaleReason::RecalculatedOnOpen));
        let actual = ooxml_oracle::xlsx_reads::read(&file, bytes).unwrap();
        if recalculated {
            admitted += admit_recalculated(&mut expected, &actual);
        }
        formats += admit_measured_builtins(&mut expected, &actual);
        workbooks += 1;
        cells += expected["cells"].as_object().map_or(0, |s| {
            s.values().map(|v| v["values"].as_array().map_or(0, Vec::len)).sum()
        });
        let mut out = Vec::new();
        differences(&expected, &actual, "", &mut out);
        found.extend(out.into_iter().take(10).map(|d| format!("{file}: {d}")));
    }
    eprintln!(
        "{workbooks} workbooks, {cells} cells; {admitted} saved values recalculated on open, {formats} built-in codes measured (admitted)"
    );
    assert!(found.is_empty(), "{} differences:\n{}", found.len(), found.join("\n"));
    assert!(
        workbooks >= 90 && cells > 300_000,
        "{workbooks} workbooks, {cells} cells read"
    );
}
