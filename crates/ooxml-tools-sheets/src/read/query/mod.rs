//! Owns: `xlsx_query` of a workbook's table or region (xlsx-agent 0.1.43's `tools/query.py`
//! over `query.py`): the rows that meet every filter, sorted, with the columns asked for,
//! each value typed with its address, paged and cut as `xlsx_read` pages a table (its page,
//! its cursor, its text cuts and `cut.text`); `total` the count of all matches, `types` the
//! type each filtered or sorted column was taken as, `not_compared` and `loosened` per
//! column, and for a query that matches nothing, how many its text filters would match with
//! `loose`. A query's matches are kept for its next pages: the last [`KEPT`] queries of a
//! workbook version ([`Kept`], in the version's cache).
//!
//! The filters, types and sort are [`filter`]'s and [`matches`]'s.
//!
//! A dataset (`d:`) is queried as a table is, no workbook needed ([`dataset`]).
//!
//! Must not: change the workbook; give a filter's value in a summary or an error (a value
//! may be a cell's).

mod dataset;
pub(super) mod filter;
mod matches;

pub(crate) use dataset::query_dataset;

use super::calculate::{served, Calculating};
use super::dataset::start_at;
use super::found::{forms, served_value, table_value};
use super::page::{counted, cut_room, stopped, text_cut, Filled, Filler, Giving, ReadValue, Shown, MARGIN};
use super::size::{cursor_at, dumps, size, At};
use super::{address_error, given, no_datasets, read_error, Annotations, READ_ROWS, TEXT_SHOWN};
use crate::args::XlsxQuery;
use crate::call::{Asked, BookCall};
pub(super) use matches::Count;
use matches::{matches, Filter, Matches, Rows, SortBy, Typed};
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, DATASET_PREFIX};
use ooxml_sheets::clean::{unmatched_warning, UNMATCHED};
use ooxml_sheets::source::{read_table, Region, TableCells, Uncalculated};
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// The types a value has, in the order a tie between them is settled.
pub(crate) const TYPES: [&str; 10] = [
    "number", "percent", "date", "time", "datetime", "text", "bool", "error", "blank", "list",
];

/// The types of a moment.
pub(crate) const MOMENTS: [&str; 3] = ["date", "time", "datetime"];

/// The most first addresses a count lists.
pub(crate) const FIRST: usize = 3;

/// How many queries' matches a workbook version keeps for their next pages, the latest.
pub(crate) const KEPT: usize = 4;

/// A value as a test reads it: its type, its value and its serial.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen<'a> {
    pub(crate) t: &'a str,
    pub(crate) v: &'a Value,
    pub(crate) serial: Option<f64>,
}

impl<'a> Seen<'a> {
    /// What a read gives of a value (`t`, `v`, `serial`).
    pub(crate) fn of(json: &'a Map<String, Value>) -> Seen<'a> {
        Seen {
            t: json.get("t").and_then(Value::as_str).unwrap_or("blank"),
            v: json.get("v").unwrap_or(&Value::Null),
            serial: json.get("serial").and_then(Value::as_f64),
        }
    }
}

/// A query refused (0.1's `QueryError`): `code` says why (`wrong_type`, `bad_filter`,
/// `bad_sort`), `field` the argument at fault; the message names columns, tests and types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueryError(Box<Fault>);

/// What a refused query says (see [`QueryError`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fault {
    pub(crate) code: &'static str,
    pub(crate) message: String,
    pub(crate) field: &'static str,
    pub(crate) column: Option<String>,
    pub(crate) column_type: Option<String>,
    pub(crate) valid_options: Vec<String>,
}

impl QueryError {
    pub(crate) fn new(code: &'static str, message: String) -> QueryError {
        QueryError(Box::new(Fault {
            code,
            message,
            field: "where",
            column: None,
            column_type: None,
            valid_options: Vec::new(),
        }))
    }

    pub(crate) fn column(mut self, column: &str) -> QueryError {
        self.0.column = Some(column.to_owned());
        self
    }

    pub(crate) fn column_type(mut self, column_type: &str) -> QueryError {
        self.0.column_type = Some(column_type.to_owned());
        self
    }

    pub(crate) fn options(mut self, options: &[&str]) -> QueryError {
        self.0.valid_options = options.iter().map(|o| (*o).to_owned()).collect();
        self
    }

    /// As a tool error (0.1's `tool_error` of a `QueryError`): `wrong_type` refused, the
    /// rest invalid arguments, the library's code, column and column type in `details`;
    /// where 0.1 offered no options, the way out is the call made again without the field.
    pub(crate) fn tool_error(self, call: Asked<'_>) -> ToolError {
        let fault = *self.0;
        let code = if fault.code == "wrong_type" {
            Refusal::Refused
        } else {
            Refusal::InvalidArguments
        };
        let way_out = WayOut::names(fault.valid_options.iter().cloned()).unwrap_or_else(|| {
            let mut arguments = call.arguments.clone();
            arguments.remove(fault.field);
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            })
        });
        let mut error = ToolError::refusal(code, fault.message, way_out)
            .at(fault.field)
            .with_detail("code", Value::from(fault.code));
        if let Some(column) = fault.column {
            error = error.with_detail("column", Value::from(column));
        }
        if let Some(column_type) = fault.column_type {
            error = error.with_detail("column_type", Value::from(column_type));
        }
        error
    }
}

impl std::ops::Deref for QueryError {
    type Target = Fault;

    fn deref(&self) -> &Fault {
        &self.0
    }
}

/// Why a pass stopped: a query refused, or a tool error (a column there is not, a part that
/// cannot be read).
#[derive(Debug)]
pub(crate) enum Refused {
    Query(QueryError),
    Tool(ToolError),
}

impl Refused {
    fn tool_error(self, call: Asked<'_>) -> ToolError {
        match self {
            Refused::Query(error) => error.tool_error(call),
            Refused::Tool(error) => error,
        }
    }
}

/// A table's or region's data rows, as a query passes over them.
struct TableRows<'t, 'c> {
    cells: &'t TableCells<'c>,
    call: &'t BookCall<'c>,
}

pub(super) const PLAIN: Shown = Shown {
    formats: false,
    markdown: false,
};

impl Rows for TableRows<'_, '_> {
    fn columns(&self) -> &[String] {
        &self.cells.region.columns
    }

    fn column(&self, name: &str) -> Result<usize, ToolError> {
        self.cells
            .region
            .column_index(name)
            .map_err(|e| read_error(self.call, e))
    }

    fn count(&self) -> usize {
        self.cells.region.rows()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Typed, ToolError> {
        let value = table_value(self.cells, position, offset, PLAIN, self.call)?;
        Ok(Typed {
            row: u64::from(value.place.1.row),
            json: value.json,
        })
    }

    fn date1904(&self) -> bool {
        self.call.book.date1904()
    }

    fn none_unchecked(&self) -> bool {
        true
    }
}

/// The matches of the last [`KEPT`] queries of a workbook version, by query.
#[derive(Debug, Default)]
struct Kept(Mutex<VecDeque<(String, Found)>>);

/// A query's matches, and why cells of the columns it filters and sorts by are not calculated.
type Found = Arc<(Matches, Uncalculated)>;

impl Kept {
    fn get(&self, key: &str) -> Option<Found> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = kept.iter().position(|(k, _)| k == key)?;
        let entry = kept.remove(at)?;
        let found = Arc::clone(&entry.1);
        kept.push_back(entry);
        Some(found)
    }

    fn keep(&self, key: String, found: Found) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(k, _)| *k != key);
        kept.push_back((key, found));
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }
}

/// The call's filters as given, nulls dropped (what a cursor's query is keyed by).
pub(super) fn listed(call: Asked<'_>, name: &str) -> Vec<Map<String, Value>> {
    call.arguments
        .get(name)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_object)
                .map(|item| {
                    item.iter()
                        .filter(|(_, v)| !v.is_null())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The filters of `items` as a pass takes them.
fn filters(items: &[Map<String, Value>]) -> Vec<Filter<'_>> {
    items
        .iter()
        .map(|item| Filter {
            column: item.get("column").and_then(Value::as_str).unwrap_or_default(),
            op: item.get("op").and_then(Value::as_str).unwrap_or_default(),
            value: item.get("value"),
            values: item.get("values").and_then(Value::as_array).map(Vec::as_slice),
            loose: item.get("loose").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect()
}

/// The sort keys of `items` as a pass takes them.
fn sorts(items: &[Map<String, Value>]) -> Vec<SortBy<'_>> {
    items
        .iter()
        .map(|item| SortBy {
            column: item.get("column").and_then(Value::as_str).unwrap_or_default(),
            desc: item.get("desc").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect()
}

/// `xlsx_query`'s handler (see the module's notes).
///
/// # Errors
/// An address that is not a whole table or region; a filter or sort key refused; a cursor of
/// another query; a dataset, not supported yet.
pub(crate) fn xlsx_query(args: &XlsxQuery, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    if args.table.starts_with(DATASET_PREFIX) {
        let access = call.datasets.ok_or_else(|| no_datasets(call.tool))?;
        return query_dataset(args, call.asked(), access);
    }
    let address = match parse_address(&args.table).map_err(address_error)? {
        Address::Table(table) if table.selection().is_whole() => table,
        _ => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "xlsx_query takes a table or region (t:Products); name its columns in columns",
                super::describe(call),
            )
            .at("table"))
        }
    };
    let mut cells = read_table(call.tables(), &address, None).map_err(|e| read_error(call, e))?;
    let region = &cells.region;
    let label = region.whole_text();
    let names = selected(call, region, args.columns.as_deref())?;
    let (where_, sort) = (listed(call.asked(), "where"), listed(call.asked(), "sort"));
    let mut key = String::new();
    dumps(
        &serde_json::json!([label, region.whereabouts(), region.columns, names, where_, sort]),
        &mut key,
    );
    // the columns filtered and sorted by are calculated whole, the others for the page alone
    let tested: Vec<usize> = where_
        .iter()
        .chain(&sort)
        .filter_map(|item| region.column_index(item.get("column")?.as_str()?).ok())
        .collect();
    let matched = matched(call, &mut cells, [&where_, &sort], (&key, &tested))?;
    let (found, uncalculated) = &*matched;
    let region = &cells.region;
    let at = start_at(
        call.asked(),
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
        count: region.rows(),
    };
    let (mut data, names_cut) = head(call, &cells, &query, found);
    let mut warnings = found.notes.clone();
    if found.rows.is_empty() {
        warnings.extend(loosely(&TableRows { cells: &cells, call }, &where_));
        super::calculate::said(&mut data, uncalculated, call.limits.result_chars);
        let mut done = Done::new(summary(&query.label, 1, 0, 0, query.count, false));
        done.data = Some(Value::Object(data).into());
        done.total = Some(0);
        done.warnings = warnings;
        return Ok(done);
    }
    let offsets: Vec<usize> = query
        .names
        .iter()
        .filter_map(|n| cells.region.column_index(n).ok())
        .collect();
    let values = |page: &[usize]| table_values(&cells, page, (&offsets, &tested), call);
    paged(
        call.asked(),
        args,
        &values,
        (&query, found, uncalculated),
        (data, names_cut, warnings),
    )
}

/// The rows of `cells` that match `where_`, in the order of `sort`, their columns `tested`
/// calculated: those kept for the query `key` names, else found now. With no match, the columns
/// are calculated for the notes on it too.
fn matched(
    call: &BookCall<'_>,
    cells: &mut TableCells<'_>,
    [where_, sort]: [&[Map<String, Value>]; 2],
    (key, tested): (&str, &[usize]),
) -> Result<Found, ToolError> {
    let kept = call.sources.kept(|| Ok::<_, ToolError>(Kept::default()))?;
    let known = kept.get(key);
    if known.as_ref().is_none_or(|k| k.0.rows.is_empty()) {
        served(call, cells, tested.iter().copied())?;
    }
    if let Some(found) = known {
        return Ok(found);
    }
    let rows = TableRows { cells, call };
    let found = matches(&rows, &filters(where_), &sorts(sort)).map_err(|e| e.tool_error(call.asked()))?;
    let found = Arc::new((found, cells.uncalculated().clone()));
    kept.keep(key.to_owned(), Arc::clone(&found));
    Ok(found)
}

/// A page's rows of a table, the columns at `offsets` of each, calculated; why a cell of a
/// column in `tested` is not is said of the whole column already.
fn table_values(
    cells: &TableCells<'_>,
    page: &[usize],
    (offsets, tested): (&[usize], &[usize]),
    call: &BookCall<'_>,
) -> Result<Vec<Vec<ReadValue>>, ToolError> {
    let mut calculating = Calculating::new(call);
    let mut row = |position: usize| {
        let served = calculating.table_row(call, cells, position, offsets.iter().copied())?;
        let value = |offset: &usize| {
            let mut value = served_value(cells, (position, *offset), &served, PLAIN, call)?;
            value.why = value.why.filter(|_| !tested.contains(offset));
            Ok(value)
        };
        offsets.iter().map(value).collect()
    };
    page.iter().map(|p| row(*p)).collect()
}

/// What a query asked for, as its pages need it.
struct Query {
    /// The table's address (`t:Products`).
    label: String,
    /// What a cursor of this query belongs to.
    key: String,
    /// The columns given.
    names: Vec<String>,
    /// Where the page starts: the row, its cell and a character of that cell's text.
    at: At,
    /// The table's data rows.
    count: usize,
}

/// The columns named, as the region spells them, each once in the order first named; every
/// column when none are (0.1's `select`).
fn selected(call: &BookCall<'_>, region: &Region, columns: Option<&[String]>) -> Result<Vec<String>, ToolError> {
    let mut names: Vec<String> = Vec::new();
    for name in columns.into_iter().flatten() {
        let index = region.column_index(name).map_err(|e| read_error(call, e))?;
        let column = region.columns.get(index).cloned().unwrap_or_default();
        if !names.contains(&column) {
            names.push(column);
        }
    }
    if names.is_empty() {
        names.clone_from(&region.columns);
    }
    Ok(names)
}

/// What a page says before its rows: the target, its sheet and range, the columns (unless
/// their names would take more than a quarter of the page: how many were left out), the
/// types, what was not compared and what matched loosely, and no rows yet.
fn head(call: &BookCall<'_>, cells: &TableCells<'_>, query: &Query, found: &Matches) -> (Map<String, Value>, usize) {
    let region = &cells.region;
    let mut data = Map::new();
    data.insert("target".into(), Value::from(query.label.as_str()));
    if region.span.is_none() {
        if let Some(sheet) = call.book.sheets().iter().find(|s| s.name == region.sheet) {
            data.insert("sheet".into(), forms(sheet));
        }
    }
    data.insert("range".into(), Value::from(region.whereabouts()));
    let mut names_cut = 0;
    let names: Value = query.names.iter().map(|n| Value::from(n.as_str())).collect();
    if size(&names) <= call.limits.result_chars / 4 {
        data.insert("columns".into(), names);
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
    data.insert("rows".into(), Value::Array(Vec::new()));
    (data, names_cut)
}

/// The values of a page's rows (their positions), the query's columns of each.
pub(crate) type PageValues<'v> = dyn Fn(&[usize]) -> Result<Vec<Vec<ReadValue>>, ToolError> + 'v;

/// A page of the matching rows from the query's start, within the reply's budget.
fn paged(
    call: Asked<'_>,
    args: &XlsxQuery,
    values: &PageValues<'_>,
    (query, found, uncalculated): (&Query, &Matches, &Uncalculated),
    (mut data, names_cut, mut warnings): (Map<String, Value>, usize, Vec<String>),
) -> Result<Done, ToolError> {
    let (total, at, chars) = (found.rows.len(), query.at, call.limits.result_chars);
    let wanted = |n: Option<i64>| n.and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
    let rows_limit = wanted(args.limit).unwrap_or(call.limits.list_items).min(READ_ROWS);
    let page: Vec<usize> = found.rows.iter().skip(at.row).take(rows_limit).copied().collect();
    let arguments = given(call);
    let mut room = data.clone();
    room.insert("cut".into(), cut_room(&arguments));
    let big = |n: usize| isize::try_from(n).unwrap_or(isize::MAX);
    let budget = big(chars)
        - big(MARGIN)
        - big(size(&Value::Object(room)))
        - big(summary(&query.label, 1, total, total, query.count, true)
            .chars()
            .count());
    let read = values(&page)?;
    let annotations = Annotations::default();
    let giving = Giving {
        withheld: &[],
        formulas: false,
        annotations: &annotations,
    };
    let cap = Some(wanted(args.text_chars).unwrap_or(TEXT_SHOWN));
    let mut filler = Filler::new(at, budget, &giving, cap);
    filler.rest_on(uncalculated);
    for row in read {
        if !filler.push(&row) {
            break;
        }
    }
    let filled = filler.filled();
    let stop = filled
        .stop
        .or_else(|| (at.row + page.len() < total).then_some(At::row(at.row + page.len())));
    data.insert(
        "rows".into(),
        Value::Array(filled.shown.iter().cloned().map(Value::Array).collect()),
    );
    if !filled.cleaned.is_empty() {
        data.insert("cleaned".into(), counted(&filled.cleaned));
    }
    if let Some(first) = filled.unmatched.first() {
        data.insert(UNMATCHED.into(), counted(&filled.unmatched));
        warnings.push(unmatched_warning(filled.unmatched.len(), first, None));
    }
    data.extend(filled.not_calculated.clone().map(|c| ("not_calculated".to_owned(), c)));
    let (cut, next_cursor) = cut_of(query, &filled, (stop, total, names_cut), &arguments);
    if let Some(cut) = cut {
        data.insert("cut".into(), cut);
    }
    let last = at.row + filled.shown.len();
    let mut done = Done::new(summary(
        &query.label,
        at.row + 1,
        last,
        total,
        query.count,
        next_cursor.is_some(),
    ));
    done.data = Some(Value::Object(data).into());
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    done.warnings = warnings;
    Ok(done)
}

/// What a page left out (`cut`) and the cursor of the next page.
fn cut_of(
    query: &Query,
    filled: &Filled,
    (stop, total, names_cut): (Option<At>, usize, usize),
    arguments: &Map<String, Value>,
) -> (Option<Value>, Option<String>) {
    let mut cut = stopped(filled, stop, (total, query.names.len()));
    let next_cursor = stop.map(|at| cursor_at(&query.key, at));
    if !filled.cut_text.is_empty() {
        cut.insert("text".into(), text_cut(&filled.cut_text, &filled.shown, arguments));
    }
    super::calculate::cut(&mut cut, filled.not_said);
    if names_cut > 0 {
        cut.insert("column_names".into(), Value::from(names_cut));
    }
    ((!cut.is_empty()).then_some(Value::Object(cut)), next_cursor)
}

/// For a query that matches no row: how many rows its text filters would match with
/// `loose`, as a warning naming those filters (rule 2); none when there are none, or loose
/// finds no more (0.1's `_loosely`).
fn loosely(rows: &dyn Rows, where_: &[Map<String, Value>]) -> Vec<String> {
    let loosen: Vec<usize> = where_
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            item.get("op")
                .and_then(Value::as_str)
                .is_some_and(|op| filter::LOOSENED.contains(&op))
                && item.get("loose").and_then(Value::as_bool) != Some(true)
        })
        .map(|(i, _)| i)
        .collect();
    if loosen.is_empty() {
        return Vec::new();
    }
    let loosened: Vec<Map<String, Value>> = where_
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut item = item.clone();
            if loosen.contains(&i) {
                item.insert("loose".into(), Value::Bool(true));
            }
            item
        })
        .collect();
    let Ok(found) = matches(rows, &filters(&loosened), &[]) else {
        return Vec::new();
    };
    let changed: Vec<&str> = found
        .loosened
        .iter()
        .filter(|(_, c)| c.count > 0)
        .map(|(c, _)| c.as_str())
        .collect();
    if found.rows.is_empty() || changed.is_empty() {
        return Vec::new();
    }
    let same = |name: &str| {
        let folded = ooxml_base::pystr::casefold(name);
        changed.iter().any(|c| ooxml_base::pystr::casefold(c) == folded)
    };
    let named: Vec<String> = loosen
        .iter()
        .filter(|i| {
            where_
                .get(**i)
                .and_then(|item| item.get("column"))
                .and_then(Value::as_str)
                .is_some_and(same)
        })
        .map(|i| format!("where[{i}]"))
        .collect();
    vec![format!(
        "no row matches exactly; {} would with loose: true on {} (text compared ignoring case and white space, on {})",
        found.rows.len(),
        named.join(", "),
        changed.join(", ")
    )]
}

/// A page's one line: which matching rows of how many, of how many rows.
fn summary(target: &str, first: usize, last: usize, total: usize, rows: usize, more: bool) -> String {
    if total == 0 || last < first {
        return format!("{target}: no rows of {rows} match");
    }
    let text = format!("{target}: matching rows {first}-{last} of {total} (of {rows})");
    if more {
        text + "; more with next_cursor"
    } else {
        text
    }
}

#[cfg(test)]
mod tests;
