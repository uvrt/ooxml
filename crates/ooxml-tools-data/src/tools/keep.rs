//! Owns: a data tool's whole answer kept as a session dataset (`id`: `d:<id>`, as
//! `xlsx_derive` keeps one): `data_query`'s rows, `data_group`'s groups, `data_distinct`'s
//! values and `data_join`'s joined rows or groups -- every one the call matches, not only its page; an
//! explicit `limit` keeps the first that many -- up to the values a dataset may hold (refused
//! past it, with the `limit` that fits: tool rules 2 and 4). Each kept value's sources say
//! where it came from (`orders.csv/orders#12`, a record from 1; a group's or a distinct
//! value's records as the filter selecting them, with their count), and the dataset's
//! provenance the recipe: the tool, the call's arguments, the file, its content key, the
//! table and the rows matched.
//!
//! A kept dataset names no document: an export never goes stale, so neither does it.
//!
//! Must not: run a query of its own beyond the one that gives every row kept, or keep a
//! dataset on a host that keeps none (refused with the call without `id`).

use super::Call;
use crate::session::Opened;
use ooxml_data::query::{
    group, select, Aggregate, Cell as DataCell, ColumnType, Condition, Distinct, Grouping, Groups, Join, JoinKind,
    Joined, JoinedGroups, Query, Selection,
};
use ooxml_tools::datasets::{Dataset, DatasetAccess, DefinedFrom, Definition};
use ooxml_tools::filters::Filters;
use ooxml_tools::sources::{Cell, Clock, Day};
use ooxml_tools::{Done, Failure, Refusal, ToolError, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The values a dataset holds when the session does not say (the session's default).
const DEFAULT_MAX_CELLS: usize = 50_000;

/// 1970-01-01's serial in the 1900 date system.
const EPOCH_1900: i64 = 25_569;

/// The most rows a page may ask for (`limit`'s maximum).
const MAX_LIMIT: usize = 500;

/// A call's answer to keep as `d:<id>`.
pub(super) struct Keep<'c> {
    call: &'c Call<'c>,
    access: &'c dyn DatasetAccess,
    id: String,
    /// The filters as they were applied: what the recipe keeps.
    told: &'c Filters,
}

/// The answer the call asks to keep, if it gives an `id` (an empty one is none: rule 1).
///
/// # Errors
/// A host that keeps no datasets: the call without `id`.
pub(super) fn wanted<'c>(
    call: &'c Call<'c>,
    id: Option<&str>,
    told: &'c Filters,
) -> Result<Option<Keep<'c>>, ToolError> {
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    let access = call.datasets.ok_or_else(|| {
        ToolError::refusal(
            Refusal::Refused,
            format!("{} cannot keep its answer here: this host keeps no datasets", call.tool),
            WayOut::call(call.with(&["id"], &[])),
        )
        .at("id")
    })?;
    Ok(Some(Keep {
        call,
        access,
        id: id.to_owned(),
        told,
    }))
}

impl Keep<'_> {
    /// The rows to keep of `total` matched, `columns` each: all of them, or the first
    /// `limit` when the call gives one.
    ///
    /// # Errors
    /// More values than a dataset holds: the counts, and the call with the `limit` that
    /// fits.
    pub(super) fn rows(&self, columns: usize, total: u64, limit: Option<i64>) -> Result<usize, ToolError> {
        let total = usize::try_from(total).unwrap_or(usize::MAX);
        let rows = limit
            .and_then(|l| usize::try_from(l).ok())
            .map_or(total, |l| l.min(total));
        let max = self.access.max_cells().unwrap_or(DEFAULT_MAX_CELLS);
        let columns = columns.max(1);
        if rows.saturating_mul(columns) <= max {
            return Ok(rows);
        }
        let fits = (max / columns).clamp(1, MAX_LIMIT);
        Err(ToolError::failure(
            Failure::Limit,
            format!(
                "{rows} rows of {columns} columns are {} values; a dataset holds at most {max}: keep the first \
                 {fits} (limit), or fewer columns, or filter",
                rows.saturating_mul(columns)
            ),
        )
        .with_limit(max, rows.saturating_mul(columns))
        .with_way_out(WayOut::call(
            self.call.with(&["cursor"], &[("limit", Value::from(fits))]),
        ))
        .at("id"))
    }

    /// `data_query`'s rows kept, every one `query` matches (`found` its page, taken as it is
    /// when it holds them; the first `limit` when given).
    ///
    /// # Errors
    /// As [`Keep::rows`]; the query again.
    pub(super) fn selection(
        &self,
        done: &mut Done,
        (opened, table): (&Opened, &str),
        query: &Query,
        (found, limit): (Selection, Option<i64>),
    ) -> Result<(), ToolError> {
        let rows = self.rows(found.columns.len(), found.total, limit)?;
        let all = if query.offset == 0 && found.rows.len() >= rows {
            found
        } else {
            let all = Query {
                offset: 0,
                limit: rows,
                ..query.clone()
            };
            select(&opened.store, table, &all, self.call.scan())
                .map_err(|e| self.call.query_error(&opened.export, e))?
        };
        self.records(done, (opened, table), &all)
    }

    /// The rows of `found` kept: each value's source its record.
    fn records(&self, done: &mut Done, (opened, table): (&Opened, &str), found: &Selection) -> Result<(), ToolError> {
        let names: Vec<String> = found.columns.iter().map(|c| c.name.clone()).collect();
        let rows = found.cells.iter().map(|r| r.iter().map(value).collect()).collect();
        let sources = found
            .rows
            .iter()
            .map(|row| vec![vec![record(opened, table, *row)]; names.len()])
            .collect();
        let types = found.columns.iter().map(|c| label(c.kind)).collect();
        let provenance = self.provenance(opened, table, found.total);
        self.define(
            done,
            (names, rows, sources, types, 0),
            provenance,
            origin(opened, table),
        )
    }

    /// `data_group`'s groups kept, every one `grouping` makes (`found` its page; the first
    /// `limit` when given), each with its rows counted for its sources.
    ///
    /// # Errors
    /// As [`Keep::rows`]; the grouping again.
    pub(super) fn grouping(
        &self,
        done: &mut Done,
        (opened, table): (&Opened, &str),
        grouping: &Grouping,
        (found, limit): (&Groups, Option<i64>),
    ) -> Result<(), ToolError> {
        let groups = self.rows(found.keys.len() + found.measures.len(), found.total, limit)?;
        // (every group, its rows counted last for its source: dropped from its values)
        let mut all = Grouping {
            offset: 0,
            limit: groups.max(1),
            ..grouping.clone()
        };
        all.measures.push(Aggregate::Rows);
        let mut kept = group(&opened.store, table, &all, self.call.scan())
            .map_err(|e| self.call.query_error(&opened.export, e))?;
        kept.measures.pop();
        let counts: Vec<u64> = kept
            .groups
            .iter_mut()
            .map(|g| match g.values.pop() {
                Some(DataCell::Int(n)) => u64::try_from(n).unwrap_or(0),
                _ => 0,
            })
            .collect();
        self.groups(done, (opened, table), &kept, (&grouping.filter, &counts))
    }

    /// `data_group`'s groups kept (`counts`: each group's rows, in order): each value's
    /// source the filter selecting the group's records, with their count.
    fn groups(
        &self,
        done: &mut Done,
        (opened, table): (&Opened, &str),
        found: &Groups,
        (filter, counts): (&[Condition], &[u64]),
    ) -> Result<(), ToolError> {
        let names: Vec<String> = found
            .keys
            .iter()
            .map(|c| c.name.clone())
            .chain(found.measures.iter().cloned())
            .collect();
        let width = names.len();
        let mut rows = Vec::new();
        let mut sources = Vec::new();
        for (g, n) in found.groups.iter().zip(counts) {
            rows.push(g.keys.iter().chain(&g.values).map(value).collect());
            let mut conditions = filter_text(filter);
            conditions.extend(found.keys.iter().zip(&g.keys).map(|(c, v)| equal(&c.name, v)));
            sources.push(vec![vec![selected(opened, table, &conditions, *n)]; width]);
        }
        let types = found
            .keys
            .iter()
            .map(|c| label(c.kind))
            .chain(found.measures.iter().map(|_| Some("number".to_owned())))
            .collect();
        let provenance = self.provenance(opened, table, found.rows);
        let keys = found.keys.len();
        self.define(
            done,
            (names, rows, sources, types, keys),
            provenance,
            origin(opened, table),
        )
    }

    /// `data_distinct`'s values kept, each with its count: each value's source the filter
    /// selecting its records.
    pub(super) fn distinct(
        &self,
        done: &mut Done,
        (opened, table): (&Opened, &str),
        found: &Distinct,
        filter: &[Condition],
    ) -> Result<(), ToolError> {
        let column = found.column.name.clone();
        let count = if column == "count" { "rows" } else { "count" };
        let names = vec![column.clone(), count.to_owned()];
        let mut rows = Vec::new();
        let mut sources = Vec::new();
        for (v, n) in &found.values {
            rows.push(vec![value(v), Cell::Int(n.to_string())]);
            let mut conditions = filter_text(filter);
            conditions.push(equal(&column, v));
            sources.push(vec![vec![selected(opened, table, &conditions, *n)]; 2]);
        }
        let types = vec![label(found.column.kind), Some("number".to_owned())];
        let provenance = self.provenance(opened, table, found.rows);
        self.define(
            done,
            (names, rows, sources, types, 1),
            provenance,
            origin(opened, table),
        )
    }

    /// `data_join`'s rows kept: a left column's value sourced at its left record, a right
    /// column's at its right one (none where a left join found no match).
    pub(super) fn joined(
        &self,
        done: &mut Done,
        (left, ltable): (&Opened, &str),
        (right, rtable): (&Opened, &str),
        found: &Joined,
    ) -> Result<(), ToolError> {
        let names: Vec<String> = found.columns.iter().map(|c| c.name.clone()).collect();
        let rows = found.cells.iter().map(|r| r.iter().map(value).collect()).collect();
        let sources = found
            .rows
            .iter()
            .map(|(l, r)| {
                found
                    .columns
                    .iter()
                    .map(|c| match (c.left, r) {
                        (true, _) => vec![record(left, ltable, *l)],
                        (false, Some(r)) => vec![record(right, rtable, *r)],
                        (false, None) => Vec::new(),
                    })
                    .collect()
            })
            .collect();
        let types = found.columns.iter().map(|c| label(c.column.kind)).collect();
        let mut provenance = self.provenance(left, ltable, found.total);
        provenance.insert("right".into(), right_of(right, rtable));
        self.define(done, (names, rows, sources, types, 0), provenance, origin(left, ltable))
    }

    /// `data_join`'s groups kept (`found`: every group kept, of the join `join`): each value's
    /// source the joined rows of its group, as the join and the group's keys select them,
    /// with their count.
    ///
    /// # Errors
    /// The dataset cannot be kept.
    pub(super) fn joined_groups(
        &self,
        done: &mut Done,
        (left, ltable): (&Opened, &str),
        (right, rtable): (&Opened, &str),
        (found, join): (&JoinedGroups, &Join),
    ) -> Result<(), ToolError> {
        let names: Vec<String> = found
            .keys
            .iter()
            .map(|c| c.name.clone())
            .chain(found.measures.iter().cloned())
            .collect();
        let width = names.len();
        let kind = match join.kind {
            JoinKind::Inner => "joined with",
            JoinKind::Left => "left joined with",
            JoinKind::Anti => "without a match in",
        };
        let mut right_side = format!("{}/{rtable}", right.export);
        let right_filter = filter_text(&join.right_filter);
        if !right_filter.is_empty() {
            right_side = format!("{right_side} where {}", right_filter.join(" and "));
        }
        let mut rows = Vec::new();
        let mut sources = Vec::new();
        for g in &found.groups {
            rows.push(g.keys.iter().chain(&g.values).map(value).collect());
            let mut conditions = filter_text(&join.filter);
            conditions.extend(found.keys.iter().zip(&g.keys).map(|(c, v)| equal(&c.name, v)));
            let which = if conditions.is_empty() {
                String::new()
            } else {
                format!(" where {}", conditions.join(" and "))
            };
            let n = g.rows;
            let joined = if n == 1 { "joined row" } else { "joined rows" };
            let source = format!("{}/{ltable} {kind} {right_side}{which} ({n} {joined})", left.export);
            sources.push(vec![vec![source]; width]);
        }
        let types = found
            .keys
            .iter()
            .map(|c| label(c.column.kind))
            .chain(found.measures.iter().map(|_| Some("number".to_owned())))
            .collect();
        let mut provenance = self.provenance(left, ltable, found.rows);
        provenance.insert("right".into(), right_of(right, rtable));
        let keys = found.keys.len();
        self.define(
            done,
            (names, rows, sources, types, keys),
            provenance,
            origin(left, ltable),
        )
    }

    /// The recipe: the tool, the call's arguments (its cursor left out), the file, its
    /// content key (the store's: how it was read and its bytes, `Opened::key`), the SHA-256
    /// the application registered it with when it gave one (`registered_key`: the file the
    /// application holds), the table and the rows matched.
    fn provenance(&self, opened: &Opened, table: &str, matched: u64) -> Map<String, Value> {
        let mut arguments = self.call.arguments.clone();
        arguments.shift_remove("cursor");
        self.told.apply(&mut arguments);
        let mut out = Map::new();
        out.insert("tool".into(), Value::from(self.call.tool));
        out.insert("arguments".into(), Value::Object(arguments));
        out.insert("file".into(), Value::from(opened.export.as_str()));
        out.insert("key".into(), Value::from(opened.key.as_str()));
        if let Some(registered) = &opened.registered_key {
            out.insert("registered_key".into(), Value::from(registered.as_str()));
        }
        out.insert("table".into(), Value::from(table));
        out.insert("matched".into(), Value::from(matched));
        out
    }

    /// Keeps the dataset, and says so in `done`: its address in `datasets`, `kept` in the
    /// data, a word in the summary.
    #[allow(clippy::type_complexity)]
    fn define(
        &self,
        done: &mut Done,
        (names, rows, sources, types, keys): (
            Vec<String>,
            Vec<Vec<Cell>>,
            Vec<Vec<Vec<String>>>,
            Vec<Option<String>>,
            usize,
        ),
        provenance: Map<String, Value>,
        origin: String,
    ) -> Result<(), ToolError> {
        let count = rows.len();
        let made = Dataset::new(names, rows)
            .and_then(|d| d.with_sources(sources))
            .and_then(|d| d.with_keys(keys))
            .and_then(|d| d.with_types(types))
            .map_err(|e| ToolError::internal(e.0, self.call.tool))?
            .with_provenance(provenance);
        let definition = Definition {
            id: self.id.clone(),
            dataset: Arc::new(made),
            from: DefinedFrom::Nothing,
            origin: Some(origin),
            also: Vec::new(),
        };
        let address = self.access.define(definition, "id")?;
        done.summary.push_str(&format!("; kept as {address} ({count} rows)"));
        if let Some(Value::Object(data)) = done.data.as_mut().map(ooxml_tools::Data::json_mut) {
            let mut kept = Map::new();
            kept.insert("id".into(), Value::from(address.as_str()));
            kept.insert("rows".into(), Value::from(count));
            data.insert("kept".into(), Value::Object(kept));
        }
        done.datasets.push(address);
        Ok(())
    }
}

/// A join's right side in a kept dataset's provenance: its file, content key and table.
fn right_of(right: &Opened, rtable: &str) -> Value {
    let mut other = Map::new();
    other.insert("file".into(), Value::from(right.export.as_str()));
    other.insert("key".into(), Value::from(right.key.as_str()));
    if let Some(registered) = &right.registered_key {
        other.insert("registered_key".into(), Value::from(registered.as_str()));
    }
    other.insert("table".into(), Value::from(rtable));
    Value::Object(other)
}

/// Where a kept dataset came from, as `describe` says it: `<export>/<table>`.
fn origin(opened: &Opened, table: &str) -> String {
    format!("{}/{table}", opened.export)
}

/// A record's source: `<export>/<table>#<record>`, the record from 1.
fn record(opened: &Opened, table: &str, row: u64) -> String {
    format!("{}/{table}#{}", opened.export, row + 1)
}

/// The records `conditions` select, and how many: `<export>/<table> where a and b (n
/// records)`.
fn selected(opened: &Opened, table: &str, conditions: &[String], n: u64) -> String {
    let records = if n == 1 { "record" } else { "records" };
    if conditions.is_empty() {
        format!("{}/{table} ({n} {records})", opened.export)
    } else {
        format!(
            "{}/{table} where {} ({n} {records})",
            opened.export,
            conditions.join(" and ")
        )
    }
}

/// The call's filters as words: `dept eq "sales"`, `day gte "2026-01-01"`.
fn filter_text(filter: &[Condition]) -> Vec<String> {
    filter
        .iter()
        .map(|c| {
            let values: Vec<String> = c.values.iter().map(|v| format!("{v:?}")).collect();
            let loose = if c.loose { " (loose)" } else { "" };
            match values.as_slice() {
                [] => format!("{} {}{loose}", c.column, c.op.name()),
                [one] => format!("{} {} {one}{loose}", c.column, c.op.name()),
                many => format!("{} {} [{}]{loose}", c.column, c.op.name(), many.join(", ")),
            }
        })
        .collect()
}

/// `column` equal to `value` (blank for a blank).
fn equal(column: &str, value: &DataCell) -> String {
    match value {
        DataCell::Blank => format!("{column} blank"),
        other => format!("{column} eq {:?}", other.text()),
    }
}

/// A column type's dataset label.
fn label(kind: ColumnType) -> Option<String> {
    Some(
        match kind {
            ColumnType::Int | ColumnType::Float => "number",
            ColumnType::Bool => "bool",
            ColumnType::Date => "date",
            ColumnType::Timestamp { .. } => "datetime",
            ColumnType::Time => "time",
            ColumnType::Text => "text",
        }
        .to_owned(),
    )
}

/// A store's value as a dataset's: whole numbers, fractions, dates, timestamps (their zone
/// dropped: UTC where the export gave offsets) and times as they are; a date outside the
/// calendar's days as its ISO text.
pub(super) fn value(cell: &DataCell) -> Cell {
    match cell {
        DataCell::Blank => Cell::Blank,
        DataCell::Bool(b) => Cell::Bool(*b),
        DataCell::Int(n) => Cell::Int(n.to_string()),
        DataCell::Float(x) if x.is_finite() => Cell::Float(*x),
        DataCell::Date(days) => day(i64::from(*days)).map_or_else(|| Cell::Text(cell.text()), Cell::Date),
        DataCell::Stamp { ticks, per_second, .. } => {
            let per = (*per_second).max(1);
            let (seconds, rest) = (ticks.div_euclid(per), ticks.rem_euclid(per));
            let micros = i64::try_from(i128::from(rest) * 1_000_000 / i128::from(per)).unwrap_or(0);
            let at = (
                day(seconds.div_euclid(86_400)),
                clock(seconds.rem_euclid(86_400) * 1_000_000 + micros),
            );
            match at {
                (Some(d), Some(c)) => Cell::DateTime(d, c),
                _ => Cell::Text(cell.text()),
            }
        }
        DataCell::Time(micros) => clock(*micros).map_or_else(|| Cell::Text(cell.text()), Cell::Time),
        other => Cell::Text(other.text()),
    }
}

/// The day `days` after 1970-01-01.
fn day(days: i64) -> Option<Day> {
    Day::of_serial(days.checked_add(EPOCH_1900)?)
}

/// The time of day `micros` after midnight.
fn clock(micros: i64) -> Option<Clock> {
    let micros = u64::try_from(micros).ok()?;
    let seconds = micros / 1_000_000;
    Clock::new(
        u32::try_from(seconds / 3_600).ok()?,
        u32::try_from(seconds / 60 % 60).ok()?,
        u32::try_from(seconds % 60).ok()?,
        u32::try_from(micros % 1_000_000).ok()?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_values_become_dataset_values() {
        assert_eq!(value(&DataCell::Int(7)), Cell::Int("7".into()));
        assert_eq!(
            value(&DataCell::Date(0)),
            Cell::Date(Day::new(1970, 1, 1).unwrap_or_else(|| unreachable!()))
        );
        let stamp = DataCell::Stamp {
            ticks: 86_400_000_000 + 3_723_500_000,
            per_second: 1_000_000,
            zoned: true,
        };
        let Cell::DateTime(d, c) = value(&stamp) else {
            panic!("a timestamp is a date and time");
        };
        assert_eq!((d.year, d.month, d.day), (1970, 1, 2));
        assert_eq!(Some(c), Clock::new(1, 2, 3, 500_000));
        assert_eq!(value(&DataCell::Time(-1)), Cell::Text(DataCell::Time(-1).text()));
        assert_eq!(value(&DataCell::Float(f64::NAN)), Cell::Text("NaN".into()));
    }
}
