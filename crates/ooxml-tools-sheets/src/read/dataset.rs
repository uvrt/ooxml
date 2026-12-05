//! Owns: `xlsx_read` of a dataset (`d:by_region`, xlsx-agent 0.1.43's `read_dataset` in
//! `tools/derive.py`): no workbook needed, its values paged as a table's are (its page, its
//! cursor, its text cuts and `cut.text`), each value with its `d:` address and, with
//! `sources`, the first of the cells it came from; one value with `sources`: every source of
//! it, paged by unit ([`value_sources`]); `dataset` says where it came from and whether it is
//! stale; `key` names the column a row by key is looked up in, `columns` picks columns.
//!
//! Must not: read a workbook, or keep or change a dataset.

use super::page::{cut_room, fill, text_cut, Filled, Giving, ReadValue, MARGIN};
use super::size::{cursor as cursor_of, parse_cursor, size, BadCursor};
use super::{address_error, first_page, given, Annotations, READ_ROWS, TEXT_SHOWN};
use crate::args::XlsxRead;
use crate::call::Asked;
use crate::dataset::{DatasetSelection, DatasetTable, DatasetValue};
use crate::refusals::source_error_or;
use ooxml_sheets::address::{parse_address, Address, Column, DatasetAddress, Kind, Selection};
use ooxml_sheets::source::{join_units, source_units, SourceError, SourceErrorKind};
use ooxml_sheets::Cell;
use ooxml_tools::datasets::{DatasetAccess, NamedDataset};
use ooxml_tools::{python_dumps, Done, Refusal, ToolError, TryCall, WayOut};
use serde_json::{json, Map, Value};

/// How many units of a value's sources a page of values shows (0.1's `SOURCES_SHOWN`).
pub(crate) const SOURCES_SHOWN: usize = 8;

/// The most columns a refusal lists.
const LISTED: usize = 50;

/// What a dataset's `d:` address names, read: the entry, the address and the table.
pub(crate) struct Named {
    pub(crate) entry: NamedDataset,
    pub(crate) address: DatasetAddress,
}

impl Named {
    /// The dataset `target` names, as the call reads it (`field`: the argument it came from).
    ///
    /// # Errors
    /// No such dataset; an address that does not parse.
    pub(crate) fn of(access: &dyn DatasetAccess, target: &str, field: &str) -> Result<Named, ToolError> {
        let entry = access.dataset(target, Some(field))?;
        let address = match parse_address(target).map_err(address_error)? {
            Address::Dataset(address) => address,
            _ => {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "a dataset is named d:<id>",
                    WayOut::one(Value::from(entry.address())),
                )
                .at(field))
            }
        };
        Ok(Named { entry, address })
    }

    /// The dataset as a table.
    pub(crate) fn table(&self) -> DatasetTable<'_> {
        DatasetTable::new(&self.entry.id, &self.entry.dataset)
    }

    /// Where it came from, never its values (0.1's `_about`): its address, document, whether
    /// it is stale, closed, and the formula caches its values were read from.
    pub(crate) fn about(&self) -> Value {
        let mut out = Map::new();
        out.insert("id".into(), Value::from(self.entry.address()));
        out.insert("doc".into(), self.entry.doc.as_deref().map_or(Value::Null, Value::from));
        out.insert("stale".into(), Value::Bool(self.entry.stale));
        if self.entry.closed {
            out.insert("closed".into(), Value::Bool(true));
        }
        if let Some(cache) = self.entry.dataset.cache() {
            out.insert("cache".into(), Value::Object(cache.to_json()));
        }
        Value::Object(out)
    }
}

/// A dataset's refusal as a tool error: where 0.1 offered no options, the way out is a read
/// of the whole dataset (rule 2).
pub(crate) fn dataset_error(asked: Asked<'_>, table: &DatasetTable<'_>, error: SourceError) -> ToolError {
    source_error_or(error, || whole_read(asked, table))
}

/// The call made again on the whole dataset: its only argument the dataset.
fn whole_read(asked: Asked<'_>, table: &DatasetTable<'_>) -> WayOut {
    let field = if asked.tool == "xlsx_query" { "table" } else { "target" };
    let mut arguments = Map::new();
    arguments.insert(field.into(), Value::from(format!("d:{}", table.id)));
    WayOut::call(TryCall {
        tool: asked.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    })
}

/// A dataset value as a page gives it.
fn read_value(value: &DatasetValue) -> ReadValue {
    ReadValue {
        place: (String::new(), Cell { row: 0, column: 0 }),
        json: value.json(),
        formula_text: None,
        formula_withheld: false,
        cleaned: false,
        unmatched: false,
        whole: true,
    }
}

/// A page's values: no withheld cells, formulas, comments or links (a dataset has none).
pub(crate) fn plain(annotations: &Annotations) -> Giving<'_> {
    Giving {
        withheld: &[],
        formulas: false,
        annotations,
    }
}

/// The rows at `positions`, the columns at `offsets`, as a page reads them (each with its
/// first `sources` units when given).
pub(crate) fn page_values(
    table: &DatasetTable<'_>,
    positions: &[usize],
    offsets: &[usize],
    sources: Option<usize>,
) -> Vec<Vec<ReadValue>> {
    positions
        .iter()
        .map(|p| {
            offsets
                .iter()
                .map(|o| read_value(&table.value(*p, *o, sources)))
                .collect()
        })
        .collect()
}

/// `xlsx_read` of a `d:` target (see the module's notes).
///
/// # Errors
/// No such dataset; what the address names that the dataset does not have; a cursor no page
/// of this read gave.
pub(crate) fn read_dataset(
    args: &XlsxRead,
    asked: Asked<'_>,
    access: &dyn DatasetAccess,
) -> Result<Done<Value>, ToolError> {
    let named = Named::of(access, &args.target, "target")?;
    let table = named.table();
    let mut warnings = Vec::new();
    let (selection, token) = asked_for(args, asked, (&table, &named.address), &mut warnings)?;
    let limits = asked.limits;
    let wanted = |n: Option<i64>| n.and_then(|n| usize::try_from(n).ok()).filter(|n| *n > 0);
    let chars = wanted(args.max_chars)
        .unwrap_or(limits.result_chars)
        .min(limits.result_chars);
    let rows_limit = wanted(args.limit).unwrap_or(limits.list_items).min(READ_ROWS);
    let mut data = Map::new();
    data.insert("target".into(), Value::from(selection.text.as_str()));
    data.insert("dataset".into(), named.about());
    if args.sources == Some(true) && selection.kind == Kind::Value {
        return value_sources(
            asked,
            &table,
            &selection,
            data,
            (chars, rows_limit, args.cursor.as_deref()),
        );
    }
    let total = selection.rows();
    let width = selection.offsets.len();
    let at = start(asked, args.cursor.as_deref(), &token, total, width)?;
    let columns: Value = selection
        .offsets
        .iter()
        .filter_map(|o| table.columns().get(*o))
        .map(|c| Value::from(c.as_str()))
        .collect();
    if size(&columns) <= chars / 4 {
        data.insert("columns".into(), columns);
    }
    data.insert("rows".into(), Value::Array(Vec::new()));
    let arguments = given(asked);
    let mut room = data.clone();
    room.insert("cut".into(), cut_room(&arguments));
    let budget = big(chars) - big(MARGIN) - big(size(&Value::Object(room))) - 80;
    let order = selection.order();
    let page: Vec<usize> = order.iter().skip(at.0).take(rows_limit).copied().collect();
    let sources = (args.sources == Some(true)).then_some(SOURCES_SHOWN);
    let values = page_values(&table, &page, &selection.offsets, sources);
    let cap = wanted(args.text_chars).or(if selection.kind == Kind::Value {
        None
    } else {
        Some(TEXT_SHOWN)
    });
    let annotations = Annotations::default();
    let filled = fill(values, at, budget, &plain(&annotations), cap);
    let stop = filled
        .stop
        .or_else(|| (at.0 + page.len() < order.len()).then_some((at.0 + page.len(), 0)));
    data.insert(
        "rows".into(),
        Value::Array(filled.shown.iter().cloned().map(Value::Array).collect()),
    );
    let (cut, next_cursor) = cut_of(
        &filled,
        (stop, total, width),
        &token,
        (&arguments, limits.result_chars, &mut warnings),
    );
    if !cut.is_empty() {
        data.insert("cut".into(), Value::Object(cut));
    }
    let shown = filled.shown.len();
    let mut done = Done::new(summary(
        &selection.text,
        (at.0 + 1, at.0 + shown, total),
        next_cursor.is_some(),
        named.entry.stale,
    ));
    done.data = Some(Value::Object(data));
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    done.warnings = warnings;
    Ok(done)
}

/// What a page left out (`cut`) and the cursor of the next page.
fn cut_of(
    filled: &Filled,
    (stop, total, width): (Option<(usize, usize)>, usize, usize),
    token: &str,
    (arguments, chars, warnings): (&Map<String, Value>, usize, &mut Vec<String>),
) -> (Map<String, Value>, Option<String>) {
    let mut cut = Map::new();
    let mut next_cursor = None;
    if let Some((row, column)) = stop {
        cut.insert("rows".into(), Value::from(total.saturating_sub(row)));
        if column > 0 {
            cut.insert("cells".into(), Value::from(width.saturating_sub(column)));
        }
        if filled.full {
            cut.insert("chars".into(), Value::Bool(true));
        }
        next_cursor = Some(cursor_of(token, row, column));
    }
    if !filled.cut_text.is_empty() {
        cut.insert(
            "text".into(),
            text_cut(&filled.cut_text, &filled.shown, arguments, chars, warnings),
        );
    }
    (cut, next_cursor)
}

/// What the read names, `key` dropped with a warning where the address names no row by
/// key, and the token its cursors carry (0.1's `read_dataset`, its first half).
fn asked_for(
    args: &XlsxRead,
    asked: Asked<'_>,
    (table, address): (&DatasetTable<'_>, &DatasetAddress),
    warnings: &mut Vec<String>,
) -> Result<(DatasetSelection, String), ToolError> {
    let mut key = args.key.as_deref();
    let keyed = matches!(
        address.selection().row(),
        Some(ooxml_sheets::address::Row::Key(_) | ooxml_sheets::address::Row::Keys(_))
    );
    if let (Some(given), false) = (key, keyed) {
        warnings.push(format!(
            "key {} not used: it names the column holding the keys of a row by key or a key set (d:{}/{{a,b}}), and {address} names none",
            ooxml_base::pyfmt::repr_str(given),
            table.id
        ));
        key = None;
    }
    let mut selection = selected(asked, table, address, key)?;
    let mut token = match key {
        None => selection.text.clone(),
        Some(key) => format!("{}|key={key}", selection.text),
    };
    if let Some(columns) = args.columns.as_deref().filter(|c| !c.is_empty()) {
        selection = picked(asked, table, address, columns, key)?;
        let offsets: Vec<String> = selection.offsets.iter().map(ToString::to_string).collect();
        token = format!("{}|{}", selection.text, offsets.join(","));
    }
    Ok((selection, token))
}

/// What the address names, a dataset without a key column refused with the call that works
/// (the same read, `key` naming a column that can be the key), and `key` naming no column
/// refused with the dataset's columns (0.1's `_selected`).
fn selected(
    asked: Asked<'_>,
    table: &DatasetTable<'_>,
    address: &DatasetAddress,
    key: Option<&str>,
) -> Result<DatasetSelection, ToolError> {
    match table.select(address, key) {
        Ok(selection) => Ok(selection),
        Err(error) => Err(selection_error(asked, table, address, key, error)),
    }
}

fn selection_error(
    asked: Asked<'_>,
    table: &DatasetTable<'_>,
    address: &DatasetAddress,
    key: Option<&str>,
    error: SourceError,
) -> ToolError {
    let columns = || -> Vec<Value> {
        table
            .columns()
            .iter()
            .take(LISTED)
            .map(|c| Value::from(c.as_str()))
            .collect()
    };
    match (&error.kind, key) {
        (SourceErrorKind::NotFound { what: "column" }, Some(key)) if failing_column(table, address, key) == key => {
            let way_out = WayOut::options(columns()).unwrap_or_else(|| whole_read(asked, table));
            ToolError::refusal(
                Refusal::NotFound,
                format!("{}; key names the column holding the keys", error.message),
                way_out,
            )
            .at("key")
            .with_detail("what", Value::from("column"))
        }
        (SourceErrorKind::Region("no_key_column"), _) if !error.valid_options.is_empty() => {
            let first = error.valid_options.first().cloned().unwrap_or_default();
            let call = json!({"target": address.to_string(), "key": first});
            let options: Vec<Value> = error.valid_options.iter().map(|o| Value::from(o.as_str())).collect();
            let way_out = WayOut::options(options).unwrap_or_else(|| whole_read(asked, table));
            ToolError::refusal(
                Refusal::Refused,
                format!(
                    "{}. The call that works: xlsx_read {}",
                    error.message,
                    python_dumps(&call)
                ),
                way_out,
            )
            .at("target")
            .with_detail("code", Value::from("no_key_column"))
            .with_detail("call", call)
        }
        _ => dataset_error(asked, table, error),
    }
}

/// The name an unknown column was given as: the address's own column when the dataset has
/// none of that name, else `key`'s.
fn failing_column<'a>(table: &DatasetTable<'_>, address: &'a DatasetAddress, key: &'a str) -> &'a str {
    match address.selection().column() {
        Some(Column::Name(name)) if table.column_index(name).is_err() => name,
        _ => key,
    }
}

/// The rows the address names, of the `columns` asked for, in their order: the address's
/// own column first, each column once (0.1's `_picked`).
fn picked(
    asked: Asked<'_>,
    table: &DatasetTable<'_>,
    address: &DatasetAddress,
    columns: &[String],
    key: Option<&str>,
) -> Result<DatasetSelection, ToolError> {
    let own = match address.selection().column() {
        Some(Column::Name(name)) => Some(name.as_str()),
        _ => None,
    };
    let mut offsets: Vec<usize> = Vec::new();
    for name in own.into_iter().chain(columns.iter().map(String::as_str)) {
        let offset = table.column_index(name).map_err(|error| {
            let options: Vec<Value> = table
                .columns()
                .iter()
                .take(LISTED)
                .map(|c| Value::from(c.as_str()))
                .collect();
            let way_out = WayOut::options(options).unwrap_or_else(|| whole_read(asked, table));
            ToolError::refusal(
                Refusal::NotFound,
                format!("{}; columns picks some of them", error.message),
                way_out,
            )
            .at("columns")
            .with_detail("what", Value::from("column"))
        })?;
        if !offsets.contains(&offset) {
            offsets.push(offset);
        }
    }
    let row = address
        .selection()
        .row()
        .filter(|r| **r != ooxml_sheets::address::Row::Every);
    let rows = Selection::new(row.cloned(), None)
        .and_then(|s| DatasetAddress::new(address.id(), s))
        .map_err(|e| ToolError::internal(e.0, "tools-sheets:dataset"))?;
    let mut selection = table.select(&rows, key).map_err(|e| dataset_error(asked, table, e))?;
    selection.offsets = offsets;
    Ok(selection)
}

/// One value and every source of it, paged `limit` units at a time (a range, or one key of
/// a key set; a page's keys of one column joined in one key set).
fn value_sources(
    asked: Asked<'_>,
    table: &DatasetTable<'_>,
    selection: &DatasetSelection,
    mut data: Map<String, Value>,
    (chars, limit, cursor): (usize, usize, Option<&str>),
) -> Result<Done<Value>, ToolError> {
    let (position, offset) = (selection.first, selection.offsets.first().copied().unwrap_or(0));
    let every = source_units(&table.cell_sources(position, offset));
    let total = every.len();
    let token = format!("{} sources", selection.text);
    let (start, _) = start(asked, cursor, &token, total.max(1), 1)?;
    data.insert(
        "value".into(),
        Value::Object(table.value(position, offset, None).json()),
    );
    let mut room = data.clone();
    room.insert("cut".into(), sources_room());
    let budget = big(chars) - big(MARGIN) - big(size(&Value::Object(room))) - 80;
    let page = every.get(start..).unwrap_or_default();
    let (mut taken, mut used) = (0usize, 0isize);
    for unit in page.iter().take(limit) {
        let new_run = match &unit.column {
            None => true,
            Some(column) => taken == 0 || page.get(taken - 1).and_then(|u| u.column.as_ref()) != Some(column),
        };
        let text = &unit.text;
        let mut cost = if unit.column.is_none() || new_run {
            size(&Value::from(text.as_str())) + 1
        } else {
            text.chars().count() + 3
        };
        if let (Some(column), true) = (&unit.column, new_run) {
            cost += size(&Value::from(column.to_string())) + 4;
        }
        if taken > 0 && used + big(cost) > budget {
            break;
        }
        taken += 1;
        used += big(cost);
    }
    let shown = join_units(page.get(..taken).unwrap_or_default());
    data.insert("sources".into(), shown.into_iter().map(Value::from).collect());
    let end = start + taken;
    let mut next_cursor = None;
    if end < total {
        data.insert("cut".into(), json!({"sources": total - end}));
        next_cursor = Some(cursor_of(&token, end, 0));
    }
    let mut summary = if total > 0 {
        format!("{}: sources {}-{end} of {total}", selection.text, start + 1)
    } else {
        format!("{}: no sources", selection.text)
    };
    if next_cursor.is_some() {
        summary.push_str("; more with next_cursor");
    }
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data));
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    Ok(done)
}

/// The room a page of sources keeps for its `cut` (0.1's derive `_CUT_ROOM`).
fn sources_room() -> Value {
    let long = format!("d:{}/#100000/{}", "x".repeat(40), "x".repeat(40));
    json!({"rows": 1000, "cells": 10000, "chars": true,
           "text": {"count": 100_000, "first": [long, long, long], "longest": 100_000,
                    "call": {"target": format!("d:{}", "x".repeat(40)), "text_chars": 100_000}}})
}

/// Where a page starts: the cursor's row and column, refused unless a page of `token` gave it
/// (0.1's `_read_cursor`); `label` names a query's target in the refusal.
pub(crate) fn start_at(
    asked: Asked<'_>,
    cursor: Option<&str>,
    token: &str,
    (rows, width): (usize, usize),
    label: Option<&str>,
) -> Result<(usize, usize), ToolError> {
    let Some(given) = cursor.filter(|c| !c.is_empty()) else {
        return Ok((0, 0));
    };
    let refused =
        |message: String| ToolError::refusal(Refusal::InvalidArguments, message, first_page(asked)).at("cursor");
    match parse_cursor(given, token) {
        Err(BadCursor::Form) => Err(refused("cursor is not one this tool gave".into())),
        Err(BadCursor::Other) => Err(refused(match label {
            Some(label) => format!("cursor belongs to another query than this one of {label}"),
            None => format!("cursor belongs to another target than {token}"),
        })),
        Ok((row, column)) if row >= rows || column >= width.max(1) => {
            Err(refused("cursor is past the end of the target".into()))
        }
        Ok(at) => Ok(at),
    }
}

fn start(
    asked: Asked<'_>,
    cursor: Option<&str>,
    token: &str,
    rows: usize,
    width: usize,
) -> Result<(usize, usize), ToolError> {
    start_at(asked, cursor, token, (rows, width), None)
}

/// A page's one line: which rows of how many, whether there are more, and whether the
/// dataset is stale.
fn summary(target: &str, (first, last, total): (usize, usize, usize), more: bool, stale: bool) -> String {
    let mut text = if total == 0 || last < first {
        format!("{target}: no rows")
    } else {
        format!("{target}: rows {first}-{last} of {total}")
    };
    if more {
        text.push_str("; more with next_cursor");
    }
    if stale {
        text.push_str(" (stale: its source has changed)");
    }
    text
}

fn big(n: usize) -> isize {
    isize::try_from(n).unwrap_or(isize::MAX)
}
