//! The workbook writer against ooxml-edit's (Phase 4 E1b): every workbook in the repository
//! given the same edits (`frozen/xlsx-agent/edits.jsonl`, written by
//! `python/xlsx_edits_diff.py freeze` in the frozen reference's environment) saves the same
//! parts, byte for byte, with the same outcome for each edit (a refusal by kind); and the
//! footprint check finds nothing changed outside the cells written.

use ooxml_base::sha256::sha256;
use ooxml_sheets::write::outside_footprint;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Each part of a package and its SHA-256; `None` for a package that cannot be read.
fn digests(package: &[u8]) -> Option<HashMap<String, String>> {
    let archive = ooxml_zip::Archive::read(std::sync::Arc::from(package), &ooxml_zip::Limits::default()).ok()?;
    archive
        .entries()
        .iter()
        .map(|e| Some((e.meta().name.clone(), hex(&sha256(&archive.read_entry(e).ok()?)))))
        .collect()
}

#[test]
fn every_repository_workbook_is_written_as_ooxml_edit_writes_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut text = String::new();
    std::fs::File::open(root.join("crates/ooxml-oracle/frozen/xlsx-agent/edits.jsonl"))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let (mut workbooks, mut parts, mut found) = (0usize, 0usize, Vec::new());
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let file = case["file"].as_str().unwrap();
        let before = std::fs::read(root.join(file)).unwrap();
        let ops = case["ops"].as_array().unwrap().clone();
        let (outcome, saved) = ooxml_oracle::xlsx_edits::edit(&before, &ops).unwrap();
        workbooks += 1;
        let kinds: Vec<Value> = outcome
            .iter()
            .map(|o| {
                if o.is_object() {
                    Value::from("refused")
                } else {
                    o.clone()
                }
            })
            .collect();
        if kinds != *case["outcome"].as_array().unwrap() {
            found.push(format!("{file}: outcomes {kinds:?} != {}", case["outcome"]));
        }
        let expected: HashMap<String, String> = case["parts"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        let actual = digests(&saved).unwrap();
        parts += expected.len();
        if actual != expected {
            let mut names: Vec<&String> = expected.keys().chain(actual.keys()).collect();
            names.sort();
            names.dedup();
            let differing: Vec<&&String> = names.iter().filter(|n| expected.get(**n) != actual.get(**n)).collect();
            found.push(format!("{file}: parts {differing:?} differ"));
        }
        let cells = ooxml_oracle::xlsx_edits::written_cells(&ops, &outcome);
        let outside = outside_footprint(&before, &saved, Some(&cells)).unwrap();
        if !outside.is_empty() {
            found.push(format!("{file}: outside the footprint: {outside:?}"));
        }
        // and the check sees the writes when it is told of none
        if outcome.iter().any(|o| o == &Value::Bool(true))
            && outside_footprint(&before, &saved, Some(&HashMap::new()))
                .unwrap()
                .is_empty()
        {
            found.push(format!("{file}: the footprint check saw no written cell"));
        }
    }
    eprintln!("{workbooks} workbooks, {parts} parts");
    assert!(found.is_empty(), "{} differences:\n{}", found.len(), found.join("\n"));
    assert!(workbooks >= 90, "{workbooks} workbooks edited");
}

#[test]
fn a_workbook_opened_and_saved_untouched_is_byte_identical() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut text = String::new();
    std::fs::File::open(root.join("crates/ooxml-oracle/frozen/xlsx-agent/edits.jsonl"))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let mut checked = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let file = case["file"].as_str().unwrap();
        let before = std::fs::read(root.join(file)).unwrap();
        let package =
            ooxml_opc::Package::open(std::sync::Arc::from(before.as_slice()), &ooxml_opc::Limits::default()).unwrap();
        assert_eq!(package.save().unwrap(), before, "{file}");
        checked += 1;
    }
    assert!(checked >= 90);
}
