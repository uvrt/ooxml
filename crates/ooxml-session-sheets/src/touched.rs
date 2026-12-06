//! Owns: what a call on a workbook touched, as xlsx-agent 0.1.43 says it
//! (`tools/docformat.touched`, for the application, never the model): `{"sheet": name}` for
//! each sheet whose part, or a part it draws from (a chart, a drawing, found through the
//! relationships), changed, in the workbook's order; `{"part": name}` for every other part
//! changed (the workbook part, shared strings, styles), the content types aside.
//!
//! Must not: compare cells (a changed sheet's would be read twice).

use ooxml_opc::Package;
use ooxml_sheets::Workbook;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What the call that went from `before` to `after` touched; `book` is `after`'s workbook.
pub(crate) fn touched(book: &Workbook, before: &Package, after: &Package) -> Vec<Value> {
    let names: BTreeMap<&str, &str> = book
        .sheets()
        .iter()
        .filter_map(|s| Some((s.part.as_deref()?, s.name.as_str())))
        .collect();
    let owners = owners(after);
    let main = book.part();
    let mut changed = ooxml_session::changed_parts(before, after);
    changed.sort();
    let mut sheets = BTreeSet::new();
    let mut parts: Vec<String> = Vec::new();
    for part in changed {
        let part = match part.strip_suffix(".rels") {
            Some(rels) => match rels.rsplit_once('/') {
                Some((directory, name)) => {
                    let directory = directory.rsplit_once("_rels").map_or(directory, |(d, _)| d);
                    format!("{directory}{name}").trim_start_matches('/').to_owned()
                }
                None => rels.to_owned(),
            },
            None => part,
        };
        let mut found = Vec::new();
        owner_sheets(&part, &names, &owners, main, &mut BTreeSet::new(), &mut found);
        if !found.is_empty() {
            sheets.extend(found);
        } else if !part.is_empty() && part != "[Content_Types].xml" && !parts.contains(&part) {
            parts.push(part);
        }
    }
    let entry = |key: &str, value: &str| {
        let mut one = Map::new();
        one.insert(key.into(), Value::from(value));
        Value::Object(one)
    };
    names
        .values()
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .filter(|name| sheets.contains(*name))
        .map(|name| entry("sheet", name))
        .chain(parts.iter().map(|part| entry("part", part)))
        .collect()
}

/// The sheets `part` belongs to: itself, or the sheets of the parts relating to it.
fn owner_sheets<'a>(
    part: &str,
    names: &BTreeMap<&str, &'a str>,
    owners: &BTreeMap<String, Vec<String>>,
    main: &str,
    seen: &mut BTreeSet<String>,
    found: &mut Vec<&'a str>,
) {
    if let Some(name) = names.get(part) {
        found.push(name);
        return;
    }
    if !seen.insert(part.to_owned()) {
        return;
    }
    for owner in owners.get(part).into_iter().flatten() {
        if !owner.is_empty() && owner != main {
            owner_sheets(owner, names, owners, main, seen, found);
        }
    }
}

/// Each part's sources: the parts whose relationships target it.
fn owners(package: &Package) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in package.part_names() {
        let Some(rels) = name.strip_suffix(".rels") else {
            continue;
        };
        let source = match rels.rsplit_once('/') {
            Some((directory, file)) => {
                let directory = directory.strip_suffix("_rels").unwrap_or(directory);
                format!("{directory}{file}").trim_start_matches('/').to_owned()
            }
            None => continue,
        };
        let Ok(found) = package.relationships(&source) else {
            continue;
        };
        for rel in found.iter() {
            if let Some(target) = &rel.target_part {
                out.entry(target.clone()).or_default().push(source.clone());
            }
        }
    }
    out
}
