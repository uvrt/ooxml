//! The workbook writer against ooxml-edit's (Phase 4 E1b): every workbook in the repository
//! given the same edits (`frozen/xlsx-agent/edits.jsonl`, written by
//! `python/xlsx_edits_diff.py freeze` in the frozen reference's environment) saves the same
//! parts, byte for byte, with the same outcome for each edit (a refusal by kind); and the
//! footprint check finds nothing changed outside the cells written.
//!
//! Decision fix-sst-1 (lane fix-sst, 2026-12-04): the Rust writer saves the shared strings as
//! Excel saves them -- the items no cell uses dropped, every sheet's indices renumbered
//! (excel/observations/shared-strings-excel.json) -- where ooxml-edit keeps every item. So
//! the table and the worksheets may differ from ooxml-edit's where the Rust table was
//! compacted: every item of it used by a cell, and every cell not written holding the same
//! item by content (the footprint check).
//!
//! Decision sst-compact-on-save-2026-12-05 (main's ruling, E5-1a): in a session the
//! compaction moves to the save. An edit (`WorkbookWriter::for_edit`) only appends its new
//! items and recounts, so a step touches the sheets written and the shared strings, nothing
//! renumbered; every session save compacts (`write::compact_on_save`) as Excel's does, so no
//! saved file carries a text an edit replaced. A whole file written here (`finish`) still
//! compacts at once, as above.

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

/// Whether every item of the package's shared-string table (`xl/sharedStrings.xml`) is used by
/// a cell of a worksheet (`xl/worksheets/`); `None` for a package that cannot be read.
fn every_item_used(package: &[u8]) -> Option<bool> {
    const SML: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let archive = ooxml_zip::Archive::read(std::sync::Arc::from(package), &ooxml_zip::Limits::default()).ok()?;
    let mut items = 0usize;
    let mut used = std::collections::HashSet::new();
    for entry in archive.entries() {
        let name = entry.meta().name.clone();
        if name != "xl/sharedStrings.xml" && !name.starts_with("xl/worksheets/sheet") {
            continue;
        }
        let tree = ooxml_xml::parse(&archive.read_entry(entry).ok()?, &ooxml_xml::Limits::default()).ok()?;
        let mut stack = vec![std::sync::Arc::clone(tree.root())];
        while let Some(element) = stack.pop() {
            if element.name().is(Some(SML), "si") {
                items += 1;
                continue;
            }
            if element.name().is(Some(SML), "c") && element.attribute(None, "t") == Some("s") {
                let v = element.child_elements().find(|c| c.name().is(Some(SML), "v"));
                used.extend(v.and_then(|v| v.text_content().trim().parse::<usize>().ok()));
                continue;
            }
            stack.extend(element.child_elements().cloned());
        }
    }
    Some((0..items).all(|i| used.contains(&i)))
}

#[test]
fn every_repository_workbook_is_written_as_ooxml_edit_writes_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut text = String::new();
    std::fs::File::open(root.join("crates/ooxml-oracle/frozen/xlsx-agent/edits.jsonl"))
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let (mut workbooks, mut parts, mut found, mut compacted) = (0usize, 0usize, Vec::new(), 0usize);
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
            let compaction = differing
                .iter()
                .all(|n| n.as_str() == "xl/sharedStrings.xml" || n.starts_with("xl/worksheets/"))
                && every_item_used(&saved) == Some(true);
            if !compaction {
                found.push(format!("{file}: parts {differing:?} differ"));
            }
            compacted += usize::from(compaction);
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
    eprintln!("{workbooks} workbooks, {parts} parts, {compacted} with their shared strings compacted");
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
