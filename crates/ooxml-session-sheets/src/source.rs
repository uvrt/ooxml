//! Owns: the rows a `t:` address names in a workbook version, as another document's call
//! reads them (X1): [`dataset`] reads them with `ooxml_sheets::source` -- each table's cells
//! kept for the version ([`SourceCache`], in its [`Book`]) -- and hands them over as a
//! [`Dataset`] in the shape xlsx-agent 0.1's resolver gave (`table_dataset`: values, each
//! value's source, the key column first, type labels, number formats, formula caches); a
//! refusal as 0.1's `tool_error` made it (`REGION_CODES`, `NameNotFound`, a header's `reason`),
//! and the one 0.1 did not have: saved values Excel would not keep
//! (`stale-saved-values-refused-2026-12-02`). A defined name, a sheet-scoped name and a detected
//! region are sources as tables are (E2).
//! A declared table's cleaned values come with 0.1's `{"cleaned": ...}` detail and its
//! `CleanedWarning`s, which the call's reply carries after the tool's own warnings.
//!
//! Must not: recalculate a formula, or serve a saved value Excel would not keep.

use crate::book::Book;
use ooxml_sheets::address::{parse_address, Address};
use ooxml_sheets::cells::{CellData, ReadSettings};
use ooxml_sheets::clean::UNMATCHED;
use ooxml_sheets::source::{read_cached, Counted, SourceError, SourceErrorKind, SourceRows};
use ooxml_tools::datasets::{Cache, Dataset};
use ooxml_tools::sources::Cell;
use ooxml_tools::{Failure, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Where a source's internal errors say they came from.
const WHERE: &str = "session-sheets source";
/// The way out of a stale saved value.
pub const RESAVE: &str = "open and save the workbook in Excel, then try again";
/// The most options a refusal lists, as 0.1 cut them.
const OPTIONS: usize = 50;

/// The rows `address` names in `book`, read with `settings`, at most `max_cells` values
/// where given; saved values only where Excel keeps them.
///
/// # Errors
/// The refusal, as a tool error.
pub(crate) fn dataset(
    book: &Book,
    address: &str,
    settings: &ReadSettings,
    max_cells: Option<usize>,
) -> Result<Dataset, ToolError> {
    let table = match parse_address(address) {
        Ok(Address::Table(table)) => table,
        Ok(_) => return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "rows come from a table, name or region: t:Products, t:Products[Price] or t:Products/{SKU-0003,SKU-0007}",
            WayOut::one(Value::from("describe")),
        )),
        Err(error) => {
            let error_way = WayOut::options(error.valid_options.iter().map(|o| Value::from(o.as_str())).collect())
                .unwrap_or_else(|| WayOut::one(Value::from("describe")));
            let mut out = ToolError::refusal(Refusal::InvalidArguments, error.message, error_way);
            if let Some(position) = error.position {
                out = out.with_detail("position", Value::from(position));
            }
            return Err(out);
        }
    };
    let rows = read_cached(
        book.workbook(),
        book.regions(),
        &table,
        settings,
        max_cells,
        book.sources(),
    )
    .and_then(SourceRows::trusted)
    .map_err(tool_error)?;
    to_dataset(rows)
}

/// A refused source as 0.1's `tool_error` made it.
fn tool_error(error: SourceError) -> ToolError {
    let options = || -> Vec<Value> {
        error
            .valid_options
            .iter()
            .take(OPTIONS)
            .map(|o| Value::from(o.as_str()))
            .collect()
    };
    let way_out = || WayOut::options(options()).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    match &error.kind {
        SourceErrorKind::NotFound { what } => ToolError::refusal(Refusal::NotFound, error.message.clone(), way_out())
            .with_detail("what", Value::from(*what)),
        SourceErrorKind::Region(code) => {
            let refused = match *code {
                "ambiguous_name" | "duplicate_key" => Some(Refusal::Ambiguous),
                "scoped_name" | "position_out_of_range" | "no_header" => Some(Refusal::NotFound),
                "not_rows" | "no_key_set" | "bad_name" | "headers_required" | "bad_headers" => {
                    Some(Refusal::InvalidArguments)
                }
                "too_many_cells" => None,
                _ => Some(Refusal::Refused),
            };
            let out = match refused {
                Some(refused) => ToolError::refusal(refused, error.message.clone(), way_out()),
                None => ToolError::failure(Failure::Limit, error.message.clone()),
            }
            .with_detail("code", Value::from(*code));
            match error.reason {
                Some(reason) => out.with_detail("reason", Value::from(reason)),
                None => out,
            }
        }
        SourceErrorKind::Stale { cache, cells, count } => ToolError::refusal(
            Refusal::Refused,
            error.message.clone(),
            WayOut::one(Value::from(RESAVE)),
        )
        .with_detail("code", Value::from("stale_saved_values"))
        .with_detail("cache", Value::from(cache.as_str()))
        .with_detail("reason", Value::from(stale_reason(*cache)))
        .with_detail("cells", Value::from(cells.clone()))
        .with_detail("count", Value::from(*count)),
        SourceErrorKind::Unreadable => ToolError::internal(error.message.clone(), WHERE),
    }
}

/// Why a cache is not trusted, as a refusal's `details` names it.
fn stale_reason(cache: ooxml_sheets::book::Cache) -> &'static str {
    match cache {
        ooxml_sheets::book::Cache::Stale(reason) => reason.as_str(),
        other => other.as_str(),
    }
}

/// A value as 0.1's dataset held it: a number as stored, a date or time its ISO text, an
/// error its code, a blank `None`.
fn cell(value: &CellData) -> Cell {
    match value {
        CellData::Blank => Cell::Blank,
        CellData::Integer(n) => Cell::Int(n.to_string()),
        CellData::Float(f) => Cell::Float(*f),
        CellData::Text(text) => Cell::Text(text.clone()),
        CellData::Bool(b) => Cell::Bool(*b),
    }
}

/// The rows as a dataset.
fn to_dataset(rows: SourceRows) -> Result<Dataset, ToolError> {
    let internal = |e: ooxml_tools::datasets::DatasetError| ToolError::internal(e.0, WHERE);
    let detail = cleaned_detail(&rows);
    let warnings = rows
        .warnings
        .iter()
        .map(|w| format!("{CLEANED_WARNING}: {w}"))
        .collect();
    let values = rows
        .rows
        .iter()
        .map(|row| row.iter().map(|v| cell(&v.v)).collect())
        .collect();
    let sources = rows
        .sources
        .into_iter()
        .map(|row| row.into_iter().map(|s| vec![s]).collect())
        .collect();
    let counts: Vec<(&str, i64)> = rows
        .cache
        .iter()
        .map(|(status, n)| (*status, i64::try_from(*n).unwrap_or(i64::MAX)))
        .collect();
    let dataset = Dataset::new(rows.columns, values)
        .and_then(|d| d.with_sources(sources))
        .and_then(|d| d.with_keys(usize::from(rows.key_first)))
        .and_then(|d| d.with_types(rows.types.iter().map(|t| t.map(str::to_owned)).collect()))
        .and_then(|d| d.with_formats(rows.formats))
        .map_err(internal)?;
    let dataset = dataset
        .with_cache(Cache::new(&counts).map_err(internal)?)
        .with_warnings(warnings);
    Ok(match detail {
        Some(detail) => dataset.with_detail(Arc::new(detail)),
        None => dataset,
    })
}

/// The warning class 0.1's dispatcher named a cleaned table's warnings by.
const CLEANED_WARNING: &str = "CleanedWarning";

/// 0.1's `detail` of a dataset with cleaned values: `{"cleaned": Count}`, and
/// `extract_unmatched` where an extract found no value; `None` when none was cleaned.
fn cleaned_detail(rows: &SourceRows) -> Option<Value> {
    let count = |c: &Counted| json!({"count": c.count, "first": c.cells});
    let cleaned = rows.cleaned.as_ref()?;
    let mut detail = Map::new();
    detail.insert("cleaned".into(), count(cleaned));
    if let Some(unmatched) = &rows.unmatched {
        detail.insert(UNMATCHED.into(), count(unmatched));
    }
    Some(Value::Object(detail))
}
