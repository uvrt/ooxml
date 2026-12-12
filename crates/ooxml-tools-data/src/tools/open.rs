//! Owns: `data_open` (an export, a zip's member or every data member of a zip read into the
//! store as the call says; each table's rows, columns and types and how its columns were
//! read; the members skipped and why) and `data_close`.
//!
//! Must not: read a host path from the call.

use super::{done, Call};
use crate::args::{DataClose, DataDateOrder, DataDecimal, DataOpen, DataRead, DataType};
use crate::reply::{budget, key, readings, size};
use crate::session::Opened;
use ooxml_data::query::ColumnType;
use ooxml_data::{ColumnRead, DateOrder, ReadAs, TextEncoding};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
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
        blank_values: r.blank_values.clone().unwrap_or_default(),
    }
}

/// A `header_line` the call sent (not in the definition: `skip_lines` says it) taken as
/// `skip_lines` one less, with a note (tool rule 1); one that disagrees with the call's
/// `skip_lines` is refused, with the call without it.
pub(super) fn header_line_as_skip(call: &mut Call<'_>, arguments: &mut Value) -> Result<Option<String>, ToolError> {
    let Some(header) = arguments.as_object_mut().and_then(|a| a.shift_remove("header_line")) else {
        return Ok(None);
    };
    let Some(line) = header.as_u64().filter(|&l| l >= 1) else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("header_line {header} is not a line number (from 1): skip_lines gives the lines above the header"),
            WayOut::call(call.with(&["header_line"], &[])),
        )
        .at("header_line"));
    };
    let skip = line - 1;
    if let Some(given) = arguments.get("skip_lines").filter(|s| s.as_u64() != Some(skip)) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("skip_lines {given} and header_line {line} disagree: header_line is skip_lines + 1"),
            WayOut::call(call.with(&["header_line"], &[])),
        )
        .at("header_line"));
    }
    if let Some(a) = arguments.as_object_mut() {
        a.insert("skip_lines".into(), Value::from(skip));
    }
    call.arguments.shift_remove("header_line");
    call.arguments.insert("skip_lines".into(), Value::from(skip));
    Ok(Some(format!("header_line {line} read as skip_lines {skip}")))
}

/// The encoding the call names, if any (an empty one is none).
fn encoding(args: &DataOpen, call: &Call<'_>) -> Result<Option<TextEncoding>, ToolError> {
    let Some(label) = args.encoding.as_deref().filter(|l| !l.trim().is_empty()) else {
        return Ok(None);
    };
    TextEncoding::for_label(label).map(Some).ok_or_else(|| {
        let names = [
            "utf-8",
            "windows-1252",
            "utf-16le",
            "utf-16be",
            "iso-8859-2",
            "windows-1251",
            "shift_jis",
            "gbk",
        ];
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{label:?} is not an encoding: give a WHATWG label, such as windows-1252"),
            WayOut::names(names).unwrap_or_else(|| WayOut::call(call.with(&["encoding"], &[]))),
        )
        .at("encoding")
    })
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
    let default = opened.store.default_table();
    if default.parent().is_some() {
        out.insert("default_table".into(), Value::from(default.name()));
    }
    let report = &opened.report;
    if let Some(d) = report.delimiter {
        out.insert("delimiter".into(), Value::from(d.to_string()));
    }
    if let Some((name, by)) = &report.encoding {
        out.insert("encoding".into(), Value::from(name.as_str()));
        out.insert("encoding_by".into(), serde_json::to_value(by).unwrap_or_default());
    }
    for (name, n) in [
        ("padded_rows", report.padded_rows),
        ("empty_lines", report.empty_lines),
        ("extra_rows", report.extra_rows),
        ("skipped_lines", report.skipped_lines),
    ] {
        if n > 0 {
            out.insert(name.into(), Value::from(n));
        }
    }
    if report.extra_rows > 0 {
        out.insert("extra_records".into(), Value::from(report.extra_records.clone()));
    }
    if report.skipped_lines > 0 {
        out.insert("skipped".into(), Value::from(report.skipped.clone()));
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
    _notes: &mut Vec<String>,
) -> Result<ToolResult<Value>, ToolError> {
    let session = call.session;
    let named = session.named(&args.export).map_err(|e| call.open_error(e))?;
    let mut import = session.import(&named, ooxml_data::Format::Csv);
    import.header = args.header.unwrap_or(true);
    import.decimal = args.decimal.map(decimal);
    import.date_order = args.date_order.map(date_order);
    import.schema = args.read.iter().flatten().map(column_read).collect();
    import.blank_values = args.blank_values.clone().unwrap_or_default();
    import.encoding = encoding(args, call)?;
    import.skip_lines = args.skip_lines.and_then(|n| u64::try_from(n).ok());
    let opening = session
        .open(&named, &import, call.cancel)
        .map_err(|e| call.open_error(e))?;

    let room = budget(call.limits);
    let mut data = Map::new();
    if let Some(tag) = import.user_locale.as_ref().map(|l| l.language.to_string()) {
        data.insert("locale".into(), Value::from(tag));
    }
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
    let mut warnings = Vec::new();
    if !more.is_empty() {
        warnings.push(format!(
            "{} exports did not fit: data_profile gives each one's columns",
            more.len()
        ));
        data.insert("more_exports".into(), Value::from(more));
    }
    if !opening.skipped.is_empty() {
        let mut by_why: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (member, why) in &opening.skipped {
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
        data.insert("skipped".into(), Value::Object(skipped));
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
