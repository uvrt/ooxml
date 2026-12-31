//! Owns: `xlsx_query` of a dataset (`d:by_region`, xlsx-agent 0.1.43's `_query_dataset` over
//! `query.dataset_matches`): its rows as a table's, filtered and sorted as a table's are,
//! each value with its `d:` address, paged as a table's query is; `dataset` says where it
//! came from and whether it is stale. The values tested are the dataset's as it reports them,
//! each typed as a dataset's values are (a column's label first).
//!
//! Must not: read a workbook, or keep or change a dataset.

use super::matches::{matches, Rows, Typed};
use super::{dumps, filters, listed, loosely, paged, sorts, summary, Query};
use crate::args::XlsxQuery;
use crate::call::Asked;
use crate::dataset::DatasetTable;
use crate::read::dataset::{dataset_error, page_values, start_at, Named};
use crate::read::size::size;
use ooxml_sheets::address::Kind;
use ooxml_sheets::source::Uncalculated;
use ooxml_tools::datasets::DatasetAccess;
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};

/// Why a dataset's values are not calculated: it holds values, no formulas.
const NOTHING: Uncalculated = Uncalculated {
    entries: Vec::new(),
    more: 0,
};

/// A dataset's rows, as a query passes over them.
struct DatasetRows<'t, 'd> {
    table: &'t DatasetTable<'d>,
    asked: Asked<'t>,
}

impl Rows for DatasetRows<'_, '_> {
    fn columns(&self) -> &[String] {
        self.table.columns()
    }

    fn column(&self, name: &str) -> Result<usize, ToolError> {
        self.table
            .column_index(name)
            .map_err(|e| dataset_error(self.asked, self.table, e))
    }

    fn count(&self) -> usize {
        self.table.rows()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Typed, ToolError> {
        Ok(Typed {
            json: self.table.value(position, offset, None).json(),
            row: u64::try_from(position).unwrap_or(u64::MAX),
        })
    }

    fn date1904(&self) -> bool {
        self.table.date1904()
    }

    fn none_unchecked(&self) -> bool {
        false
    }
}

/// `xlsx_query` of a `d:` table (see the module's notes).
///
/// # Errors
/// No such dataset; an address naming part of one; a column it does not have; a filter or
/// sort key refused; a cursor of another query.
pub(crate) fn query_dataset(args: &XlsxQuery, asked: Asked<'_>, access: &dyn DatasetAccess) -> Result<Done, ToolError> {
    let named = Named::of(access, &args.table, "table")?;
    let table = named.table();
    let label = format!("d:{}", table.id);
    if named.address.kind() != Kind::Dataset {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("xlsx_query takes a whole dataset ({label}); name its columns in columns"),
            WayOut::names([label.clone()]).unwrap_or_else(|| WayOut::one(Value::from(label.as_str()))),
        )
        .at("table"));
    }
    let names = selected(asked, &table, args.columns.as_deref())?;
    let offsets: Vec<usize> = names.iter().filter_map(|n| table.column_index(n).ok()).collect();
    let (where_, sort) = (listed(asked, "where"), listed(asked, "sort"));
    let mut key = String::new();
    dumps(
        &json!([
            label,
            named.entry.defined_at.as_deref().map(python_moment),
            named.entry.version,
            table.rows(),
            names,
            where_,
            sort
        ]),
        &mut key,
    );
    let rows = DatasetRows { table: &table, asked };
    let found = matches(&rows, &filters(&where_), &sorts(&sort)).map_err(|e| e.tool_error(asked))?;
    let at = start_at(
        asked,
        args.cursor.as_deref(),
        &key,
        (found.rows.len(), names.len()),
        Some(&label),
    )?;
    let query = Query {
        label,
        key,
        names,
        at,
        count: table.rows(),
    };
    let mut data = Map::new();
    data.insert("target".into(), Value::from(query.label.as_str()));
    data.insert("dataset".into(), named.about());
    let mut names_cut = 0;
    let listed_names: Value = query.names.iter().map(|n| Value::from(n.as_str())).collect();
    if size(&listed_names) <= asked.limits.result_chars / 4 {
        data.insert("columns".into(), listed_names);
    } else {
        names_cut = query.names.len();
    }
    if !found.types.is_empty() {
        let types: Map<String, Value> = found.types.iter().map(|(c, t)| (c.clone(), Value::from(*t))).collect();
        data.insert("types".into(), Value::Object(types));
    }
    for (name, counts) in [("not_compared", &found.not_compared), ("loosened", &found.loosened)] {
        if !counts.is_empty() {
            let out: Map<String, Value> = counts.iter().map(|(c, n)| (c.clone(), n.json())).collect();
            data.insert(name.into(), Value::Object(out));
        }
    }
    let mut warnings = found.notes.clone();
    if found.rows.is_empty() {
        warnings.extend(loosely(&rows, &where_));
    }
    found.filters.report(&mut data, &mut warnings);
    data.insert("rows".into(), Value::Array(Vec::new()));
    if found.rows.is_empty() {
        let mut done = Done::new(summary(&query.label, 1, 0, 0, query.count, false));
        done.data = Some(Value::Object(data).into());
        done.total = Some(0);
        done.warnings = warnings;
        return Ok(done);
    }
    let values = |page: &[usize]| Ok(page_values(&table, page, &offsets, None));
    let from = (&query, &found, &NOTHING);
    paged(asked, args, &values, from, (data, names_cut, warnings))
}

/// The columns named, as the dataset spells them, each once in the order first named; every
/// column when none are (0.1's `select`).
fn selected(asked: Asked<'_>, table: &DatasetTable<'_>, columns: Option<&[String]>) -> Result<Vec<String>, ToolError> {
    let mut names: Vec<String> = Vec::new();
    for name in columns.into_iter().flatten() {
        let index = table.column_index(name).map_err(|e| dataset_error(asked, table, e))?;
        let column = table.columns().get(index).cloned().unwrap_or_default();
        if !names.contains(&column) {
            names.push(column);
        }
    }
    if names.is_empty() {
        names = table.columns().to_vec();
    }
    Ok(names)
}

/// The session clock's time (`2026-01-05T09:00:00Z`) as 0.1 wrote it in a query's key
/// (`str` of an aware datetime, `2026-01-05 09:00:00+00:00`), so a cursor is the one 0.1
/// gave; any other text as it is.
fn python_moment(at: &str) -> String {
    match at.strip_suffix('Z') {
        Some(clock) if clock.len() == 19 && clock.as_bytes().get(10) == Some(&b'T') => {
            format!(
                "{} {}+00:00",
                clock.get(..10).unwrap_or_default(),
                clock.get(11..).unwrap_or_default()
            )
        }
        _ => at.to_owned(),
    }
}
