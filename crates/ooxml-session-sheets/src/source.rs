//! Owns: the rows a `t:` address names in a workbook version, as another document's call
//! reads them (X1): [`dataset`] reads them with `ooxml_sheets::source` -- each table's cells
//! kept for the version ([`SourceCache`], in its [`Book`]) -- and hands them over as a
//! [`Dataset`] in the shape xlsx-agent 0.1's resolver gave (`table_dataset`: values, each
//! value's source, the key column first, type labels, number formats, formula caches); a
//! refusal as 0.1's `tool_error` made it (`REGION_CODES`, `NameNotFound`, a header's `reason`).
//! A defined name, a sheet-scoped name and a detected
//! region are sources as tables are (E2).
//! A declared table's cleaned values come with 0.1's `{"cleaned": ...}` detail and its
//! `CleanedWarning`s, which the call's reply carries after the tool's own warnings.
//!
//! A formula cell without a saved value Excel would keep has its calculated value, as in
//! `xlsx_read`, and nothing is said of it (the user's ruling); one not calculated has its
//! saved value, a missing one or one an edit outdated blank, said once in the reply's warnings
//! ([`unverified_warning`]: how many by cache, the first cells, why, where to see each one's);
//! nothing is marked in the document (`stale-saved-values-served-2026-12-12`).
//!
//! Must not: decide which value a formula cell has.

use crate::book::Book;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address};
use ooxml_sheets::book::Cache as SavedValue;
use ooxml_sheets::calculated::{Seen, Versions};
use ooxml_sheets::cells::{CellData, ReadSettings};
use ooxml_sheets::clean::UNMATCHED;
use ooxml_sheets::source::{read_cached, Counted, SourceRows, TableReading, Uncalculable, Unverified};
use ooxml_tools::datasets::{Cache, Dataset};
use ooxml_tools::keys::near_note;
use ooxml_tools::sources::{Cell, NearRead};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_tools_sheets::source_error;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Where a source's internal errors say they came from.
const WHERE: &str = "session-sheets source";
/// The most reasons the warning lists.
const REASONS: usize = 3;

/// The rows `address` names in `book`, read with `settings`, at most `max_cells` values
/// where given, a formula's value calculated where Excel would not keep the saved one (what the
/// version keeps of it in `versions`), until `cancel` ends it; the others said
/// ([`unverified_warning`]).
///
/// # Errors
/// The refusal, as a tool error.
pub(crate) fn dataset(
    book: &Book,
    address: &str,
    max_cells: Option<usize>,
    (settings, versions, cancel): (&ReadSettings, &Versions, &dyn Cancel),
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
    let seen = Seen::default();
    let on = TableReading::new(
        (read.workbook(), read.regions()),
        (settings, read.sources()),
        versions,
        cancel,
    )
    .noting(&seen);
    let rows = read_cached(on, &table, max_cells).map_err(source_error)?;
    Ok(to_dataset(rows)?.with_resting(seen.resting(settings.now)))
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
        .unverified
        .as_ref()
        .map(|u| unverified_warning(&rows.address, u))
        .into_iter()
        .chain(rows.warnings.iter().map(|w| format!("{CLEANED_WARNING}: {w}")))
        .collect();
    let near = (!rows.near.is_empty()).then(|| NearRead {
        address: rows.address.clone(),
        note: near_note(
            &rows.address,
            rows.near.iter().map(|k| (k.asked.as_str(), k.used.as_str())),
        ),
    });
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
        .with_warnings(warnings)
        .with_near(near);
    Ok(match detail {
        Some(detail) => dataset.with_detail(Arc::new(detail)),
        None => dataset,
    })
}

/// What a reply says of the formula values read whose saved value Excel would not keep
/// (`stale-saved-values-served-2026-12-12`): how many by cache as `xlsx_read` marks each
/// (`Cache::as_read`), the first cells with theirs and how many more, and the read that
/// shows every cell's.
fn unverified_warning(address: &str, unverified: &Unverified) -> String {
    let mut states: Vec<(&str, usize)> = Vec::new();
    for (cache, n) in &unverified.states {
        let state = match cache {
            SavedValue::Outdated => "outdated",
            cache => cache.as_read(),
        };
        match states.iter_mut().find(|(s, _)| *s == state) {
            Some((_, count)) => *count += n,
            None => states.push((state, *n)),
        }
    }
    let states: Vec<String> = states
        .iter()
        .map(|(state, n)| match *state {
            "absent" => format!("{n} absent, placed blank"),
            "outdated" => format!("{n} outdated by an edit, placed blank until Excel calculates it"),
            state => format!("{n} {state}"),
        })
        .collect();
    let cells: Vec<String> = unverified
        .cells
        .iter()
        .map(|(cell, cache)| format!("{cell} {}", cache.as_read()))
        .collect();
    let more = unverified.count.saturating_sub(unverified.cells.len());
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    let why: Vec<String> = unverified.why.entries.iter().take(REASONS).map(reason).collect();
    let why = if why.is_empty() {
        String::new()
    } else {
        format!("; not calculated: {}", why.join(", "))
    };
    let noun = if unverified.count == 1 {
        "formula cell"
    } else {
        "formula cells"
    };
    format!(
        "{address}: {} {noun} served unverified saved values ({}): {}{more}{why}; xlsx_read {address} shows each cell's cache",
        unverified.count,
        states.join(", "),
        cells.join(", ")
    )
}

/// Why cells are not calculated, as the warning says it: the reason, the name it is about, the
/// first cell it arose in and, for more than one, how many cells.
pub(crate) fn reason(why: &Uncalculable) -> String {
    let name = if why.name.is_empty() {
        String::new()
    } else {
        format!(" {}", why.name)
    };
    let count = if why.count > 1 {
        format!(" ({} cells)", why.count)
    } else {
        String::new()
    };
    format!("{}{name} at {}{count}", why.reason, why.at)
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

#[cfg(test)]
mod tests {
    use super::unverified_warning;
    use ooxml_sheets::book::{Cache, StaleReason};
    use ooxml_sheets::source::{Unverified, UNVERIFIED_LISTED};

    /// `n` cells of column C from row 2, the last one absent, the rest edited since.
    fn unverified(n: usize) -> Unverified {
        let edited = Cache::Stale(StaleReason::EditedSinceCalculation);
        let mut out = Unverified {
            states: vec![(edited, n - 1), (Cache::Absent, 1)],
            ..Unverified::default()
        };
        for row in 0..n {
            let cache = if row + 1 == n { Cache::Absent } else { edited };
            if out.cells.len() < UNVERIFIED_LISTED {
                out.cells.push((format!("Data!C{}", row + 2), cache));
            }
        }
        out.count = n;
        out
    }

    #[test]
    fn the_warning_counts_by_state_and_lists_the_first_cells_as_xlsx_read_marks_them() {
        assert_eq!(
            unverified_warning("t:Sales", &unverified(2)),
            "t:Sales: 2 formula cells served unverified saved values (1 invalidated, 1 absent, placed blank): \
             Data!C2 invalidated, Data!C3 absent; xlsx_read t:Sales shows each cell's cache"
        );
    }

    #[test]
    fn the_warning_lists_at_most_ten_cells_and_counts_the_rest() {
        let said = unverified_warning("t:Sales", &unverified(25));
        assert!(said.starts_with("t:Sales: 25 formula cells served unverified saved values (24 invalidated, 1 absent, placed blank): Data!C2 invalidated,"), "{said}");
        assert!(said.contains("Data!C11 invalidated and 15 more;"), "{said}");
        assert!(!said.contains("Data!C12"), "{said}");
    }

    #[test]
    fn a_workbook_saved_by_another_application_is_said_cached_unverified_as_xlsx_read_says_it() {
        let recalculated = Cache::Stale(StaleReason::RecalculatedOnOpen);
        let one = Unverified {
            states: vec![(recalculated, 1)],
            cells: vec![("Data!C2".into(), recalculated)],
            count: 1,
            ..Unverified::default()
        };
        assert_eq!(
            unverified_warning("t:Sales[Revenue]", &one),
            "t:Sales[Revenue]: 1 formula cell served unverified saved values (1 cached_unverified): \
             Data!C2 cached_unverified; xlsx_read t:Sales[Revenue] shows each cell's cache"
        );
    }
}
