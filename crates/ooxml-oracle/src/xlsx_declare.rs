//! Declared tables' side of the differential (`python/xlsx_declare_diff.py`): what
//! `ooxml_sheets::declare::declare_tables` makes of each `(file, declarations)` of xlsx-agent
//! 0.1's dump -- each table declared (kind, name, sheet, area, rows, columns, key, flags,
//! headers, notes, description, shape, capacity, derived fields, span, where it lies) and the
//! sheets withheld -- or the refusal's code, path, message and options.

use ooxml_opc::Limits;
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::declare::{declare_tables, DeclareError};
use ooxml_sheets::source::{Region, Regions, SourceCache};
use ooxml_sheets::{Area, Workbook};
use ooxml_tools_sheets::config::{declarations, Declared};
use serde_json::{json, Value};
use std::sync::Arc;

fn area(area: Area) -> Value {
    json!([area.first.row, area.first.column, area.last.row, area.last.column])
}

fn region(region: &Region) -> Value {
    let span = region.span.as_ref().map(|span| {
        json!({
            "parts": span.parts.iter().map(|p| json!([p.sheet, p.header, p.first, p.last, p.end])).collect::<Vec<_>>(),
            "columns": span.columns, "header_rows": span.header_rows, "left": span.left,
            "right": span.right, "hidden": span.hidden,
        })
    });
    json!({
        "kind": region.kind.as_str(), "name": region.name, "sheet": region.sheet,
        "area": area(region.area), "header_rows": region.header_rows, "columns": region.columns,
        "key": region.key, "flags": region.flags.iter().map(|(c, a)| json!([c, a])).collect::<Vec<_>>(),
        "headers": region.headers, "notes": region.notes, "about": region.about,
        "shape": region.shape.as_str(), "capacity": region.capacity, "derived": region.derived,
        "span": span, "where": region.whereabouts(),
    })
}

/// What declaring `given` on `workbook` gives, in the dump's shape.
#[must_use]
pub fn declare(workbook: &Workbook, given: &Value) -> Value {
    match declared(workbook, given) {
        Ok(regions) => shown(&regions),
        Err(refused) => refused,
    }
}

/// The regions of `workbook` with `given` declared on it; the refusal in the dump's shape.
///
/// # Errors
/// The declarations' refusal, as the dump writes it.
pub fn declared(workbook: &Workbook, given: &Value) -> Result<Regions, Value> {
    let parsed = declarations(given).map_err(|e| {
        json!({"error": "DeclarationError", "code": e.code, "path": e.path, "message": e.message, "valid_options": e.valid_options})
    })?;
    let tables: Vec<_> = parsed
        .iter()
        .filter_map(|d| {
            if let Declared::Table(t) = d {
                Some(t.clone())
            } else {
                None
            }
        })
        .collect();
    let hidden: Vec<_> = parsed
        .iter()
        .filter_map(|d| {
            if let Declared::Hidden(h) = d {
                Some(h.clone())
            } else {
                None
            }
        })
        .collect();
    let (settings, cache) = (ReadSettings::default(), SourceCache::default());
    let (versions, never) = (Versions::default(), ooxml_base::NeverCancel);
    let made = declare_tables(workbook, &tables, &hidden, (&settings, &cache), &versions, &never);
    made.map(|made| made.regions).map_err(|error| match error {
        DeclareError::Refused(e) => {
            json!({"error": "DeclarationError", "code": e.code, "path": e.path, "message": e.message, "valid_options": e.valid_options.iter().take(50).collect::<Vec<_>>()})
        }
        other => json!({"error": "Unreadable", "message": other.to_string()}),
    })
}

fn shown(regions: &Regions) -> Value {
    json!({
        "regions": regions.declared().iter().map(region).collect::<Vec<_>>(),
        "tables": regions.tables().map(|t| t.name.clone()).collect::<Vec<_>>(),
        "withheld": regions.withheld_sheets().iter().collect::<Vec<_>>(),
    })
}

/// `xlsx-declare REF.jsonl`: each of 0.1's declarations, declared here, one JSON line each.
///
/// # Errors
/// A file that cannot be read.
pub fn run(args: &[String]) -> Result<(), String> {
    let reference = args.first().ok_or("xlsx-declare REF.jsonl")?;
    let text = std::fs::read_to_string(reference).map_err(|e| format!("{reference}: {e}"))?;
    let mut current: Option<(String, Result<Workbook, String>)> = None;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let entry: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let (Some(file), Some(given)) = (entry.get("file").and_then(Value::as_str), entry.get("declarations")) else {
            continue;
        };
        if current.as_ref().is_none_or(|(f, _)| f != file) {
            let opened = std::fs::read(file)
                .map_err(|e| e.to_string())
                .and_then(|b| Workbook::open_checked(Arc::from(b), &Limits::default()).map_err(|e| e.to_string()));
            current = Some((file.to_owned(), opened));
        }
        let mut out = match current.as_ref().map(|(_, w)| w) {
            Some(Ok(workbook)) => declare(workbook, given),
            Some(Err(e)) => json!({"error": "OpenError", "message": e}),
            None => Value::Null,
        };
        if let Some(object) = out.as_object_mut() {
            object.insert("file".into(), Value::from(file));
            object.insert("declarations".into(), given.clone());
        }
        println!("{out}");
    }
    Ok(())
}
