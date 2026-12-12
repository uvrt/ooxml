//! Owns: `data_group` (a table's rows that meet every filter grouped by the values of
//! columns, each group with its count or measures) and `data_join` (two tables joined, of
//! one export or two, by key columns or a child table with its parent; then filtered,
//! sorted and paged), each a page within the reply's budget with what it left out said
//! (tool rule 4); and `on` taken as meant (rule 1).
//!
//! Must not: cut silently.

use super::query::{condition, page_limit, paged, start_of, Page, TEXT_CHARS};
use super::{done, Call};
use crate::args::{DataFn, DataGroup, DataJoin, DataJoinKind, DataMeasure, DataSort};
use crate::reply::{budget, cell, fit_rows, fitting, from, size, Cursor};
use crate::session::Opened;
use ooxml_data::query::{group, join, Aggregate, Grouping, Join, JoinKind, Joined, Measure, Side, SortKey};
use ooxml_tools::{Refusal, ToolError, ToolResult, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

/// Characters of a group's key value (`cut.text` counts the values cut).
const KEY_CHARS: usize = 200;

fn sort_keys(sort: Option<&Vec<DataSort>>) -> Vec<SortKey> {
    sort.into_iter()
        .flatten()
        .map(|s| SortKey {
            column: s.column.clone(),
            desc: s.desc.unwrap_or(false),
        })
        .collect()
}

fn measure(f: DataFn) -> Measure {
    match f {
        DataFn::Count => Measure::Count,
        DataFn::Sum => Measure::Sum,
        DataFn::Min => Measure::Min,
        DataFn::Max => Measure::Max,
        DataFn::Mean => Measure::Mean,
    }
}

/// The measure `m` (the `at`-th): `count` without a column is the group's rows.
///
/// # Errors
/// Another measure without a column: the call with the column to fill.
fn aggregate(m: &DataMeasure, at: usize, call: &Call<'_>) -> Result<Aggregate, ToolError> {
    match (m.fn_, &m.column) {
        (DataFn::Count, None) => Ok(Aggregate::Rows),
        (f, Some(column)) => Ok(Aggregate::Of(measure(f), column.clone())),
        (f, None) => {
            let mut measures: Vec<Value> = call
                .arguments
                .get("measures")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if let Some(Value::Object(item)) = measures.get_mut(at) {
                item.insert("column".into(), Value::from("column"));
            }
            let mut try_call = call.with(&["cursor"], &[("measures", Value::from(measures))]);
            try_call.fill = vec![format!("measures[{at}].column")];
            let name = measure(f).name();
            Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{name} needs a column (count alone counts rows)"),
                WayOut::call(try_call),
            )
            .at("measures"))
        }
    }
}

/// The measures of a call: each as [`aggregate`] reads it; none, the count of rows.
fn aggregates(measures: Option<&[DataMeasure]>, call: &Call<'_>) -> Result<Vec<Aggregate>, ToolError> {
    let mut out = measures
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(at, m)| aggregate(m, at, call))
        .collect::<Result<Vec<_>, _>>()?;
    if out.is_empty() {
        out.push(Aggregate::Rows);
    }
    Ok(out)
}

/// `data_group`'s handler.
pub(super) fn data_group(
    args: &DataGroup,
    call: &Call<'_>,
    notes: &mut Vec<String>,
) -> Result<ToolResult<Value>, ToolError> {
    let opened = call.export(&args.export, notes)?;
    let table = call.table_of(&opened, args.table.as_deref(), "table")?;
    let table = table.as_str();
    let cursor = Cursor::of(&call.arguments);
    let start = start_of(&cursor, args.cursor.as_deref(), call)?;
    let grouping = Grouping {
        by: args.group_by.clone().unwrap_or_default(),
        measures: aggregates(args.measures.as_deref(), call)?,
        filter: args.where_.iter().flatten().map(|w| condition(w, notes)).collect(),
        sort: sort_keys(args.sort.as_ref()),
        offset: start,
        limit: page_limit(args.limit, notes),
        ..Grouping::default()
    };
    let found = group(&opened.store, table, &grouping, call.scan()).map_err(|e| call.query_error(&opened.export, e))?;

    let mut data = Map::new();
    let locale = call.session.locale_tag();
    data.insert(
        "from".into(),
        from(&opened, table, found.source.rows, &found.source.readings, locale),
    );
    let columns: Vec<Value> = found
        .keys
        .iter()
        .map(|c| Value::from(c.name.as_str()))
        .chain(found.measures.iter().map(|m| Value::from(m.as_str())))
        .collect();
    data.insert("columns".into(), Value::from(columns));
    data.insert("matched".into(), Value::from(found.rows));
    let blanks: Map<String, Value> = found
        .measures
        .iter()
        .zip(&found.blanks)
        .filter(|(_, n)| **n > 0)
        .map(|(m, n)| (m.clone(), Value::from(*n)))
        .collect();
    if !blanks.is_empty() {
        data.insert("blanks".into(), Value::Object(blanks));
    }
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 80);
    let groups = found.groups.iter().map(|g| {
        let mut cut_here = 0;
        let row: Value = g
            .keys
            .iter()
            .chain(&g.values)
            .map(|c| cell(c, KEY_CHARS, &mut cut_here))
            .collect();
        (row, cut_here)
    });
    let (rows, by_chars, texts) = fit_rows(groups, room);
    let page = Page {
        cursor: &cursor,
        start,
        shown: rows.len() as u64,
        total: found.total,
        by_chars,
        texts,
    };
    data.insert("rows".into(), Value::from(rows));
    let summary = format!("{} of {} groups of {} {table}", page.shown, found.total, opened.export);
    let mut done_ = paged(data, &page, summary);
    if let Some(keep) = super::keep::wanted(call, args.id.as_deref())? {
        keep.grouping(&mut done_, (&opened, table), &grouping, (&found, args.limit))?;
    }
    done(done_)
}

/// `on` as the call meant it, before it is checked (rule 1): one name for the same column
/// on both sides (`"id"`), and one pair written flat (`["id", "order_id"]`, as
/// `xlsx_derive` writes it). The note, when it was read so.
pub(super) fn on_as_pairs(arguments: &mut Value) -> Option<String> {
    let on = arguments.get_mut("on")?;
    let (pairs, note) = match on {
        Value::String(name) => (
            Value::from(vec![Value::from(vec![name.clone()])]),
            format!("on {name:?} read as [[{name:?}]]: the same column on both sides"),
        ),
        Value::Array(items) if !items.is_empty() && items.len() <= 2 && items.iter().all(Value::is_string) => (
            Value::from(vec![Value::Array(items.clone())]),
            format!("on {} read as one pair [left, right]", Value::Array(items.clone())),
        ),
        _ => return None,
    };
    *on = pairs;
    Some(note)
}

/// The key pairs of `on`: one name is the same column on both sides.
///
/// # Errors
/// An item of no names or more than two: the call with a pair to fill.
fn key_pairs(on: Option<&Vec<Vec<String>>>, call: &Call<'_>) -> Result<Vec<(String, String)>, ToolError> {
    on.into_iter()
        .flatten()
        .enumerate()
        .map(|(at, pair)| match pair.as_slice() {
            [same] => Ok((same.clone(), same.clone())),
            [l, r] => Ok((l.clone(), r.clone())),
            _ => {
                let mut try_call = call.with(&["cursor", "on"], &[]);
                try_call
                    .arguments
                    .insert("on".into(), serde_json::json!([["left_column", "right_column"]]));
                try_call.fill = vec!["on[0][0]".to_owned(), "on[0][1]".to_owned()];
                Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!(
                        "on[{at}] has {} names: each is [left column, right column], or one name both sides have",
                        pair.len()
                    ),
                    WayOut::call(try_call),
                )
                .at("on"))
            }
        })
        .collect()
}

/// The join a call asks for, from the joined row `start`.
fn join_spec(args: &DataJoin, call: &Call<'_>, start: u64, notes: &mut Vec<String>) -> Result<Join, ToolError> {
    Ok(Join {
        on: key_pairs(args.on.as_ref(), call)?,
        kind: match args.kind {
            Some(DataJoinKind::Left) => JoinKind::Left,
            _ => JoinKind::Inner,
        },
        columns: args.columns.clone().unwrap_or_default(),
        filter: args.where_.iter().flatten().map(|w| condition(w, notes)).collect(),
        sort: sort_keys(args.sort.as_ref()),
        offset: start,
        limit: page_limit(args.limit, notes),
        ..Join::default()
    })
}

/// A join's reply before its rows: where each side comes from, the keys, the columns and
/// their types, the total.
fn join_head(
    found: &Joined,
    left: (&Opened, &str),
    right: (&Opened, &str),
    locale: Option<String>,
) -> Map<String, Value> {
    let mut data = Map::new();
    let mut sources = Map::new();
    sources.insert(
        "left".into(),
        from(left.0, left.1, found.left.rows, &found.left.readings, locale.clone()),
    );
    sources.insert(
        "right".into(),
        from(right.0, right.1, found.right.rows, &found.right.readings, locale),
    );
    data.insert("from".into(), Value::Object(sources));
    let on: Vec<Value> = found
        .on
        .iter()
        .map(|(l, r)| Value::from(vec![l.as_str(), r.as_str()]))
        .collect();
    data.insert("on".into(), Value::from(on));
    data.insert(
        "columns".into(),
        found.columns.iter().map(|c| Value::from(c.name.as_str())).collect(),
    );
    data.insert(
        "types".into(),
        found
            .columns
            .iter()
            .map(|c| Value::from(c.column.kind.label()))
            .collect(),
    );
    data
}

/// `data_join`'s tables, by their full names: `left_table` (else the left's default) and
/// `right_table` (else, within one export, `left_table`'s parent, as a child joins its parent
/// by `#parent`; else the right's default).
fn join_tables(
    args: &DataJoin,
    call: &Call<'_>,
    (left, right): (&Arc<Opened>, &Arc<Opened>),
) -> Result<(String, String), ToolError> {
    let ltable = call.table_of(left, args.left_table.as_deref(), "left_table")?;
    let default = || right.store.default_table().name().to_owned();
    let rtable = match args.right_table.as_deref() {
        Some(given) => call.table_of(right, Some(given), "right_table")?,
        None if Arc::ptr_eq(left, right) => left
            .store
            .find_table(&ltable)
            .ok()
            .and_then(|t| t.parent())
            .map_or_else(default, str::to_owned),
        None => default(),
    };
    Ok((ltable, rtable))
}

/// `data_join`'s handler.
pub(super) fn data_join(
    args: &DataJoin,
    call: &Call<'_>,
    notes: &mut Vec<String>,
) -> Result<ToolResult<Value>, ToolError> {
    let left = call.export_at(&args.left, "left", notes)?;
    let right = match args.right.as_deref() {
        Some(name) if name != left.export && name != args.left => call.export_at(name, "right", notes)?,
        _ => Arc::clone(&left),
    };
    let (ltable, rtable) = join_tables(args, call, (&left, &right))?;
    let (ltable, rtable) = (ltable.as_str(), rtable.as_str());
    let cursor = Cursor::of(&call.arguments);
    let start = start_of(&cursor, args.cursor.as_deref(), call)?;
    let spec = join_spec(args, call, start, notes)?;
    let sides = (
        Side {
            store: &left.store,
            table: ltable,
        },
        Side {
            store: &right.store,
            table: rtable,
        },
    );
    let found = join(sides.0, sides.1, &spec, call.scan()).map_err(|e| {
        let named = if matches!(e, ooxml_data::query::QueryError::NoTable { .. }) && left.export != right.export {
            &right.export
        } else {
            &left.export
        };
        call.query_error(named, e)
    })?;

    let mut data = join_head(&found, (&left, ltable), (&right, rtable), call.session.locale_tag());
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 80);
    let text_chars = usize::try_from(TEXT_CHARS).unwrap_or(usize::MAX);
    let joined = found.rows.iter().zip(&found.cells).map(|((l, r), cells)| {
        let mut cut_here = 0;
        let row: Value = cells.iter().map(|c| cell(c, text_chars, &mut cut_here)).collect();
        let at = Value::from(vec![Value::from(l + 1), r.map_or(Value::Null, |r| Value::from(r + 1))]);
        (row, at, cut_here)
    });
    let (taken, by_chars) = fitting(joined, room, |(v, at, _)| size(v) + size(at) + 4);
    let texts = taken.iter().map(|(_, _, n)| n).sum();
    let page = Page {
        cursor: &cursor,
        start,
        shown: taken.len() as u64,
        total: found.total,
        by_chars,
        texts,
    };
    let (rows, at): (Vec<Value>, Vec<Value>) = taken.into_iter().map(|(v, a, _)| (v, a)).unzip();
    data.insert("rows".into(), Value::from(rows));
    data.insert("at".into(), Value::from(at));
    let summary = format!(
        "{} of {} joined rows of {} {ltable} and {} {rtable}",
        page.shown, found.total, left.export, right.export
    );
    let mut done_ = paged(data, &page, summary);
    if let Some(keep) = super::keep::wanted(call, args.id.as_deref())? {
        let rows = keep.rows(found.columns.len(), found.total, args.limit)?;
        let all = if start == 0 && found.rows.len() >= rows {
            found
        } else {
            let all = Join {
                offset: 0,
                limit: rows,
                ..spec
            };
            join(sides.0, sides.1, &all, call.scan()).map_err(|e| call.query_error(&left.export, e))?
        };
        keep.joined(&mut done_, (&left, ltable), (&right, rtable), &all)?;
    }
    if texts > 0 {
        done_.warnings.push(format!(
            "{texts} texts cut at {TEXT_CHARS} characters: data_query reads them whole (text_chars)"
        ));
    }
    done(done_)
}
