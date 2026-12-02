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

use flate2::read::GzDecoder;
use ooxml_sheets::book::{Cache, StaleReason};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// The cache field of a cell in a dump (`[a, v, t, issue, formula, cache, ...]`).
const CACHE: usize = 5;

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
    let (mut workbooks, mut cells, mut found, mut admitted) = (0usize, 0usize, Vec::new(), 0usize);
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
        workbooks += 1;
        cells += expected["cells"].as_object().map_or(0, |s| {
            s.values().map(|v| v["values"].as_array().map_or(0, Vec::len)).sum()
        });
        let mut out = Vec::new();
        differences(&expected, &actual, "", &mut out);
        found.extend(out.into_iter().take(10).map(|d| format!("{file}: {d}")));
    }
    eprintln!("{workbooks} workbooks, {cells} cells; {admitted} saved values recalculated on open (admitted)");
    assert!(found.is_empty(), "{} differences:\n{}", found.len(), found.join("\n"));
    assert!(
        workbooks >= 90 && cells > 300_000,
        "{workbooks} workbooks, {cells} cells read"
    );
}
