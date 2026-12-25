//! A workbook source's side of the differential (`python/xlsx_sources_diff.py`): the rows
//! `ooxml_sheets::source::read_source` reads for each `(file, address)` of xlsx-agent 0.1's
//! dump, in its shape -- columns, rows, sources, key first, types, formats, caches, and the
//! whole table's shown text -- or the refusal's kind, code, message and options; `stale`
//! counts the values the reader would refuse to serve (0.1 served them).
//!
//! `xlsx-sources REF.jsonl` writes one JSON line per read; `xlsx-sources --bench FILE ADDRESS`
//! times opening, reading and querying one source.

use ooxml_base::NeverCancel;
use ooxml_opc::Limits;
use ooxml_sheets::address::{parse_address, Address};
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::{CellData, ReadSettings, ValueType};
use ooxml_sheets::source::{
    read_cached, Block, Counted, Regions, SourceCache, SourceError, SourceErrorKind, SourceRows, TableReading,
};
use ooxml_sheets::Workbook;
use ooxml_tools_sheets::config::{declarations, redaction};
use serde_json::{json, Map, Value};
use std::sync::Arc;

fn data(v: &CellData) -> Value {
    match v {
        CellData::Blank => Value::Null,
        CellData::Integer(n) => i64::try_from(*n).map_or_else(|_| Value::from(n.to_string()), Value::from),
        CellData::Float(f) => json!(f),
        CellData::Text(t) => Value::from(t.as_str()),
        CellData::Bool(b) => Value::from(*b),
    }
}

fn error(e: &SourceError) -> Value {
    let (kind, code, what) = match &e.kind {
        SourceErrorKind::NotFound { what } => ("NameNotFound", None, Some(*what)),
        SourceErrorKind::Region(code) => ("RegionError", Some(*code), None),
        SourceErrorKind::NoCells => ("NoCells", None, None),
        SourceErrorKind::Unreadable => ("Unreadable", None, None),
        SourceErrorKind::Stopped => ("Stopped", None, None),
    };
    json!({"error": kind, "code": code, "what": what, "reason": e.reason, "message": e.message,
           "valid_options": e.valid_options.iter().take(50).collect::<Vec<_>>()})
}

fn rows(found: &SourceRows) -> Value {
    let cache: Map<String, Value> = found
        .cache
        .iter()
        .map(|(k, n)| ((*k).to_owned(), Value::from(*n)))
        .collect();
    let shown: Vec<Value> = found
        .rows
        .iter()
        .map(|row| {
            Value::from(
                row.iter()
                    .map(|v| match v.t {
                        ValueType::Number | ValueType::Percent => v.shown.clone().map_or(Value::Null, Value::from),
                        _ => Value::Null,
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    json!({
        "columns": found.columns,
        "rows": found.rows.iter().map(|r| r.iter().map(|v| data(&v.v)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "sources": found.sources,
        "key_first": found.key_first,
        "types": found.types,
        "formats": found.formats,
        "cache": cache,
        "stale": found.unverified.as_ref().map_or(0, |s| s.count),
        "stale_reason": found.unverified.as_ref().and_then(|s| match s.states.first() {
            Some((ooxml_sheets::book::Cache::Stale(reason), _)) => Some(reason.as_str()),
            _ => None,
        }),
        "shown": shown,
        "cleaned": cleaned(found),
        "warnings": found.warnings,
    })
}

/// 0.1's `detail` of cleaned values: `{"cleaned": {"count", "first"}}`, and
/// `extract_unmatched`; `None` when none was cleaned.
fn cleaned(found: &SourceRows) -> Value {
    let count = |c: &Counted| json!({"count": c.count, "first": c.cells});
    let Some(cleaned) = &found.cleaned else {
        return Value::Null;
    };
    let mut detail = Map::new();
    detail.insert("cleaned".into(), count(cleaned));
    if let Some(unmatched) = &found.unmatched {
        detail.insert(ooxml_sheets::clean::UNMATCHED.into(), count(unmatched));
    }
    Value::Object(detail)
}

/// One read: the rows `address` names in `workbook`, or the refusal.
#[must_use]
pub fn read(workbook: &Workbook, address: &str) -> Value {
    read_with(workbook, address, &SourceCache::default())
}

/// [`read`], the tables' cells kept in `cache` (this workbook's).
fn read_with(workbook: &Workbook, address: &str, cache: &SourceCache) -> Value {
    match Regions::of(workbook) {
        Ok(regions) => read_in(workbook, &regions, address, cache),
        Err(e) => error(&SourceError::from(e)),
    }
}

/// [`read_with`] among `regions` (the workbook's, with any tables declared on it).
fn read_in(workbook: &Workbook, regions: &Regions, address: &str, cache: &SourceCache) -> Value {
    let table = match parse_address(address) {
        Ok(Address::Table(table)) => table,
        Ok(_) => return json!({"error": "AddressError", "message": "not a t: address"}),
        Err(e) => {
            return json!({"error": "AddressError", "message": e.to_string(),
                          "valid_options": e.valid_options.iter().take(50).collect::<Vec<_>>()})
        }
    };
    let (settings, versions) = (ReadSettings::default(), Versions::default());
    let on = TableReading::new((workbook, regions), (&settings, cache), &versions, &NeverCancel);
    match read_cached(on, &table, None) {
        Ok(found) => rows(&found),
        Err(e) => error(&e),
    }
}

/// One sheet's blocks as 0.1's dump gives them: a region's address, kind, range, columns,
/// key, shape, title, flags with their counts and data rows; an unclear block's address and
/// reason; or the refusal.
fn blocks(workbook: &Workbook, regions: &Regions, sheet: &str, cache: &SourceCache) -> Value {
    match regions.blocks(workbook, sheet, cache, &ReadSettings::default()) {
        Ok(found) => {
            let blocks: Vec<Value> = found
                .iter()
                .map(|block| match block {
                    Block::Unclear { address, reason } => json!([address, reason]),
                    Block::Region(r) => json!([
                        r.whole_text(),
                        r.kind.as_str(),
                        r.whereabouts(),
                        r.columns,
                        r.key,
                        r.shape.as_str(),
                        r.title,
                        r.problems()
                            .iter()
                            .map(|(c, a, n)| json!([c, a, n]))
                            .collect::<Vec<_>>(),
                        r.rows(),
                    ]),
                })
                .collect();
            json!({ "blocks": blocks })
        }
        Err(e) => error(&e),
    }
}

/// The workbook at `path`, every text it gives redacted by the declarations in
/// `XLSX_SOURCES_REDACT` when set (the differential with redaction on).
fn open(path: &str) -> Result<Workbook, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let workbook = Workbook::open_checked(Arc::from(bytes), &Limits::default()).map_err(|e| format!("{path}: {e}"))?;
    let Ok(given) = std::env::var(REDACT) else {
        return Ok(workbook);
    };
    let given: Value = serde_json::from_str(&given).map_err(|e| format!("{REDACT}: {e}"))?;
    let declared = declarations(&given).map_err(|e| format!("{REDACT}: {}", e.message))?;
    let redaction = redaction(&declared).map_err(|e| format!("{REDACT}: {}", e.message))?;
    Ok(workbook.with_redaction(redaction))
}

/// The variable naming the redaction every workbook is read with (declarations, as JSON).
const REDACT: &str = "XLSX_SOURCES_REDACT";

/// The best of five timings of `step`, in milliseconds.
fn best(mut step: impl FnMut()) -> f64 {
    (0..5)
        .map(|_| {
            let start = std::time::Instant::now();
            step();
            start.elapsed().as_secs_f64() * 1e3
        })
        .fold(f64::MAX, f64::min)
}

/// `xlsx-sources REF.jsonl`: each of 0.1's reads, read here, one JSON line each;
/// `xlsx-sources --bench FILE ADDRESS...`: opening the workbook, and reading each source.
///
/// # Errors
/// A file that cannot be read or opened.
pub fn run(args: &[String]) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("--bench") {
        let path = args.get(1).ok_or("--bench FILE ADDRESS...")?;
        let bytes: Arc<[u8]> = Arc::from(std::fs::read(path).map_err(|e| format!("{path}: {e}"))?);
        let opened = best(|| {
            std::hint::black_box(Workbook::open_checked(bytes.clone(), &Limits::default()).ok());
        });
        println!("{path}: open {opened:.2} ms");
        for address in args.iter().skip(2) {
            let workbook = Workbook::open_checked(bytes.clone(), &Limits::default()).map_err(|e| e.to_string())?;
            let first = best(|| {
                let fresh = Workbook::open_checked(bytes.clone(), &Limits::default()).ok();
                std::hint::black_box(fresh.map(|w| read(&w, address)));
            });
            let again = best(|| {
                std::hint::black_box(read(&workbook, address));
            });
            let cache = SourceCache::default();
            let kept = best(|| {
                std::hint::black_box(read_with(&workbook, address, &cache));
            });
            let table = match parse_address(address) {
                Ok(Address::Table(table)) => table,
                _ => return Err(format!("{address}: not a t: address")),
            };
            let regions = Regions::of(&workbook).map_err(|e| e.to_string())?;
            let (settings, versions) = (ReadSettings::default(), Versions::default());
            let on = TableReading::new((&workbook, &regions), (&settings, &cache), &versions, &NeverCancel);
            let rows_only = best(|| {
                std::hint::black_box(read_cached(on, &table, None).ok());
            });
            let size = read(&workbook, address)
                .get("rows")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            println!(
                "{address}: {size} rows; open and read {first:.2} ms, read again {again:.2} ms, again with the version's cells kept {kept:.2} ms ({rows_only:.2} ms of it the rows, the rest this harness's JSON)"
            );
        }
        return Ok(());
    }
    replay(args.first().ok_or("xlsx-sources REF.jsonl")?)
}

/// A workbook opened for the dump's reads, its own regions and the cells they read; or why
/// it did not open.
type Opened = Result<(Workbook, Regions, SourceCache), Value>;

/// Each read of the dump `reference` read here, one JSON line each: among the workbook's own
/// tables, or those its line's declarations declare.
fn replay(reference: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(reference).map_err(|e| format!("{reference}: {e}"))?;
    // The workbook read last, its own regions and the cells they read.
    let mut current: Option<(String, Opened)> = None;
    // The declarations last declared, the regions they gave and their cells read.
    let mut declared: Option<(String, Result<Regions, Value>, SourceCache)> = None;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let entry: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let Some(file) = entry.get("file").and_then(Value::as_str) else {
            continue;
        };
        let address = entry.get("address").and_then(Value::as_str);
        let sheet = entry.get("sheet").and_then(Value::as_str);
        if address.is_none() && sheet.is_none() {
            continue;
        }
        if current.as_ref().is_none_or(|(f, _)| f != file) {
            let opened = open(file)
                .map_err(|e| json!({"error": "OpenError", "message": e}))
                .and_then(|w| match Regions::of(&w) {
                    Ok(regions) => Ok((w, regions, SourceCache::default())),
                    Err(e) => Err(error(&SourceError::from(e))),
                });
            current = Some((file.to_owned(), opened));
            declared = None;
        }
        let given = entry.get("declarations");
        let mut out = match (current.as_ref().map(|(_, w)| w), given, address, sheet) {
            (Some(Ok((workbook, regions, cache))), None, None, Some(sheet)) => blocks(workbook, regions, sheet, cache),
            (Some(Ok((workbook, regions, cache))), None, Some(address), _) => {
                read_in(workbook, regions, address, cache)
            }
            (Some(Ok((workbook, _, _))), Some(given), Some(address), _) => {
                let key = given.to_string();
                if declared.as_ref().is_none_or(|(k, _, _)| *k != key) {
                    let regions = crate::xlsx_declare::declared(workbook, given);
                    declared = Some((key, regions, SourceCache::default()));
                }
                match declared.as_ref() {
                    Some((_, Ok(regions), cache)) => read_in(workbook, regions, address, cache),
                    Some((_, Err(refused), _)) => refused.clone(),
                    None => Value::Null,
                }
            }
            (Some(Err(e)), _, _, _) => e.clone(),
            _ => Value::Null,
        };
        if let Some(object) = out.as_object_mut() {
            object.insert("file".into(), Value::from(file));
            if let Some(address) = address {
                object.insert("address".into(), Value::from(address));
            }
            if let Some(sheet) = sheet {
                object.insert("sheet".into(), Value::from(sheet));
            }
            if let Some(given) = given {
                object.insert("declarations".into(), given.clone());
            }
        }
        println!("{out}");
    }
    Ok(())
}
