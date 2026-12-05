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
use ooxml_sheets::source::{read_cached, Counted, SourceRows};
use ooxml_tools::datasets::{Cache, Dataset};
use ooxml_tools::sources::Cell;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_tools_sheets::source_error;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Where a source's internal errors say they came from.
const WHERE: &str = "session-sheets source";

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
    let read = book
        .read()
        .map_err(|e| ToolError::internal(e.to_string(), "session-sheets:source"))?;
    let rows = read_cached(
        read.workbook(),
        read.regions(),
        &table,
        settings,
        max_cells,
        read.sources(),
    )
    .and_then(SourceRows::trusted)
    .map_err(source_error)?;
    to_dataset(rows)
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
