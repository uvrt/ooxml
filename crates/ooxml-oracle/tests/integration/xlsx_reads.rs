//! The workbook read model against xlsx-agent 0.1 (Phase 4 E1a): every workbook in the
//! repository, read by `ooxml-sheets` (`ooxml_oracle::xlsx_reads`), equals 0.1's frozen dump
//! of it field by field (`frozen/xlsx-agent/reads.jsonl.gz`, written by
//! `python/xlsx_reads_diff.py freeze` in the frozen reference's environment): sheets, date
//! system, calculation flags, defined names, tables, and per sheet the used range, the merged
//! areas and every cell, typed, with its formula and what its saved value is worth.

use flate2::read::GzDecoder;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::Path;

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
    let (mut workbooks, mut cells, mut found) = (0usize, 0usize, Vec::new());
    for line in BufReader::new(GzDecoder::new(frozen)).lines() {
        let expected: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let file = expected["file"].as_str().unwrap().to_owned();
        let bytes = std::fs::read(root.join(&file)).unwrap();
        let actual = ooxml_oracle::xlsx_reads::read(&file, bytes).unwrap();
        workbooks += 1;
        cells += expected["cells"].as_object().map_or(0, |s| {
            s.values().map(|v| v["values"].as_array().map_or(0, Vec::len)).sum()
        });
        let mut out = Vec::new();
        differences(&expected, &actual, "", &mut out);
        found.extend(out.into_iter().take(10).map(|d| format!("{file}: {d}")));
    }
    eprintln!("{workbooks} workbooks, {cells} cells");
    assert!(found.is_empty(), "{} differences:\n{}", found.len(), found.join("\n"));
    assert!(
        workbooks >= 90 && cells > 300_000,
        "{workbooks} workbooks, {cells} cells read"
    );
}
