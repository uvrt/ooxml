//! Owns: `xlsx_derive` of a workbook's table, name or region, or of a dataset (xlsx-agent
//! 0.1.43's `tools/derive.py` over `derive.py`): figures computed here, never by the model -- counts,
//! distinct counts, exact sums, means, medians, extremes, firsts and lasts, shares -- of the
//! rows that meet `where`, grouped by `group_by`, sorted, cut to `top` and rounded half away
//! from zero; kept in the session as dataset `d:<id>` ([`DerivedDetail`] holding what a later
//! read or derive of it needs: its unrounded values, its date system); every value with its
//! source cells, by key where the table has a key column, else as ranges (from a dataset, the
//! cells its values came from); every cell left out counted by reason, every cell `coerce`
//! read as a number or date counted. The reply gives the result's counts and its first rows,
//! paged as a dataset's read is, the rest for `xlsx_read` of the dataset.
//!
//! The arguments are [`plan`]'s, the passes [`pass`]'s, the result [`finish`]'s, the
//! sources [`sources`]'s and a dataset's rows [`of_dataset`]'s. `where`, `sort` and `top`
//! without groups or measures keep the rows that pass, every column ([`rows`]).
//!
//! `join` adds another table's or dataset's columns to each row first ([`join`]), `fill`
//! then gives blank cells another column's value of the same row ([`fill`]) and `split`
//! makes a column's text a row per part ([`split`]), in that order ([`stages`]): the
//! pipeline then reads those rows, or, with nothing grouped or measured, the result is the
//! rows. The dataset made also read the joined side: it goes stale with it.
//!
//! `bins` group by ranges of a column ([`bins`]); `pivot` spreads the measures over a
//! column's values, or over those `pivot_values` lists ([`pivot`]).
//!
//! Must not: change the workbook; name a cell's value in an error or a summary.

mod bins;
mod fields;
mod fill;
mod finish;
mod join;
mod of_dataset;
mod pass;
mod pivot;
mod plan;
mod rows;
mod sources;
mod split;
mod stages;

#[cfg(test)]
mod tests;

use super::calculate::{self, served};
use super::dataset::{page_values, plain, Named, SOURCES_SHOWN};
use super::page::{fill, stopped, text_cut, MARGIN};
use super::query::{listed, Count};
use super::size::{cursor_at, size, At};
use super::{address_error, read_error, Annotations, READ_ROWS, TEXT_SHOWN};
use crate::args::XlsxDerive;
use crate::call::{Asked, BookCall};
use crate::dataset::{DatasetTable, DerivedDetail};
use finish::{finish, Derived, Order, Pivoted};
use join::{JoinedColumns, Side};
use of_dataset::derive_dataset;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, Kind, TableAddress, DATASET_PREFIX};
use ooxml_sheets::cells::{ReadSettings, ValueType};
use ooxml_sheets::clean::{unmatched_warning, UNMATCHED};
use ooxml_sheets::source::{cut_sources, read_table, Region, SourceErrorKind, TableCells, LIST_JOIN};
use ooxml_tools::datasets::{Dataset, DatasetAccess, DatasetError, DefinedFrom, Definition, Markdown};
use ooxml_tools::sources::Cell as DataCell;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, TryCall, WayOut};
use pass::{second_pass, type_pass, Coercing, Numeral, Read, Rows};
use plan::{Arguments, Columns, DeriveError, MeasureArgs, Plan, Stop};
use rows::{filtered, to_filter, Kept, Over, RowsTable, MAX_HELD};
use serde_json::{json, Map, Value};
use sources::{source_names, Keyed, Sourcing};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

/// The measures whose value is one of its cells': shown as that column shows it.
const STRAIGHT: [&str; 4] = ["min", "max", "first", "last"];

/// A table's data rows, as a derive reads them.
struct TableRows<'t, 'c> {
    cells: &'t TableCells<'c>,
    call: &'t BookCall<'c>,
    /// The first data row's row (the table's own).
    top: u32,
}

impl Columns for TableRows<'_, '_> {
    fn names(&self) -> &[String] {
        &self.cells.region.columns
    }

    fn index(&self, name: &str) -> Result<usize, ToolError> {
        self.cells
            .region
            .column_index(name)
            .map_err(|e| read_error(self.call, e))
    }
}

impl Rows for TableRows<'_, '_> {
    fn count(&self) -> usize {
        self.cells.region.rows()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Read, ToolError> {
        let value = super::found::table_value(self.cells, position, offset, super::query::PLAIN, self.call)?;
        let row = self.top + u32::try_from(position.saturating_sub(1)).unwrap_or(0);
        Ok(Read {
            json: value.json,
            row,
            cleaned: value.cleaned,
            unmatched: value.unmatched,
            number: Numeral::Pass,
        })
    }
}

/// Whether a derive groups or measures: else its result is rows (`where`, `sort` or `top` alone,
/// or a join).
fn grouped(args: &XlsxDerive) -> bool {
    args.group_by.is_some()
        || args.measures.is_some()
        || args.bins.is_some()
        || args.pivot.is_some()
        || args.pivot_values.is_some()
}

/// The dataset a join's `from` names (`d:owners`), read before anything else (0.1's
/// `_join_side`); `None` for a table, or no join.
///
/// # Errors
/// No such dataset; part of one named; a session without datasets.
fn join_dataset(
    args: &XlsxDerive,
    asked: Asked<'_>,
    access: Option<&dyn DatasetAccess>,
) -> Result<Option<Named>, ToolError> {
    let Some(join) = args.join.as_ref().filter(|j| j.from_.starts_with(DATASET_PREFIX)) else {
        return Ok(None);
    };
    let access = access.ok_or_else(|| super::no_datasets(asked.tool))?;
    let named = Named::of(access, &join.from_, "join")?;
    if named.address.kind() != Kind::Dataset {
        let mut arguments = asked.arguments.clone();
        if let Some(Value::Object(given)) = arguments.get_mut("join") {
            given.insert("from".into(), Value::from(named.entry.address()));
        }
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "join's from names a whole dataset (d:by_region), not a column or row of one",
            WayOut::call(TryCall {
                tool: asked.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            }),
        )
        .at("join"));
    }
    Ok(Some(named))
}

/// The table, name or region a join's `from` names, in `call`'s workbook (0.1's `_region`,
/// its refusals the join's).
///
/// # Errors
/// An address that is not a whole table, name or region; one the workbook lacks.
fn join_table<'c>(call: &BookCall<'c>, from: &str) -> Result<TableCells<'c>, Stop> {
    let address = match parse_address(from).map_err(address_error)? {
        Address::Table(table) if table.selection().is_whole() => table,
        Address::Table(_) => {
            return Err(DeriveError::new(
                "bad_join",
                "join's from names a whole table, name or region, not a column or row of one",
                "join",
            )
            .into())
        }
        _ => {
            return Err(DeriveError::new(
                "bad_join",
                "join's from is a table, name or region (t:Products)",
                "join",
            )
            .into())
        }
    };
    let mut cells = read_table(call.tables(), &address, None).map_err(|e| read_error(call, e))?;
    every_column(call, &mut cells)?;
    Ok(cells)
}

/// Every column of `cells` read calculated, where so many values are held at all: past
/// [`MAX_HELD`] the derive is refused.
fn every_column(call: &BookCall<'_>, cells: &mut TableCells<'_>) -> Result<(), ToolError> {
    let width = cells.region.columns.len();
    if cells.region.rows().saturating_mul(width) > MAX_HELD {
        return Ok(());
    }
    served(call, cells, 0..width)
}

/// The table at `address` read for a derive of its rows, the columns it reads calculated.
fn read_for<'c>(
    args: &XlsxDerive,
    call: &BookCall<'c>,
    address: &TableAddress,
    where_: &[Map<String, Value>],
) -> Result<TableCells<'c>, ToolError> {
    let mut cells = read_table(call.tables(), address, None).map_err(|e| read_error(call, e))?;
    if stages::wanted(args) || alone(args).is_some() {
        every_column(call, &mut cells)?;
        return Ok(cells);
    }
    let rows = TableRows {
        cells: &cells,
        call,
        top: 0,
    };
    // what the plan refuses, the derive refuses, no cell read
    if let Ok(plan) = Plan::new(&rows, &arguments(args, where_).0, (call.book.date1904(), None)) {
        served(call, &mut cells, plan.read())?;
    }
    Ok(cells)
}

/// A derive's result, the number formats of its columns, and its values' Markdown.
type Made = (Derived, Option<Vec<Option<String>>>, Option<Markdown>);

/// A derive of `left`'s rows staged (0.1's `_join` with a join, fill or split): joined with
/// `right`'s, filled and split ([`stages`]); the pipeline over those rows, or, nothing grouped
/// or measured, the rows; their formats; and the Markdown of their values, from `call`'s
/// workbook where one was read (whose settings a fill reads text under).
///
/// # Errors
/// As [`stages::staged`]'s, then as a derive's or [`filtered`]'s.
fn derive_staged(
    args: &XlsxDerive,
    (left, right): (&Side<'_, '_>, Option<&Side<'_, '_>>),
    (given, order): (&Arguments<'_>, &Order<'_>),
    reading: Reading<'_>,
    call: Option<&BookCall<'_>>,
) -> Result<Made, Stop> {
    let (table, staged) = stages::staged(args, left, right, call.map(|c| c.settings))?;
    let same = |s: &&ReadSettings| right.is_none_or(|r| r.settings() == Some(*s));
    let reading = Reading {
        text: left.settings().filter(same).cloned(),
        date1904: table.date1904,
        dataset: Some(true),
        ..reading
    };
    let columns = JoinedColumns { table: &table, left };
    let (mut derived, formats) = if grouped(args) {
        let over = Over {
            columns: &columns,
            table: &table,
        };
        let (plan, derived) = derive(&over, (given, order), &reading, |_| Ok(Sourcing::Rows(&table)))?;
        let formats = formats(&plan, &derived, |offset| table.formats.get(offset).cloned().flatten());
        (derived, formats)
    } else {
        let derived = filtered(&columns, &table, (given, order), &reading, staged.kept())?;
        (derived, Some(table.formats.clone()))
    };
    let filled_from = std::mem::take(&mut derived.staged.filled_from);
    derived.staged = stages::Staged { filled_from, ..staged };
    let markdown = fields::from_joined(&derived, &table, call);
    Ok((derived, formats, markdown))
}

/// What makes a derive with nothing grouped or measured one of rows ([`rows`]): `where`
/// (0.1's `_filter_only`), or `sort` or `top` without it (decision
/// derive-sort-top-rows-2026-12-24); `None` where none of them asks for any: a count.
fn alone(args: &XlsxDerive) -> Option<Kept> {
    if grouped(args) {
        return None;
    }
    if args.where_.as_ref().is_some_and(|w| !w.is_empty()) {
        return Some(Kept::Where);
    }
    let ordered = args.sort.as_ref().is_some_and(|s| !s.is_empty()) || args.top.is_some();
    ordered.then_some(Kept::Order)
}

/// `xlsx_derive`'s handler (see the module's notes).
///
/// # Errors
/// A form not ported yet; an address that is not a whole table or region; an argument the
/// table's columns or types refuse; a limit passed; a dataset the session does not keep.
pub(crate) fn xlsx_derive(args: &XlsxDerive, call: &BookCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let asked = call.asked();
    let right = join_dataset(args, asked, call.datasets)?;
    if args.from_.starts_with(DATASET_PREFIX) {
        let access = call.datasets.ok_or_else(|| super::no_datasets(call.tool))?;
        return derive_dataset(args, asked, access, (Some(call), right.as_ref()));
    }
    let address = match parse_address(&args.from_).map_err(address_error)? {
        Address::Table(table) if table.selection().is_whole() => table,
        Address::Table(_) => {
            return Err(DeriveError::new(
                "bad_source",
                "from names a whole table, name or region, not a column or row of one",
                "from",
            )
            .tool_error(asked))
        }
        _ => {
            return Err(
                DeriveError::new("bad_source", "from is a table, name or region (t:Products)", "from")
                    .tool_error(asked),
            )
        }
    };
    let access = call.datasets.ok_or_else(|| super::no_datasets(call.tool))?;
    let where_ = listed(asked, "where");
    let cells = read_for(args, call, &address, &where_)?;
    let region: &Region = &cells.region;
    let rows = TableRows {
        cells: &cells,
        call,
        top: region.data().map_or(0, |d| d.first.row),
    };
    let (given, order) = arguments(args, &where_);
    let reading = Reading {
        text: Some(call.settings.clone()),
        date1904: call.book.date1904(),
        dataset: None,
        settings: Cow::Borrowed(call.settings),
        local: local_reading(call.settings),
    };
    let mut also = Vec::new();
    let (mut derived, formats, markdown) = if stages::wanted(args) {
        let left = Side::Table { cells: &cells, call };
        if let Some(named) = &right {
            also.push(DefinedFrom::Dataset(named.entry.address()));
        }
        table_staged(args, (&left, right.as_ref()), (&given, &order), reading, call).map_err(|e| e.tool_error(asked))?
    } else if let Some(made) = alone(args) {
        to_filter(region.rows(), region.columns.len()).map_err(|e| e.tool_error(asked))?;
        let kept = RowsTable::of_table(&cells, call)?;
        let derived = filtered(&rows, &kept, (&given, &order), &reading, made).map_err(|e| e.tool_error(asked))?;
        let markdown = fields::from_rows(&derived, &cells, call.book);
        (derived, Some(kept.formats), markdown)
    } else {
        let (plan, derived) = derive(&rows, (&given, &order), &reading, |used| {
            let keyed = if used { keyed(call, &cells)? } else { None };
            Ok(Sourcing::Table { region, keyed })
        })
        .map_err(|e| e.tool_error(asked))?;
        let formats = formats(&plan, &derived, |offset| column_format(&cells, offset));
        let markdown = fields::from_table(&derived, &cells, rows.top, call.book);
        (derived, formats, markdown)
    };
    derived.uncalculated.add(cells.uncalculated());
    let dataset = dataset(&derived, formats, markdown).map_err(|e| unmade(asked, e))?;
    let dataset = Arc::new(dataset);
    let definition = Definition {
        id: args.id.clone(),
        dataset: Arc::clone(&dataset),
        from: DefinedFrom::Call,
        origin: Some(derived.address.clone()),
        also,
    };
    let name = access.define(definition, "id")?;
    Ok(result(asked, &name, &derived, &DatasetTable::new(&args.id, &dataset)))
}

/// A derive of a table's rows (`left`) staged: joined with the dataset `right` names, or else
/// the table the join's `from` names in `call`'s workbook, if there is a join.
///
/// # Errors
/// As [`join_table`]'s and [`derive_staged`]'s.
fn table_staged(
    args: &XlsxDerive,
    (left, right): (&Side<'_, '_>, Option<&Named>),
    (given, order): (&Arguments<'_>, &Order<'_>),
    reading: Reading<'_>,
    call: &BookCall<'_>,
) -> Result<Made, Stop> {
    if let Some(named) = right {
        let table = named.table();
        let right = Side::Dataset {
            table: &table,
            asked: call.asked(),
        };
        return derive_staged(args, (left, Some(&right)), (given, order), reading, Some(call));
    }
    let Some(join) = &args.join else {
        return derive_staged(args, (left, None), (given, order), reading, Some(call));
    };
    let other = join_table(call, &join.from_)?;
    let right = Side::Table { cells: &other, call };
    let mut made = derive_staged(args, (left, Some(&right)), (given, order), reading, Some(call))?;
    made.0.uncalculated.add(other.uncalculated());
    Ok(made)
}

/// `xlsx_derive` with no workbook named: of a dataset (`from: "d:..."`), which needs none.
///
/// # Errors
/// As [`xlsx_derive`]'s of a dataset.
pub(crate) fn derive_alone(args: &XlsxDerive, asked: Asked<'_>, access: &dyn DatasetAccess) -> Result<Done, ToolError> {
    let right = join_dataset(args, asked, Some(access))?;
    derive_dataset(args, asked, access, (None, right.as_ref()))
}

/// The engine's arguments and order from the tool's (`where_` as the host took it).
fn arguments<'a>(args: &'a XlsxDerive, where_: &'a [Map<String, Value>]) -> (Arguments<'a>, Order<'a>) {
    let measures: Option<Vec<MeasureArgs<'_>>> = args.measures.as_ref().map(|m| {
        m.iter()
            .map(|m| (m.fn_.as_str(), m.column.as_deref(), m.as_.as_deref()))
            .collect()
    });
    let mut coerce: Vec<&'static str> = Vec::new();
    for kind in args.coerce.iter().flatten() {
        let kind = kind.as_str();
        if !coerce.contains(&kind) {
            coerce.push(kind);
        }
    }
    let given = Arguments {
        id: &args.id,
        where_,
        group_by: args.group_by.as_deref(),
        measures,
        bins: args
            .bins
            .as_ref()
            .map(|b| (b.column.as_str(), b.edges.as_slice(), b.as_.as_deref())),
        pivot: (args.pivot.as_deref(), args.pivot_values.as_deref()),
        coerce,
    };
    let order = Order {
        sort: args.sort.as_deref().unwrap_or_default(),
        top: args.top,
        round: args.round,
    };
    (given, order)
}

/// How a derive's rows are read: dates from 1904 or not; derived from a dataset (whether its
/// labels are a derive's) or a table; the reader's settings, and the reading under which a
/// text cell in the locale's day order is a date, where the workbook was opened not to read
/// such dates.
struct Reading<'s> {
    /// How the rows' text reads as numbers, for the dataset kept (`None`: not known).
    text: Option<ReadSettings>,
    date1904: bool,
    dataset: Option<bool>,
    settings: Cow<'s, ReadSettings>,
    local: Option<ReadSettings>,
}

/// The plan of `given` over `rows`, its passes and its result: what a derive computes, before
/// the dataset is kept. `sourcing` is told whether a row was used (a table's key column is
/// looked up only then).
///
/// # Errors
/// An argument the columns or their types refuse; a limit passed; a cell that cannot be
/// read.
fn derive<'r, R: Rows + Columns>(
    rows: &R,
    (given, order): (&Arguments<'_>, &Order<'_>),
    reading: &Reading<'_>,
    sourcing: impl FnOnce(bool) -> Result<Sourcing<'r>, ToolError>,
) -> Result<(Plan, Derived), Stop> {
    let mut plan = Plan::new(rows, given, (reading.date1904, reading.dataset))?;
    let coercing = Coercing::new(&given.coerce, &reading.settings);
    let (types, issues) = type_pass(rows, &plan.typed, reading.local.as_ref(), &coercing)?;
    plan.settle(rows, &types)?;
    plan.check_types(rows.names(), types, &issues)?;
    let state = second_pass(&plan, rows, &coercing)?;
    let sourcing = sourcing(state.used > 0)?;
    let derived = finish(&plan, &state, &sourcing, order)?;
    let settings = reading.text.clone();
    Ok((plan, Derived { settings, ..derived }))
}

/// The reading under which a text cell in the locale's day order is a date, when the
/// workbook was opened not to read such dates (0.1: without `local_dates`, in a locale with a
/// day order): what tells a text column's `local_date_text` cells.
fn local_reading(settings: &ReadSettings) -> Option<ReadSettings> {
    let ordered = matches!(settings.locale.date_order.as_ref(), "dmy" | "mdy" | "ymd");
    (!settings.local_dates && ordered).then(|| ReadSettings {
        local_dates: true,
        ..settings.clone()
    })
}

/// The table's key column, when its every data row has a key no other row shares: what its
/// sources are written by (0.1's `_keyed`).
///
/// # Errors
/// The call was cancelled.
fn keyed(call: &BookCall<'_>, cells: &TableCells<'_>) -> Result<Option<Keyed>, ToolError> {
    let Some(data) = cells.region.data() else {
        return Ok(None);
    };
    let found = match cells.row_keys(None) {
        Ok(found) => found,
        Err(e) if e.kind == SourceErrorKind::Stopped => return Err(read_error(call, e)),
        Err(_) => return Ok(None),
    };
    Ok(found.unique.then(|| Keyed {
        keys: found.keys,
        first_row: data.first.row,
        names: source_names(&cells.region),
        column: found.column,
    }))
}

/// The number format each output column whose values come straight from a column's cells
/// shows them in (0.1's `_formats` over `column_formats`): `shown`'s of that column (by its
/// offset), a pivot's column by its measure's; `None` for no such column.
fn formats(plan: &Plan, derived: &Derived, shown: impl Fn(usize) -> Option<String>) -> Option<Vec<Option<String>>> {
    let mut straight: Vec<(String, usize)> = plan.group.clone();
    for name in &derived.columns {
        let measure = match derived.pivot_columns.iter().find(|(c, _)| c == name) {
            Some((_, pivoted)) => &pivoted.measure,
            None => name,
        };
        let found = plan.measures.iter().find(|m| m.name == *measure);
        if let Some((m, Some(offset))) = found.map(|m| (m, m.offset)) {
            if STRAIGHT.contains(&m.function) {
                straight.push((name.clone(), offset));
            }
        }
    }
    if straight.is_empty() {
        return None;
    }
    Some(
        derived
            .columns
            .iter()
            .map(|c| straight.iter().find(|(n, _)| n == c).and_then(|(_, o)| shown(*o)))
            .collect(),
    )
}

/// The number format a table's column shows its numbers in (0.1's `column_formats` of a
/// table): the one code all its numbers have, `None` for General or several.
fn column_format(cells: &TableCells<'_>, offset: usize) -> Option<String> {
    let mut codes: Vec<Option<String>> = Vec::new();
    for position in 1..=cells.region.rows() {
        let Some(cell) = cells.cell(position, offset) else {
            continue;
        };
        if matches!(cell.t, ValueType::Number | ValueType::Percent) {
            let code = cell
                .format
                .as_deref()
                .filter(|c| ooxml_base::pystr::casefold(c.trim()) != "general")
                .map(str::to_owned);
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    match codes.as_slice() {
        [one] => one.clone(),
        _ => None,
    }
}

/// A result's value as a dataset holds it: a list (a declared column's) as its items, one per
/// line (0.1's `_placed`), the items kept in the detail.
fn data_cell(value: &Value) -> DataCell {
    match value {
        Value::Array(items) => DataCell::Text(items.iter().map(item_line).collect::<Vec<_>>().join(LIST_JOIN)),
        Value::Null => DataCell::Blank,
        Value::Bool(b) => DataCell::Bool(*b),
        Value::String(s) => DataCell::Text(s.clone()),
        Value::Number(n) if n.is_f64() => DataCell::Float(n.as_f64().unwrap_or(0.0)),
        Value::Number(n) => DataCell::Int(n.to_string()),
        other => DataCell::Text(other.to_string()),
    }
}

/// The result as a dataset (0.1's `as_dataset`): its rows as reported (rounded), each value's
/// sources, the key columns, the types as labels, the caches read, the formats, its text
/// values' Markdown, and what a later read or derive of it needs as its detail.
fn dataset(
    derived: &Derived,
    formats: Option<Vec<Option<String>>>,
    markdown: Option<Markdown>,
) -> Result<Dataset, ooxml_tools::datasets::DatasetError> {
    let rows = derived.rows.iter().map(|r| r.iter().map(data_cell).collect()).collect();
    let mut lists = HashMap::new();
    for (i, row) in derived.rows.iter().enumerate() {
        for (k, value) in row.iter().enumerate() {
            if let Value::Array(items) = value {
                lists.insert((i + 1, k), items.iter().map(data_cell).collect());
            }
        }
    }
    let types = derived
        .types
        .iter()
        .map(|t| Some(if *t == "list" { "text" } else { *t }.to_owned()))
        .collect();
    let detail = DerivedDetail {
        date1904: derived.date1904,
        settings: derived.settings.clone(),
        unrounded: derived
            .unrounded
            .iter()
            .map(|r| r.iter().map(data_cell).collect())
            .collect(),
        lists,
        filled_from: derived.staged.filled_from.clone(),
    };
    let mut dataset = Dataset::new(derived.columns.clone(), rows)?
        .with_sources(derived.sources.clone())?
        .with_keys(derived.key_columns)?
        .with_types(types)?
        .with_cache(derived.cache.clone())
        .with_detail(Arc::new(detail));
    if let Some(formats) = formats {
        dataset = dataset.with_formats(formats)?;
    }
    if let Some(markdown) = markdown {
        dataset = dataset.with_markdown(markdown)?;
    }
    Ok(dataset)
}

/// A result no dataset holds, refused as 0.1 refused it (invalid arguments): a pivot met no
/// value and nothing is grouped, so there is no column. The way out: the call without the
/// pivot. Without one, no such result is made: an internal error.
fn unmade(asked: Asked<'_>, error: DatasetError) -> ToolError {
    if !asked.arguments.contains_key("pivot") {
        return ToolError::internal(error.0, "tools-sheets derive");
    }
    let mut arguments = asked.arguments.clone();
    arguments.remove("pivot");
    arguments.remove("pivot_values");
    let call = TryCall {
        tool: asked.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    };
    ToolError::refusal(Refusal::InvalidArguments, error.0, WayOut::call(call))
}

/// A list's item as its line (0.1's `_placed`): text as it is, a number as Excel writes it
/// (`3`, not `3.0`).
fn item_line(item: &Value) -> String {
    match item {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.fract() == 0.0 && x.abs() < 1e15 => format!("{:.0}", x + 0.0),
            Some(x) => ooxml_base::pyfmt::repr_float(x),
            None => n.to_string(),
        },
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

fn counts(found: &[(String, Count)]) -> Value {
    Value::Object(found.iter().map(|(k, c)| (k.clone(), c.json())).collect())
}

fn by_reason(found: &[(String, Vec<(&'static str, Count)>)]) -> Value {
    Value::Object(
        found
            .iter()
            .map(|(k, reasons)| {
                let inner: Map<String, Value> = reasons.iter().map(|(r, c)| ((*r).to_owned(), c.json())).collect();
                (k.clone(), Value::Object(inner))
            })
            .collect(),
    )
}

/// The room a `cut` may take at its longest (0.1's `_CUT_ROOM`).
fn cut_room() -> Value {
    let first = format!("d:{}/#100000/{}", "x".repeat(40), "x".repeat(40));
    json!({"rows": 1000, "cells": 10000, "chars": true,
           "text": {"count": 100_000, "first": [first, first, first], "longest": 100_000,
                    "call": {"target": format!("d:{}", "x".repeat(40)), "text_chars": 100_000}}})
}

/// What the result is and counted (0.1's `_derived_result` before the rows), and the
/// warnings it gives.
fn about(name: &str, derived: &Derived) -> (Map<String, Value>, Vec<String>) {
    let mut data = Map::new();
    data.insert("dataset".into(), Value::from(name));
    data.insert("from".into(), Value::from(derived.address.as_str()));
    data.insert(
        "columns".into(),
        derived.columns.iter().map(|c| Value::from(c.as_str())).collect(),
    );
    data.insert("key_columns".into(), Value::from(derived.key_columns));
    let types: Map<String, Value> = derived
        .columns
        .iter()
        .zip(&derived.types)
        .map(|(c, t)| (c.clone(), Value::from(*t)))
        .collect();
    data.insert("types".into(), Value::Object(types));
    let digits: Map<String, Value> = derived
        .digits
        .iter()
        .map(|(n, d)| (n.clone(), Value::from(*d)))
        .collect();
    data.insert(
        "rounding".into(),
        json!({"rule": "half_away_from_zero", "digits": Value::Object(digits)}),
    );
    data.insert("matched".into(), Value::from(derived.matched));
    data.insert("used".into(), Value::from(derived.used));
    data.insert("groups".into(), Value::from(derived.groups));
    if !derived.left_out.is_empty() {
        data.insert("left_out".into(), by_reason(&derived.left_out));
    }
    if !derived.excluded.is_empty() {
        data.insert("excluded".into(), by_reason(&derived.excluded));
    }
    for (key, found) in [
        ("coerced", &derived.coerced),
        ("cleaned", &derived.cleaned),
        ("not_compared", &derived.not_compared),
        ("loosened", &derived.loosened),
    ] {
        if !found.is_empty() {
            data.insert(key.into(), counts(found));
        }
    }
    let mut warnings = derived.notes.clone();
    if !derived.unmatched.is_empty() {
        data.insert(UNMATCHED.into(), counts(&derived.unmatched));
        for (column, c) in &derived.unmatched {
            let first = c.first.first().map(String::as_str).unwrap_or_default();
            warnings.push(unmatched_warning(c.count, first, Some(column)));
        }
    }
    derived.filters.report(&mut data, &mut warnings);
    if derived.hidden.count > 0 {
        data.insert("hidden".into(), derived.hidden.json());
    }
    pivots(&mut data, derived);
    if !derived.totals.is_empty() {
        let totals: Map<String, Value> = derived
            .totals
            .iter()
            .map(|(name, total)| {
                let (shown, more) = cut_sources(&total.sources, SOURCES_SHOWN);
                let mut out = Map::new();
                out.insert("value".into(), total.value.clone());
                out.insert("sources".into(), shown.into_iter().map(Value::from).collect());
                out.insert("count".into(), Value::from(total.count));
                if more > 0 {
                    out.insert("more".into(), Value::from(more));
                }
                (name.clone(), Value::Object(out))
            })
            .collect();
        data.insert("totals".into(), Value::Object(totals));
    }
    if let Some(cache) = &derived.cache {
        data.insert("cache".into(), Value::Object(cache.to_json()));
    }
    derived.staged.reply(&mut data);
    (data, warnings)
}

/// A pivot's columns, each with its measure and value, and the values met but not listed.
fn pivots(data: &mut Map<String, Value>, derived: &Derived) {
    if !derived.pivot_columns.is_empty() {
        let columns: Map<String, Value> = derived
            .pivot_columns
            .iter()
            .map(|(name, Pivoted { measure, v, t })| (name.clone(), json!({"measure": measure, "v": v, "t": t})))
            .collect();
        data.insert("pivot_columns".into(), Value::Object(columns));
    }
    if !derived.pivot_unlisted.is_empty() {
        let unlisted = derived
            .pivot_unlisted
            .iter()
            .map(|u| json!({"name": u.name, "v": u.v, "t": u.t, "rows": u.rows}))
            .collect();
        data.insert("pivot_unlisted".into(), Value::Array(unlisted));
    }
}

/// The reply (0.1's `_derived_result`): what the result is and counted, and its first rows,
/// each value with its first sources, within the reply's budget.
fn result(asked: Asked<'_>, name: &str, derived: &Derived, table: &DatasetTable<'_>) -> Done {
    let (mut data, warnings) = about(name, derived);
    let total = derived.rows.len();
    let chars = asked.limits.result_chars;
    let mut cut = Map::new();
    calculate::cut(&mut cut, calculate::say(&mut data, &derived.uncalculated, chars));
    // what is about the dataset, not its rows, may take half the page at most
    for key in ["pivot_unlisted", "pivot_columns", "types", "columns"] {
        if size(&Value::Object(data.clone())) <= chars / 2 {
            break;
        }
        if let Some(removed) = data.remove(key) {
            let n = match &removed {
                Value::Array(items) => items.len(),
                Value::Object(map) => map.len(),
                _ => 0,
            };
            cut.insert(key.into(), Value::from(n));
        }
    }
    let rows_limit = asked.limits.list_items.min(READ_ROWS);
    let mut room = data.clone();
    let mut cut_at_most = cut.clone();
    if let Value::Object(longest) = cut_room() {
        cut_at_most.extend(longest);
    }
    room.insert("cut".into(), Value::Object(cut_at_most));
    room.insert("next".into(), json!({"target": name, "cursor": "x".repeat(24)}));
    let big = |n: usize| isize::try_from(n).unwrap_or(isize::MAX);
    let budget = big(chars) - big(MARGIN) - big(size(&Value::Object(room))) - 80;
    let positions: Vec<usize> = (1..=total.min(rows_limit)).collect();
    let offsets: Vec<usize> = (0..derived.columns.len()).collect();
    let values = page_values(table, &positions, &offsets, Some(SOURCES_SHOWN));
    let annotations = Annotations::default();
    let filled = fill(values, At::default(), budget, &plain(&annotations), Some(TEXT_SHOWN));
    let stop = filled
        .stop
        .or_else(|| (total > filled.shown.len()).then_some(At::row(filled.shown.len())));
    data.insert(
        "rows".into(),
        Value::Array(filled.shown.iter().cloned().map(Value::Array).collect()),
    );
    if let Some(at) = stop {
        cut.extend(stopped(&filled, stop, (total, derived.columns.len())));
        data.insert(
            "next".into(),
            json!({"target": name, "sources": true, "cursor": cursor_at(name, at)}),
        );
    }
    if !filled.cut_text.is_empty() {
        let mut target = Map::new();
        target.insert("target".into(), Value::from(name));
        cut.insert("text".into(), text_cut(&filled.cut_text, &filled.shown, &target));
    }
    if !cut.is_empty() {
        data.insert("cut".into(), Value::Object(cut));
    }
    let mut summary = format!("Derived {name} from {}: {total} rows", derived.address);
    if stop.is_some() {
        summary.push_str(&format!("; more with xlsx_read {name}"));
    }
    let mut done = Done::new(summary);
    done.datasets = vec![name.to_owned()];
    done.data = Some(Value::Object(data).into());
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.warnings = warnings;
    done
}
