//! Owns: `data_distinct` (a column's distinct values among the rows that meet every filter,
//! the most frequent first, each with its count) and `data_search` (text, or a value, found
//! in every column of every table of an export), each a page within the reply's budget with
//! what it left out said: the total, `cut` and the next page's cursor (tool rule 4).
//!
//! Must not: cut silently.

use super::filters::{settled, tell};
use super::query::{page_limit, paged, start_of, Page};
use super::{done, Call};
use crate::args::{DataDistinct, DataSearch};
use crate::reply::{budget, cell, export_from, fit_rows, from, size, Cursor};
use crate::session::Opened;
use ooxml_data::query::{distinct, search, Distinct, Matcher, QueryError, Search};
use ooxml_tools::filters::{unquoted, Filters};
use ooxml_tools::{Refusal, ToolError, ToolResult, WayOut};
use serde_json::{Map, Value};

/// The distinct values `data_distinct` counts exactly; past them it gives the most frequent
/// (the same bar as a grouping's groups).
pub(super) const MAX_DISTINCT: usize = ooxml_data::query::MAX_GROUPS;

/// The hits pages reach: past them a search says so and asks for a longer text (its total
/// and its count per table still count every hit).
pub(super) const MAX_SEARCH_HITS: usize = 10_000;

/// Characters of a value a distinct value or a hit gives (`cut.text` counts the values cut).
const VALUE_CHARS: usize = 200;

/// `data_distinct`'s handler.
pub(super) fn data_distinct(
    args: &DataDistinct,
    call: &Call<'_>,
    notes: &mut Vec<String>,
) -> Result<ToolResult, ToolError> {
    let opened = call.export(&args.export, notes)?;
    let table = call.table_of(&opened, args.table.as_deref(), "table")?;
    let table = table.as_str();
    let cursor = Cursor::of(&call.arguments);
    let start = start_of(&cursor, args.cursor.as_deref(), call)?;
    let (given, told) = settled(args.where_.as_ref(), call, (&opened, table), notes);
    let filter = given.conditions();
    let wanted = usize::try_from(start)
        .unwrap_or(usize::MAX)
        .saturating_add(page_limit(args.limit, notes));
    let found = distinct(
        &opened.store,
        table,
        &args.column,
        &filter,
        (wanted, MAX_DISTINCT),
        call.scan(),
    )
    .map_err(|e| call.query_error(&opened.export, e))?;

    let mut data = Map::new();
    data.insert(
        "from".into(),
        from(&opened, table, found.source.rows, &found.source.readings),
    );
    data.insert("column".into(), Value::from(found.column.name.as_str()));
    data.insert("type".into(), Value::from(found.column.kind.label()));
    if found.at_least {
        data.insert("total_at_least".into(), Value::Bool(true));
        notes.push(past_the_cap(&found));
    }
    data.insert("matched".into(), Value::from(found.rows));
    data.insert("blanks".into(), Value::from(found.blanks));
    let read = (&*opened, table, found.source.rows);
    let told = tell(&given, call, read, (found.rows, told), (&mut data, notes))?;
    data.insert("columns".into(), Value::from(vec!["value", "count"]));
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 80);
    let values = found
        .values
        .iter()
        .skip(usize::try_from(start).unwrap_or(usize::MAX))
        .map(|(value, n)| {
            let mut cut_here = 0;
            let row = Value::from(vec![cell(value, VALUE_CHARS, &mut cut_here), Value::from(*n)]);
            (row, cut_here)
        });
    let (rows, by_chars, texts) = fit_rows(values, room);
    let page = Page {
        cursor: &cursor,
        start,
        shown: rows.len() as u64,
        total: found.distinct,
        by_chars,
        texts,
    };
    data.insert("rows".into(), Value::from(rows));
    let at_least = if found.at_least { "at least " } else { "" };
    let summary = format!(
        "{} of {at_least}{} distinct values of {} in {} {table}",
        page.shown, found.distinct, found.column.name, opened.export
    );
    let mut done_ = paged(data, &page, summary);
    if let Some(keep) = super::keep::wanted(call, args.id.as_deref(), &told)? {
        let values = keep.rows(2, found.distinct, args.limit)?;
        let mut all = if found.values.len() >= values {
            found
        } else {
            distinct(
                &opened.store,
                table,
                &args.column,
                &filter,
                (values, MAX_DISTINCT),
                call.scan(),
            )
            .map_err(|e| call.query_error(&opened.export, e))?
        };
        all.values.truncate(values);
        keep.distinct(&mut done_, (&opened, table), &all, &filter)?;
    }
    done(done_)
}

/// The warning past [`MAX_DISTINCT`]: the total is a floor, and which values are surely listed
/// (tool rule 4).
fn past_the_cap(found: &Distinct) -> String {
    format!(
        "more than {} distinct values: total is at least {}, not all of them; every value in more than {} \
         rows is listed with its exact count, rarer ones may be missing",
        MAX_DISTINCT, found.distinct, found.listed_above
    )
}

/// What `args` searches for: its text, or its pattern (case ignored).
///
/// # Errors
/// An empty text: the call with a text to fill. A pattern refused: the call without `regex`, which finds the text as it is, would answer.
fn matcher(args: &DataSearch, call: &Call<'_>) -> Result<Matcher, ToolError> {
    if args.text.is_empty() {
        let mut fill = call.with(&["cursor"], &[("text", Value::from("text"))]);
        fill.fill = vec!["text".to_owned()];
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "text is empty: give the text to find",
            WayOut::call(fill),
        )
        .at("text"));
    }
    if !args.regex.unwrap_or(false) {
        return Ok(Matcher::contains(std::slice::from_ref(&args.text), false));
    }
    Matcher::regex(&args.text, true).map_err(|e| match e {
        QueryError::BadPattern { .. } | QueryError::Limit { .. } => ToolError::refusal(
            Refusal::InvalidArguments,
            e.to_string(),
            WayOut::call(call.with(&["regex", "cursor"], &[])),
        )
        .at("text"),
        other => call.query_error(&args.export, other),
    })
}

/// The first `wanted` hits of `matcher`; where a text in quotes has none, those of the text
/// without them, said so.
///
/// # Errors
/// The store cannot be read; cancelled.
fn searched(
    args: &DataSearch,
    call: &Call<'_>,
    opened: &Opened,
    (matcher, wanted): (&Matcher, usize),
) -> Result<(Search, Filters), ToolError> {
    let look = |matcher: &Matcher| {
        search(&opened.store, matcher, wanted, call.scan()).map_err(|e| call.query_error(&opened.export, e))
    };
    let (found, mut told) = (look(matcher)?, Filters::default());
    if let Some(inner) = unquoted(&args.text).filter(|_| found.total == 0 && !args.regex.unwrap_or(false)) {
        let bare = look(&Matcher::contains(&[inner.to_owned()], false))?;
        if bare.total > 0 {
            told.unquoted.push(("/text".into(), None, inner.to_owned()));
            return Ok((bare, told));
        }
    }
    Ok((found, told))
}

/// `data_search`'s handler.
pub(super) fn data_search(
    args: &DataSearch,
    call: &Call<'_>,
    notes: &mut Vec<String>,
) -> Result<ToolResult, ToolError> {
    let matcher = matcher(args, call)?;
    let opened = call.export(&args.export, notes)?;
    let cursor = Cursor::of(&call.arguments);
    let start = start_of(&cursor, args.cursor.as_deref(), call)?;
    let from_ = usize::try_from(start).unwrap_or(usize::MAX).min(MAX_SEARCH_HITS);
    let wanted = from_.saturating_add(page_limit(args.limit, notes)).min(MAX_SEARCH_HITS);
    let (found, told) = searched(args, call, &opened, (&matcher, wanted))?;

    let hits = found.hits.get(from_..).unwrap_or_default();
    let rows = hits.iter().map(|h| {
        let mut cut_here = 0;
        let row = Value::from(vec![
            Value::from(h.table.as_str()),
            Value::from(h.row + 1),
            Value::from(h.column.as_str()),
            cell(&h.cell, VALUE_CHARS, &mut cut_here),
        ]);
        (row, cut_here)
    });
    let mut data = Map::new();
    data.insert("from".into(), Value::Null);
    let by_table: Map<String, Value> = found
        .by_table
        .iter()
        .map(|(t, n)| (t.clone(), Value::from(*n)))
        .collect();
    data.insert("by_table".into(), Value::Object(by_table));
    told.report(&mut data, notes);
    data.insert("columns".into(), Value::from(vec!["table", "row", "column", "value"]));
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 400);
    let (rows, by_chars, texts) = fit_rows(rows, room);
    let shown = rows.len();
    // The readings of the columns the page's hits are in.
    let seen: Vec<_> = opened
        .report
        .readings
        .iter()
        .filter(|r| {
            hits.iter()
                .take(shown)
                .any(|h| h.table == r.table && h.column == r.column)
        })
        .cloned()
        .collect();
    data.insert("from".into(), export_from(&opened, &seen));
    data.insert("rows".into(), Value::from(rows));
    let page = Page {
        cursor: &cursor,
        start: from_ as u64,
        shown: shown as u64,
        total: found.total,
        by_chars,
        texts,
    };
    let summary = format!(
        "{shown} of {} hits of {:?} in {}",
        found.total, args.text, opened.export
    );
    let mut done_ = paged(data, &page, summary);
    let next = page.start.saturating_add(page.shown);
    if found.total > next && !by_chars && next >= MAX_SEARCH_HITS as u64 {
        // Past the hits pages reach: said, with what would answer instead.
        done_.next_cursor = None;
        if let Some(cut) = done_
            .data
            .as_mut()
            .map(ooxml_tools::Data::json_mut)
            .and_then(|d| d.get_mut("cut"))
            .and_then(Value::as_object_mut)
        {
            cut.insert("by".into(), Value::from("max_hits"));
        }
        done_.warnings.push(format!(
            "pages reach the first {MAX_SEARCH_HITS} hits: search a longer text, or data_query a table with contains"
        ));
    }
    done(done_)
}
