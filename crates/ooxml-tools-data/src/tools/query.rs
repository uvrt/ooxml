//! Owns: `data_query` (a table's rows that meet every filter, sorted, from an offset; rows
//! in order with neither) and `data_profile` (each column's type, blanks, distinct values,
//! least and greatest), each a page within the reply's budget: the columns named once, the
//! values as rows, `from` saying where they come from, and what a page left out said with
//! the total and the next page's cursor (tool rule 4).
//!
//! Must not: cut silently.

use super::filters::{settled, tell};
use super::{done, Call};
use crate::args::{DataOp, DataProfile, DataQuery, DataValue, DataWhere};
use crate::reply::{budget, cell, from, size, Cursor};
use ooxml_data::query::{profile, select, Condition, Count, Op, Query, SortKey};
use ooxml_tools::{Done, ToolError, ToolResult};
use serde_json::{Map, Value};

/// Rows per page unless the call says.
pub(super) const ROWS: i64 = 50;

/// Characters of a profile's frequent value (`cut.text` counts the values cut).
const TOP_CHARS: usize = 100;

/// Characters per text unless the call says.
pub(super) const TEXT_CHARS: i64 = 2_000;

fn op(op: DataOp) -> Op {
    match op {
        DataOp::Eq => Op::Eq,
        DataOp::In => Op::In,
        DataOp::Ne => Op::Ne,
        DataOp::NotIn => Op::NotIn,
        DataOp::Gt => Op::Gt,
        DataOp::Lt => Op::Lt,
        DataOp::Gte => Op::Gte,
        DataOp::Lte => Op::Lte,
        DataOp::Contains => Op::Contains,
        DataOp::ContainsAny => Op::ContainsAny,
        DataOp::NotContains => Op::NotContains,
        DataOp::Regex => Op::Regex,
        DataOp::Blank => Op::Blank,
        DataOp::NotBlank => Op::NotBlank,
        DataOp::IsTrue => Op::IsTrue,
        DataOp::IsFalse => Op::IsFalse,
    }
}

/// A filter as the engine takes it: one value or a list, whichever the call gave where
/// the operator takes the other (rule 1, with a note).
pub(super) fn condition(w: &DataWhere, notes: &mut Vec<String>) -> Condition {
    let op = op(w.op);
    let given: Vec<String> = w.value.iter().chain(w.values.iter().flatten()).map(text).collect();
    let values = match op {
        Op::NotContains => given,
        Op::In | Op::NotIn | Op::ContainsAny => {
            if w.values.is_none() && w.value.is_some() {
                notes.push(format!("{}: value read as values", w.column));
            }
            given
        }
        Op::Blank | Op::NotBlank | Op::IsTrue | Op::IsFalse => Vec::new(),
        _ => {
            if w.value.is_none() && given.len() == 1 {
                notes.push(format!("{}: values read as value", w.column));
            }
            given
        }
    };
    Condition {
        column: w.column.clone(),
        op,
        values,
        loose: w.loose.unwrap_or(false),
    }
}

/// A value as the engine reads it: a number as JSON writes it (`99`, `12.5`), a boolean
/// `true` or `false`.
fn text(value: &DataValue) -> String {
    match value {
        DataValue::Str(s) => s.clone(),
        // (a whole number within f64's exact integers is written without a fraction)
        DataValue::Num(x) if x.fract() == 0.0 && x.abs() < 9.0e15 => format!("{}", *x as i64),
        DataValue::Num(x) => x.to_string(),
        DataValue::Bool(b) => b.to_string(),
    }
}

/// The most items a page of a data tool gives.
pub(super) const MAX_LIMIT: i64 = 500;

/// The call's `limit`, default [`ROWS`]; past [`MAX_LIMIT`], the most, with a note (rule 1:
/// a larger page is what was meant, and the next page's cursor gives the rest).
pub(super) fn page_limit(limit: Option<i64>, notes: &mut Vec<String>) -> usize {
    if let Some(n) = limit.filter(|&n| n > MAX_LIMIT) {
        notes.push(format!(
            "limit {n} is past the most, {MAX_LIMIT}: gave {MAX_LIMIT} a page"
        ));
    }
    count(limit, ROWS, MAX_LIMIT)
}

/// `cells` as a page's row, each text at most `chars` characters; when the page's first,
/// within `alone` characters, its texts cut further until it fits, so one long text never
/// takes a reply past its budget: the row, the texts cut, and the characters they were cut
/// at.
fn page_row(cells: &[ooxml_data::query::Cell], mut chars: usize, alone: Option<usize>) -> (Value, usize, usize) {
    let row = |chars: usize| {
        let mut cut_here = 0;
        let values: Value = cells.iter().map(|c| cell(c, chars, &mut cut_here)).collect();
        (values, cut_here)
    };
    let (mut values, mut cut_here) = row(chars);
    while let Some(room) = alone.filter(|&room| size(&values) > room && chars > 1) {
        chars = (chars.min(room / cells.len().max(1)) / 2).max(1);
        (values, cut_here) = row(chars);
    }
    (values, cut_here, chars)
}

/// The cut texts `data_query` lists with their whole length: at most this many a page.
const LONG_LISTED: usize = 5;

/// Lists in `long` the texts of `row` (`cells`, of `columns`) longer than `chars`, each as
/// `[row from 1, column, its whole length in characters]`, while fewer than
/// [`LONG_LISTED`] are.
fn long_texts(
    long: &mut Vec<Value>,
    row: u64,
    cells: &[ooxml_data::query::Cell],
    columns: &[ooxml_data::query::Column],
    chars: usize,
) {
    for (c, column) in cells.iter().zip(columns) {
        if long.len() >= LONG_LISTED {
            return;
        }
        if let ooxml_data::query::Cell::Text(t) = c {
            let whole = t.chars().count();
            if whole > chars {
                long.push(Value::from(vec![
                    Value::from(row + 1),
                    Value::from(column.name.as_str()),
                    Value::from(whole),
                ]));
            }
        }
    }
}

/// `n` as a count of the call's `i64` argument, within `1..=max`.
pub(super) fn count(n: Option<i64>, default: i64, max: i64) -> usize {
    usize::try_from(n.unwrap_or(default).clamp(1, max)).unwrap_or(1)
}

/// What a page left out: the rows after it, and what stopped it (`limit`, or `chars`: the
/// reply's budget); the texts it cut.
pub(super) fn cut(left: u64, by_chars: bool, texts: usize) -> Option<Value> {
    let mut cut = Map::new();
    if left > 0 {
        cut.insert("rows".into(), Value::from(left));
        cut.insert("by".into(), Value::from(if by_chars { "chars" } else { "limit" }));
    }
    if texts > 0 {
        cut.insert("text".into(), Value::from(texts));
    }
    (!cut.is_empty()).then_some(Value::Object(cut))
}

/// Where a page of a paged answer stands: its call's cursors, where it starts, how many it
/// gives of how many, whether the reply's budget stopped it, and the texts it cut.
pub(super) struct Page<'a> {
    pub cursor: &'a Cursor,
    pub start: u64,
    pub shown: u64,
    pub total: u64,
    pub by_chars: bool,
    pub texts: usize,
}

/// The first item of a paged call: the offset its cursor names, else 0.
pub(super) fn start_of(cursor: &Cursor, given: Option<&str>, call: &Call<'_>) -> Result<u64, ToolError> {
    Ok(cursor.read(given, call.with(&["cursor"], &[]))?.unwrap_or(0))
}

/// A page's reply: `data` with what it left out (`cut`), the total, and the next page's
/// cursor while there is one (tool rule 4).
pub(super) fn paged(mut data: Map<String, Value>, page: &Page<'_>, summary: String) -> Done {
    let next = page.start.saturating_add(page.shown);
    let left = page.total.saturating_sub(next);
    if let Some(cut) = cut(left, page.by_chars, page.texts) {
        data.insert("cut".into(), cut);
    }
    let mut done_ = Done::new(summary);
    done_.total = Some(page.total);
    if left > 0 && page.shown > 0 {
        done_.next_cursor = Some(page.cursor.at(next));
    }
    done_.data = Some(Value::Object(data).into());
    done_
}

/// `data_query`'s handler.
pub(super) fn data_query(args: &DataQuery, call: &Call<'_>, notes: &mut Vec<String>) -> Result<ToolResult, ToolError> {
    let opened = call.export(&args.export, notes)?;
    let table = call.table_of(&opened, args.table.as_deref(), "table")?;
    let table = table.as_str();
    let cursor = Cursor::of(&call.arguments);
    let start = match cursor.read(args.cursor.as_deref(), call.with(&["cursor"], &[]))? {
        Some(at) => at,
        None => u64::try_from(args.offset.unwrap_or(0)).unwrap_or(0),
    };
    let (given, told) = settled(args.where_.as_ref(), call, (&opened, table), notes);
    let query = Query {
        columns: args.columns.clone().unwrap_or_default(),
        filter: given.conditions(),
        sort: args
            .sort
            .iter()
            .flatten()
            .map(|s| SortKey {
                column: s.column.clone(),
                desc: s.desc.unwrap_or(false),
            })
            .collect(),
        offset: start,
        limit: page_limit(args.limit, notes),
    };
    let found = select(&opened.store, table, &query, call.scan()).map_err(|e| call.query_error(&opened.export, e))?;
    let text_chars = count(args.text_chars, TEXT_CHARS, i64::MAX);

    let mut data = Map::new();
    data.insert(
        "from".into(),
        from(&opened, table, found.source.rows, &found.source.readings),
    );
    data.insert(
        "columns".into(),
        found.columns.iter().map(|c| Value::from(c.name.as_str())).collect(),
    );
    data.insert(
        "types".into(),
        found.columns.iter().map(|c| Value::from(c.kind.label())).collect(),
    );
    let read = (&*opened, table, found.source.rows);
    let told = tell(&given, call, read, (found.total, told), (&mut data, notes))?;
    // Room for `rows`, `at`, `cut` and their punctuation.
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 80);
    let (mut rows, mut at, mut used, mut texts, mut long) = (Vec::new(), Vec::new(), 0, 0, Vec::new());
    for (row, cells) in found.rows.iter().zip(&found.cells) {
        let at_size = row.to_string().len() + 4;
        let alone = rows.is_empty().then(|| room.saturating_sub(at_size));
        let (values, cut_here, chars) = page_row(cells, text_chars, alone);
        let n = size(&values) + at_size;
        if !rows.is_empty() && used + n > room {
            break;
        }
        used += n;
        texts += cut_here;
        if cut_here > 0 {
            long_texts(&mut long, *row, cells, &found.columns, chars);
        }
        rows.push(values);
        at.push(Value::from(row + 1));
    }
    let shown = rows.len() as u64;
    data.insert("rows".into(), Value::from(rows));
    data.insert("at".into(), Value::from(at));
    let next = start.saturating_add(shown);
    let left = found.total.saturating_sub(next);
    if let Some(mut cut) = cut(left, (shown as usize) < found.rows.len(), texts) {
        if let Some(cut) = cut.as_object_mut().filter(|_| !long.is_empty()) {
            cut.insert("long".into(), Value::from(long));
        }
        data.insert("cut".into(), cut);
    }
    let mut done_ = Done::new(format!("{shown} of {} rows of {} {table}", found.total, opened.export));
    done_.total = Some(found.total);
    if left > 0 && shown > 0 {
        done_.next_cursor = Some(cursor.at(next));
    }
    done_.data = Some(Value::Object(data).into());
    if let Some(keep) = super::keep::wanted(call, args.id.as_deref(), &told)? {
        keep.selection(&mut done_, (&opened, table), &query, (found, args.limit))?;
    }
    done(done_)
}

/// `data_profile`'s handler: every column asked for profiled, a page of them given.
pub(super) fn data_profile(
    args: &DataProfile,
    call: &Call<'_>,
    notes: &mut Vec<String>,
) -> Result<ToolResult, ToolError> {
    let opened = call.export(&args.export, notes)?;
    let table = call.table_of(&opened, args.table.as_deref(), "table")?;
    let table = table.as_str();
    let cursor = Cursor::of(&call.arguments);
    let start = cursor
        .read(args.cursor.as_deref(), call.with(&["cursor"], &[]))?
        .unwrap_or(0);
    let asked = args.columns.clone().unwrap_or_default();
    let cap = call.session.limits().profile_cap;
    let found =
        profile(&opened.store, table, &asked, cap, call.scan()).map_err(|e| call.query_error(&opened.export, e))?;

    let mut data = Map::new();
    data.insert(
        "from".into(),
        from(&opened, table, found.source.rows, &found.source.readings),
    );
    data.insert(
        "columns".into(),
        ["column", "type", "blanks", "distinct", "min", "max", "top"]
            .into_iter()
            .map(Value::from)
            .collect(),
    );
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 80);
    let (mut rows, mut used, mut texts) = (Vec::new(), 0, 0);
    let total = found.columns.len() as u64;
    for c in found.columns.iter().skip(usize::try_from(start).unwrap_or(usize::MAX)) {
        let distinct = match c.distinct {
            Count::Exact(n) => Value::from(n),
            Count::Over(cap) => Value::from(format!(">{cap}")),
        };
        let mut cut_here = 0;
        let row = Value::from(vec![
            Value::from(c.column.name.as_str()),
            Value::from(c.column.kind.label()),
            Value::from(c.blanks),
            distinct,
            cell(&c.min, 200, &mut cut_here),
            cell(&c.max, 200, &mut cut_here),
            c.top
                .iter()
                .map(|(value, n)| Value::from(vec![cell(value, TOP_CHARS, &mut cut_here), Value::from(*n)]))
                .collect(),
        ]);
        let n = size(&row) + 2;
        if !rows.is_empty() && used + n > room {
            break;
        }
        used += n;
        texts += cut_here;
        rows.push(row);
    }
    let shown = rows.len() as u64;
    data.insert("rows".into(), Value::from(rows));
    let next = start.saturating_add(shown);
    let left = total.saturating_sub(next);
    if let Some(mut cut) = cut(left, true, texts) {
        if let Some(c) = cut.as_object_mut() {
            if let Some(rows) = c.remove("rows") {
                c.insert("columns".into(), rows);
            }
        }
        data.insert("cut".into(), cut);
    }
    let mut done_ = Done::new(format!(
        "Profiled {shown} of {total} columns of {} {table}",
        opened.export
    ));
    done_.total = Some(total);
    if left > 0 && shown > 0 {
        done_.next_cursor = Some(cursor.at(next));
    }
    done_.data = Some(Value::Object(data).into());
    done(done_)
}
