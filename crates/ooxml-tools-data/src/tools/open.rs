//! Owns: `data_open` (an export, a zip's member or every data member of a zip read into the
//! store as the call says; each table's rows, columns and types and how its columns were
//! read; the members skipped and why; the exports closed to make room; a zip with more data
//! members than may be open listed a page at a time instead) and `data_close`.
//!
//! Must not: read a host path from the call.

use super::query::{paged, start_of, Page};
use super::{closed_warning, done, Call};
use crate::args::{DataClose, DataDateOrder, DataDecimal, DataOpen, DataRead, DataType};
use crate::reply::{budget, fit_rows, key, readings, size, Cursor};
use crate::session::{MemberBrief, Opened};
use ooxml_data::query::ColumnType;
use ooxml_data::{ColumnRead, DateOrder, ReadAs};
use ooxml_tools::{Done, ToolError, ToolResult};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The members a skipped reason lists, the rest counted.
const SKIPPED_LISTED: usize = 50;

fn decimal(d: DataDecimal) -> char {
    match d {
        DataDecimal::Point => '.',
        DataDecimal::Comma => ',',
    }
}

fn date_order(o: DataDateOrder) -> DateOrder {
    match o {
        DataDateOrder::Dmy => DateOrder::Dmy,
        DataDateOrder::Mdy => DateOrder::Mdy,
    }
}

fn read_as(t: DataType) -> ReadAs {
    match t {
        DataType::Text => ReadAs::Text,
        DataType::Bool => ReadAs::Bool,
        DataType::Int => ReadAs::Int,
        DataType::Float => ReadAs::Float,
        DataType::Date => ReadAs::Date,
        DataType::Timestamp => ReadAs::Timestamp,
        DataType::EpochSeconds => ReadAs::EpochSeconds,
        DataType::EpochMillis => ReadAs::EpochMillis,
        DataType::Time => ReadAs::Time,
    }
}

fn column_read(r: &DataRead) -> ColumnRead {
    ColumnRead {
        table: r.table.clone(),
        column: r.column.clone(),
        as_type: r.as_.map(read_as),
        decimal: r.decimal.map(decimal),
        date_order: r.date_order.map(date_order),
        two_digit_years_from: r.two_digit_years_from.and_then(|y| i32::try_from(y).ok()),
    }
}

/// An open export as `data_open` lists it: its key, each table's rows, columns and types,
/// how columns were read, and what its import changed of its records.
fn listed(opened: &Opened) -> Value {
    let mut out = Map::new();
    out.insert("export".into(), Value::from(opened.export.as_str()));
    out.insert("key".into(), Value::from(key(opened)));
    let tables: Vec<Value> = opened
        .store
        .tables()
        .map(|t| {
            let fields = t.schema().fields();
            let mut table = Map::new();
            table.insert("table".into(), Value::from(t.name()));
            table.insert("rows".into(), Value::from(t.rows()));
            table.insert(
                "columns".into(),
                fields.iter().map(|f| Value::from(f.name().as_str())).collect(),
            );
            table.insert(
                "types".into(),
                fields
                    .iter()
                    .map(|f| Value::from(ColumnType::of(f.data_type()).map_or("other", ColumnType::label)))
                    .collect(),
            );
            let read: Vec<_> = opened
                .report
                .readings
                .iter()
                .filter(|r| r.table == t.name())
                .cloned()
                .collect();
            let read = readings(&read, Some(t.name()));
            if !read.is_empty() {
                table.insert("readings".into(), Value::Object(read));
            }
            Value::Object(table)
        })
        .collect();
    out.insert("tables".into(), Value::from(tables));
    let report = &opened.report;
    if let Some(d) = report.delimiter {
        out.insert("delimiter".into(), Value::from(d.to_string()));
    }
    for (name, n) in [("padded_rows", report.padded_rows), ("empty_lines", report.empty_lines)] {
        if n > 0 {
            out.insert(name.into(), Value::from(n));
        }
    }
    if !report.renamed.is_empty() {
        let renamed: Map<String, Value> = report
            .renamed
            .iter()
            .map(|(_, name, header)| (name.clone(), Value::from(header.as_str())))
            .collect();
        out.insert("renamed".into(), Value::Object(renamed));
    }
    Value::Object(out)
}

/// `data_open`'s handler.
pub(super) fn data_open(
    args: &DataOpen,
    call: &Call<'_>,
    notes: &mut Vec<String>,
) -> Result<ToolResult<Value>, ToolError> {
    let session = call.session;
    let named = session.named(&args.export).map_err(|e| call.open_error(e))?;
    let mut import = session.import(&named, ooxml_data::Format::Csv);
    import.header = args.header.unwrap_or(true);
    import.decimal = args.decimal.map(decimal);
    import.date_order = args.date_order.map(date_order);
    import.schema = args.read.iter().flatten().map(column_read).collect();
    let opening = session
        .open(&named, &import, call.cancel)
        .map_err(|e| call.open_error(e))?;

    let mut data = Map::new();
    if let Some(tag) = import.user_locale.as_ref().map(|l| l.language.to_string()) {
        data.insert("locale".into(), Value::from(tag));
    }
    if let Some(members) = &opening.listed {
        return members_page(args, call, members, data);
    }
    if args.cursor.as_deref().is_some_and(|c| !c.is_empty()) {
        notes.push("cursor pages a zip's members listing only: ignored".to_owned());
    }
    let room = budget(call.limits);
    let mut used = size(&Value::Object(data.clone()));
    let (mut shown, mut more) = (Vec::new(), Vec::new());
    for opened in &opening.opened {
        let entry = listed(opened);
        let n = size(&entry);
        if more.is_empty() && used + n <= room {
            used += n;
            shown.push(entry);
        } else {
            more.push(Value::from(opened.export.as_str()));
        }
    }
    data.insert("exports".into(), Value::from(shown));
    let mut warnings: Vec<String> = closed_warning(&opening.closed, session.limits().max_open)
        .into_iter()
        .collect();
    if !more.is_empty() {
        warnings.push(format!(
            "{} exports did not fit: data_profile gives each one's columns",
            more.len()
        ));
        data.insert("more_exports".into(), Value::from(more));
    }
    if !opening.skipped.is_empty() {
        data.insert("skipped".into(), skipped(&opening.skipped));
    }

    let count = opening.opened.len();
    let all_kept = opening.unchanged.iter().all(|&u| u);
    let summary = format!(
        "Opened {} export{} of {}{}",
        count,
        if count == 1 { "" } else { "s" },
        args.export,
        if opening.skipped.is_empty() {
            String::new()
        } else {
            format!("; skipped {}", opening.skipped.len())
        }
    );
    let mut done_ = Done::new(summary);
    done_.data = Some(Value::Object(data));
    done_.warnings = warnings;
    let mut result = done(done_)?;
    if all_kept && count > 0 {
        result.app.unchanged = true;
        result
            .warnings
            .push(format!("{} was open already as asked: nothing read again", args.export));
    }
    Ok(result)
}

/// The members skipped, by why: each reason's members, past [`SKIPPED_LISTED`] counted.
fn skipped(members: &[(String, String)]) -> Value {
    let mut by_why: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (member, why) in members {
        by_why.entry(why).or_default().push(member);
    }
    let skipped: Map<String, Value> = by_why
        .into_iter()
        .map(|(why, members)| {
            let mut listed: Vec<Value> = members.iter().take(SKIPPED_LISTED).map(|m| Value::from(*m)).collect();
            if members.len() > SKIPPED_LISTED {
                listed.push(Value::from(format!("and {} more", members.len() - SKIPPED_LISTED)));
            }
            (why.to_owned(), Value::from(listed))
        })
        .collect();
    Value::Object(skipped)
}

/// A zip with more data members than may be open: a page of its members (each its export,
/// bytes and kind), none opened, and how to open one.
fn members_page(
    args: &DataOpen,
    call: &Call<'_>,
    members: &[MemberBrief],
    mut data: Map<String, Value>,
) -> Result<ToolResult<Value>, ToolError> {
    let cursor = Cursor::of(&call.arguments);
    let start = start_of(&cursor, args.cursor.as_deref(), call)?;
    let data_members = members
        .iter()
        .filter(|m| matches!(m.kind.as_str(), "csv" | "tsv" | "json"))
        .count();
    data.insert("zip".into(), Value::from(args.export.as_str()));
    data.insert("data_members".into(), Value::from(data_members));
    data.insert("columns".into(), Value::from(vec!["export", "bytes", "kind"]));
    let room = budget(call.limits).saturating_sub(size(&Value::Object(data.clone())) + 120);
    let rows = members
        .iter()
        .skip(usize::try_from(start).unwrap_or(usize::MAX))
        .map(|m| {
            let row = Value::from(vec![
                Value::from(m.export.as_str()),
                Value::from(m.bytes),
                Value::from(m.kind.as_str()),
            ]);
            (row, 0)
        });
    let (rows, by_chars, _) = fit_rows(rows, room);
    let page = Page {
        cursor: &cursor,
        start,
        shown: rows.len() as u64,
        total: members.len() as u64,
        by_chars,
        texts: 0,
    };
    data.insert("members".into(), Value::from(rows));
    let summary = format!(
        "Listed {} of {} members of {}: none opened",
        page.shown,
        members.len(),
        args.export
    );
    let mut done_ = paged(data, &page, summary);
    done_.warnings.push(format!(
        "{} holds {data_members} data exports, more than the {} that may be open: open one by its export \
         (data_open {{\"export\": \"{}\"}})",
        args.export,
        call.session.limits().max_open,
        members
            .iter()
            .find(|m| matches!(m.kind.as_str(), "csv" | "tsv" | "json"))
            .map_or(args.export.as_str(), |m| m.export.as_str())
    ));
    done(done_)
}

/// `data_close`'s handler: closing what is not open changes nothing (a note says so).
pub(super) fn data_close(
    args: &DataClose,
    call: &Call<'_>,
    _notes: &mut Vec<String>,
) -> Result<ToolResult<Value>, ToolError> {
    let closed = call.session.close(&args.export);
    if closed.is_empty() {
        return Ok(ToolResult::no_op(
            format!("{} is not open", args.export),
            format!("{} was not open: nothing closed", args.export),
        ));
    }
    let mut done_ = Done::new(format!("Closed {}", closed.join(", ")));
    done_.removed = closed;
    done(done_)
}
