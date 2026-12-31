//! Owns: a table's, name's, region's or dataset's rows as a derive with `where` alone or a
//! join keeps them (xlsx-agent 0.1.43's `join.rows_table`, `_read`, `_moved` and `_keyed`,
//! and the rows branch of `derive._join`).
//!
//! - [`RowsTable`]: every row and every column, read once and held (at most [`MAX_HELD`]
//!   values, checked by the caller before reading: [`to_filter`] for `where` alone), each
//!   value as read with its own cell's address, and its sources. A table's value's source is
//!   its own cell, by key where every data row has a key no other row shares; a dataset's
//!   value keeps its own sources. A join adds its columns to this table ([`super::join`]).
//! - [`filtered`]: the rows that pass `where`, every column, in the table's order, sorted
//!   and cut to `top`, each value with its sources. `round` is refused: the values are
//!   cells as stored. Their count is `measures [{fn: count}]` ([`Kept`] says what made the
//!   rows, which the refusals name).
//!
//! Must not: change the workbook or the dataset read; name a cell's value in an error.

use super::super::found::table_value;
use super::super::query::{Count, PLAIN};
use super::finish::{filters, notes, sorted, Built, Derived, Order};
use super::of_dataset::measured;
use super::pass::{counted, group_part, type_pass, typed_key, Coercing, Numeral, Pass, Read, Rows, SortKey, State};
use super::plan::{fold, Arguments, Columns, DeriveError, Plan, Stop};
use super::stages::Staged;
use super::{keyed, Reading};
use crate::call::BookCall;
use crate::dataset::DatasetTable;
use ooxml_base::pyfmt::repr_float;
use ooxml_sheets::address::{Column, Row};
use ooxml_sheets::source::{merge_sources, TableCells, Uncalculated};
use ooxml_tools::datasets::Cache;
use ooxml_tools::ToolError;
use serde_json::Value;
use std::collections::HashMap;

/// The most values (rows times columns) a rows table holds.
pub(super) const MAX_HELD: usize = 1_000_000;
/// The most result rows after `top`.
const MAX_ROWS: usize = 1_000;
/// The most values in a result (rows times columns).
const MAX_CELLS: usize = 50_000;

/// Every row of a table or dataset, every column, as a derive with `where` alone filters
/// them (0.1's `JoinedTable` from `rows_table`).
#[derive(Debug, Clone)]
pub(super) struct RowsTable {
    /// The columns, as the table spells them.
    pub(super) columns: Vec<String>,
    /// Each row's values as read, by position: each one's `a` its own cell (a dataset's
    /// value's `d:` address), its row its position.
    pub(super) rows: Vec<Vec<Read>>,
    /// Each value's sources, as held.
    pub(super) sources: Vec<Vec<Vec<String>>>,
    /// What the rows are of (`t:Items`, `d:outcome`).
    pub(super) address: String,
    /// Its key columns: 1 where a table's first column is its unique key; a dataset's own.
    pub(super) keys: usize,
    /// Whether its dates count from 1904.
    pub(super) date1904: bool,
    /// Each column's number format (0.1's `column_formats`): a table's one code for all its
    /// numbers, a dataset's own.
    pub(super) formats: Vec<Option<String>>,
    /// The values a fill gave, by position (from 1) and offset: the column each came from.
    pub(super) marks: HashMap<(usize, usize), String>,
}

/// What made a rows table's rows (0.1's wording in `_join`): `where` alone, `sort` or `top`
/// without it, a join, a split or a fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kept {
    Where,
    Order,
    Join,
    Split,
    Fill,
}

impl Kept {
    /// What `round`'s refusal names.
    fn what(self) -> &'static str {
        match self {
            Kept::Where => "where",
            Kept::Order => "sort or top",
            Kept::Join => "a join",
            Kept::Split => "a split",
            Kept::Fill => "a fill",
        }
    }

    /// The other way out of too many rows: a count of them, for `where`, `sort` or `top` alone.
    fn counted(self) -> &'static str {
        match self {
            Kept::Where | Kept::Order => "; or count them: measures [{fn: count}]",
            Kept::Join | Kept::Split | Kept::Fill => "",
        }
    }
}

/// `count` rows of `width` values to filter with `where` alone: refused past [`MAX_HELD`],
/// before they are read.
///
/// # Errors
/// More than [`MAX_HELD`] values.
pub(super) fn to_filter(count: usize, width: usize) -> Result<(), Stop> {
    let held = count.saturating_mul(width);
    if held <= MAX_HELD {
        return Ok(());
    }
    Err(DeriveError::new(
        "too_many_cells",
        format!(
            "{held} values to filter, more than {MAX_HELD}: filter a smaller table (a derived dataset), or count the matching rows (measures [{{fn: count}}])"
        ),
        "where",
    )
    .into())
}

impl RowsTable {
    /// A table's, name's or region's rows from its `cells` (0.1's `rows_table` of a region):
    /// each value read as a derive reads it, its source its own cell, by key where the table
    /// has a unique key column.
    ///
    /// # Errors
    /// A part that cannot be read.
    pub(super) fn of_table(cells: &TableCells<'_>, call: &BookCall<'_>) -> Result<RowsTable, ToolError> {
        let region = &cells.region;
        let width = region.columns.len();
        let count = region.rows();
        let keyed = keyed(call, cells)?;
        let mut rows = Vec::with_capacity(count);
        let mut sources = Vec::with_capacity(count);
        for position in 1..=count {
            let mut row = Vec::with_capacity(width);
            let mut held = Vec::with_capacity(width);
            for offset in 0..width {
                let value = table_value(cells, position, offset, PLAIN, call)?;
                let read = Read {
                    json: value.json,
                    row: u32::try_from(position).unwrap_or(u32::MAX),
                    cleaned: value.cleaned,
                    unmatched: value.unmatched,
                    number: Numeral::Pass,
                };
                held.push(match &keyed {
                    Some(keyed) => {
                        let key = keyed.keys.get(position - 1).cloned().flatten();
                        let name = region.columns.get(offset).cloned().unwrap_or_default();
                        vec![region.at(key.map(Row::Key), Some(Column::Name(name)))]
                    }
                    None => vec![read.a().to_owned()],
                });
                row.push(read);
            }
            rows.push(row);
            sources.push(held);
        }
        let first_is_key = keyed
            .as_ref()
            .is_some_and(|k| region.columns.first() == Some(&k.column));
        Ok(RowsTable {
            columns: region.columns.clone(),
            rows,
            sources,
            address: region.whole_text(),
            keys: usize::from(first_is_key),
            date1904: call.book.date1904(),
            formats: (0..width).map(|o| super::column_format(cells, o)).collect(),
            marks: HashMap::new(),
        })
    }

    /// A dataset's rows (0.1's `rows_table` of a dataset): its values as a derive measures
    /// them, each with the sources the dataset holds for it.
    pub(super) fn of_dataset(table: &DatasetTable<'_>) -> RowsTable {
        let width = table.columns().len();
        let count = table.rows();
        let rows = (1..=count)
            .map(|p| (0..width).map(|o| measured(table, p, o)).collect())
            .collect();
        let sources = (1..=count)
            .map(|p| (0..width).map(|o| table.cell_sources(p, o)).collect())
            .collect();
        let formats = table.dataset.formats();
        RowsTable {
            columns: table.columns().to_vec(),
            rows,
            sources,
            address: format!("d:{}", table.id),
            keys: table.dataset.keys(),
            date1904: table.date1904(),
            formats: (0..width)
                .map(|o| formats.and_then(|f| f.get(o)).cloned().flatten())
                .collect(),
            marks: HashMap::new(),
        }
    }

    /// The sources of column `offset` (from 0) in the rows at `positions` (from 1), merged
    /// (0.1's `DatasetTable.sources_of` of a joined table).
    pub(super) fn sources_of(&self, offset: usize, positions: impl Iterator<Item = usize>) -> Vec<String> {
        let all: Vec<String> = positions
            .filter_map(|p| self.sources.get(p.wrapping_sub(1)).and_then(|r| r.get(offset)))
            .flatten()
            .cloned()
            .collect();
        merge_sources(all)
    }
}

/// A rows table read with the columns of what it was read from (whose refusals name it).
pub(super) struct Over<'a, C> {
    pub(super) columns: &'a C,
    pub(super) table: &'a RowsTable,
}

impl<C: Columns> Columns for Over<'_, C> {
    fn names(&self) -> &[String] {
        &self.table.columns
    }

    fn index(&self, name: &str) -> Result<usize, ToolError> {
        self.columns.index(name)
    }
}

impl<C> Rows for Over<'_, C> {
    fn count(&self) -> usize {
        self.table.rows.len()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Read, ToolError> {
        self.table
            .rows
            .get(position.wrapping_sub(1))
            .and_then(|r| r.get(offset))
            .cloned()
            .ok_or_else(|| ToolError::internal("a rows table's value out of range", "tools-sheets derive"))
    }
}

/// A list item as Python's `str` writes it (0.1's list sort key).
pub(super) fn item_text(item: &Value) -> String {
    match item {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Null => "None".into(),
        Value::Number(n) if n.is_f64() => repr_float(n.as_f64().unwrap_or(0.0)),
        other => other.to_string(),
    }
}

/// A value's sort key (0.1's `_row_sort_key`): by type first, then as a group's key sorts (a
/// list by its items, as text); `None` for a blank.
fn sort_key(value: &Read, date1904: bool) -> Option<SortKey> {
    if value.t() == "list" {
        let items = value
            .v()
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|i| {
                        let text = item_text(i);
                        (fold(&text), text)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let at = super::super::query::TYPES
            .iter()
            .position(|t| *t == "list")
            .unwrap_or(0);
        return Some(SortKey::Typed(at, Some(Box::new(SortKey::Items(items)))));
    }
    let (t, part) = group_part(value, date1904);
    typed_key(t, Some(&part), value.v())
}

/// The rows of `table` that pass `where` (0.1's `_join` without grouping or measures): every
/// column, in the table's order, sorted and cut to `top`; each value its own, with its
/// sources. `columns` is what the table was read from, whose refusals name it; `kept` what
/// made its rows.
///
/// # Errors
/// `round` given; a filter or sort refused; more rows or values than a result holds.
pub(super) fn filtered<C: Columns>(
    columns: &C,
    table: &RowsTable,
    (given, order): (&Arguments<'_>, &Order<'_>),
    reading: &Reading<'_>,
    kept: Kept,
) -> Result<Derived, Stop> {
    if order.round.is_some() {
        return Err(DeriveError::new(
            "bad_round",
            format!(
                "round rounds measures; {} without group_by or measures gives its rows' cells as stored",
                kept.what()
            ),
            "round",
        )
        .into());
    }
    let over = Over { columns, table };
    let mut plan = Plan::new(&over, given, (table.date1904, Some(true)))?;
    let coercing = Coercing::new(&given.coerce, &reading.settings);
    let every: Vec<usize> = (0..table.columns.len()).collect();
    let (types, issues) = type_pass(&over, &every, reading.local.as_ref(), &coercing)?;
    plan.settle(&over, &types)?;
    plan.check_types(&table.columns, types, &issues)?;
    let (built, state, hidden) = passed(&plan, &coercing, table);
    let groups = built.len();
    let mut built = sorted(built, order.sort, &table.columns, (&table.columns, &[]), false).map_err(|e| {
        if kept == Kept::Order {
            e.counting()
        } else {
            e
        }
    })?;
    if let Some(top) = order.top {
        built.truncate(usize::try_from(top).unwrap_or(0));
    }
    let width = table.columns.len();
    limits(built.len(), width, kept)?;
    let name_of = |o: usize| table.columns.get(o).cloned().unwrap_or_default();
    let by_offset = |found: &[(usize, Count)]| {
        let mut out: Vec<(usize, Count)> = found.to_vec();
        out.sort_by_key(|(o, _)| *o);
        out.into_iter().map(|(o, c)| (name_of(o), c)).collect::<Vec<_>>()
    };
    let unrounded: Vec<Vec<Value>> = built.iter().map(|b| b.values.clone()).collect();
    let filled_from = marked(table, &built);
    Ok(Derived {
        address: table.address.clone(),
        settings: reading.text.clone(),
        columns: table.columns.clone(),
        key_columns: table.keys,
        types: (0..width).map(|o| plan.type_of(o)).collect(),
        rows: unrounded.clone(),
        unrounded,
        single: built.iter().map(|b| b.single.clone()).collect(),
        sources: built.into_iter().map(|b| b.sources).collect(),
        digits: Vec::new(),
        matched: state.matched,
        used: state.matched,
        groups,
        left_out: Vec::new(),
        excluded: Vec::new(),
        coerced: Vec::new(),
        cleaned: by_offset(&state.cleaned),
        unmatched: by_offset(&state.unmatched),
        not_compared: state.not_compared.clone(),
        loosened: state.loosened.clone(),
        notes: notes(&plan),
        filters: filters(&plan, &state),
        hidden,
        totals: Vec::new(),
        pivot_columns: Vec::new(),
        pivot_unlisted: Vec::new(),
        source_key: None,
        cache: Cache::new(&state.cache).ok().flatten(),
        date1904: plan.date1904,
        uncalculated: Uncalculated::default(),
        staged: Staged {
            filled_from,
            ..Staged::default()
        },
    })
}

/// The fill marks of the rows `built`, by row (from 1) and column: each value's, by the
/// position it was read at.
fn marked(table: &RowsTable, built: &[Built]) -> HashMap<(usize, usize), String> {
    let mut out = HashMap::new();
    if table.marks.is_empty() {
        return out;
    }
    for (i, row) in built.iter().enumerate() {
        for (o, single) in row.single.iter().enumerate() {
            let mark = single.and_then(|(p, _)| table.marks.get(&(p as usize, o)));
            if let Some(mark) = mark {
                out.insert((i + 1, o), mark.clone());
            }
        }
    }
    out
}

/// The rows that pass, each built with its sort keys, sources and single cells; what the
/// pass counted; and the hidden rows kept, each by its first cell.
fn passed(plan: &Plan, coercing: &Coercing<'_>, table: &RowsTable) -> (Vec<Built>, State, Count) {
    let mut pass = Pass::new(plan, coercing);
    let mut hidden = Count {
        count: 0,
        first: Vec::new(),
    };
    let mut built = Vec::new();
    for (i, row) in table.rows.iter().enumerate() {
        if !pass.filtered(row.as_slice()) {
            continue;
        }
        if row.iter().any(|v| v.flag("hidden")) {
            counted(&mut hidden, row.first().map_or("", Read::a));
        }
        let position = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let held = table.sources.get(i);
        built.push(Built {
            values: row.iter().map(|v| v.v().clone()).collect(),
            keys: row.iter().map(|v| sort_key(v, plan.date1904)).collect(),
            sources: (0..row.len())
                .map(|o| merge_sources(held.and_then(|h| h.get(o)).cloned().unwrap_or_default()))
                .collect(),
            single: row
                .iter()
                .enumerate()
                .map(|(o, v)| (v.t() != "blank").then_some((position, o)))
                .collect(),
        });
    }
    (built, pass.state(), hidden)
}

/// The limits on the rows kept and their values; for `where` alone a count of the rows is
/// the other way out, for a join fewer joined columns.
fn limits(rows: usize, width: usize, kept: Kept) -> Result<(), DeriveError> {
    let counted = kept.counted();
    if rows > MAX_ROWS {
        return Err(DeriveError::new(
            "too_many_rows",
            format!("{rows} rows, more than {MAX_ROWS}; give top or filter the rows (where){counted}"),
            "top",
        ));
    }
    let cells = rows * width;
    if cells > MAX_CELLS {
        let other = if counted.is_empty() {
            " or fewer joined columns"
        } else {
            counted
        };
        return Err(DeriveError::new(
            "too_many_cells",
            format!("{cells} values, more than {MAX_CELLS}; give top, filter the rows (where){other}"),
            "top",
        ));
    }
    Ok(())
}
