//! Owns: `xlsx_validate_data` (xlsx-agent 0.1.43's `tools/validate.py` over `schema.validate`):
//! a workbook checked against a schema ([`schema`]) -- the sheets that must be there, and for
//! each table or region (a `t:` address, or a region declared for the check) its key and its
//! columns' checks ([`check`]), in one pass over the columns checked -- reported by code and
//! address ([`report`]), paged: at most the host's list items a page within its characters,
//! `cut` saying what a page left out (`problems`, `chars`, `tables`, and the problem cells past
//! the problems kept, `cells_not_listed`), `next_cursor` the next page of the same check. A
//! check is made once and kept for its next pages: the last [`KEPT`](super::query::KEPT)
//! checks of a workbook version ([`Kept`], in the version's cache).
//!
//! Must not: change the workbook; give a cell's content in a problem, summary or error.

mod check;
mod report;
mod schema;
#[cfg(test)]
mod tests;

use super::dataset::start_at;
use super::found::{pass_value, pass_window};
use super::page::MARGIN;
use super::query::KEPT;
use super::size::{cursor, dumps, size};
use super::{describe, read_error};
use crate::args::XlsxValidateData;
use crate::call::BookCall;
use check::Check;
use ooxml_base::pystr::casefold;
use ooxml_base::Cancel;
use ooxml_sheets::address::{format_range, nearest, quote_sheet, SheetRef, Span};
use ooxml_sheets::source::{read_region, Region, RegionSpec, SourceErrorKind};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use report::{At, CheckedTable, Problems, Report};
use schema::{BadSchema, ColumnSpec, Place, TableSpec};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

/// How many nearest names a missing sheet, table or column offers.
const NEAREST: usize = 5;

/// `xlsx_validate_data`'s handler (see the module's notes).
///
/// # Errors
/// A schema that is not one (`bad_schema`, where and why); a cursor of another check; what
/// reading a table refuses that is not a problem of the schema's (a sheet that holds no
/// cells, parts that cannot be read).
pub(crate) fn xlsx_validate_data(
    args: &XlsxValidateData,
    call: &BookCall<'_>,
    _: &dyn Cancel,
) -> Result<Done<Value>, ToolError> {
    let schema = call.arguments.get("schema").cloned().unwrap_or(Value::Null);
    let mut ident = String::new();
    dumps(
        &serde_json::json!(["validate", call.doc, call.version, schema]),
        &mut ident,
    );
    let kept = call.sources.kept(|| Ok::<_, ToolError>(Kept::default()))?;
    let report = match kept.get(&ident) {
        Some(found) => found,
        None => {
            let found = Arc::new(validate(call, args)?);
            kept.keep(ident.clone(), Arc::clone(&found));
            found
        }
    };
    let total = report.problems.len();
    let (start, _) = start_at(call.asked(), args.cursor.as_deref(), &ident, (total, 1), Some(call.doc))?;
    page(call, &report, &ident, (start, total))
}

/// One page of `report` from problem `start`.
fn page(
    call: &BookCall<'_>,
    report: &Report,
    ident: &str,
    (start, total): (usize, usize),
) -> Result<Done<Value>, ToolError> {
    let (chars, limit) = (call.limits.result_chars, call.limits.list_items);
    let mut data = Map::new();
    data.insert("doc".into(), Value::from(call.doc));
    data.insert("ok".into(), Value::Bool(report.ok()));
    data.insert("counts".into(), counted(&report.counts));
    data.insert(
        "tables".into(),
        report.tables.iter().take(limit).map(CheckedTable::json).collect(),
    );
    if !report.cache.is_empty() {
        data.insert("cache".into(), counted(&report.cache));
    }
    data.insert("problems".into(), Value::Array(Vec::new()));
    let mut room = data.clone();
    room.insert(
        "cut".into(),
        serde_json::json!({"problems": 1_000_000_000_u64, "chars": true, "tables": 100_000, "cells_not_listed": 1_000_000_000_u64}),
    );
    let big = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    let budget = big(chars)
        - big(MARGIN)
        - big(size(&Value::Object(room)))
        - big(summary(call.doc, report, (1, total, total), true).chars().count());
    let (mut used, mut index, mut full) = (0_i64, start, false);
    let mut shown = Vec::new();
    while index < total && shown.len() < limit {
        let Some(problem) = report.problems.get(index) else {
            break;
        };
        let shaped = problem.json();
        let taken = big(size(&shaped)) + 1;
        if used + taken > budget && !shown.is_empty() {
            full = true;
            break;
        }
        shown.push(shaped);
        used += taken;
        index += 1;
    }
    data.insert("problems".into(), Value::Array(shown));
    let mut cut = Map::new();
    let mut next_cursor = None;
    if index < total {
        cut.insert("problems".into(), Value::from(total - index));
        if full {
            cut.insert("chars".into(), Value::Bool(true));
        }
        next_cursor = Some(cursor(ident, index, 0));
    }
    if report.tables.len() > limit {
        cut.insert("tables".into(), Value::from(report.tables.len() - limit));
    }
    if report.cut > 0 {
        cut.insert("cells_not_listed".into(), Value::from(report.cut));
    }
    if !cut.is_empty() {
        data.insert("cut".into(), Value::Object(cut));
    }
    let mut done = Done::new(summary(
        call.doc,
        report,
        (start + 1, index, total),
        next_cursor.is_some(),
    ));
    done.data = Some(Value::Object(data));
    done.total = Some(u64::try_from(total).unwrap_or(u64::MAX));
    done.next_cursor = next_cursor;
    Ok(done)
}

fn counted(counts: &[(&'static str, usize)]) -> Value {
    Value::Object(counts.iter().map(|(k, n)| ((*k).to_owned(), Value::from(*n))).collect())
}

/// A page's one line: the tables checked, the problem cells by code, which problems of how
/// many, and whether there are more.
fn summary(doc: &str, report: &Report, (first, last, total): (usize, usize, usize), more: bool) -> String {
    let text = format!("{doc}: {} tables checked", report.tables.len());
    if report.ok() {
        return text + "; no problems";
    }
    let counts: Vec<String> = report
        .counts
        .iter()
        .map(|(code, n)| format!("{n} {}", code.replace('_', " ")))
        .collect();
    let text = format!(
        "{text}; problem cells: {}; problems {first}-{last} of {total}",
        counts.join(", ")
    );
    if more {
        text + "; more with next_cursor"
    } else {
        text
    }
}

/// The checks of the last [`KEPT`] schemas of a workbook version, by check.
#[derive(Debug, Default)]
struct Kept(Mutex<VecDeque<(String, Arc<Report>)>>);

impl Kept {
    fn get(&self, key: &str) -> Option<Arc<Report>> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = kept.iter().position(|(k, _)| k == key)?;
        let entry = kept.remove(at)?;
        let found = Arc::clone(&entry.1);
        kept.push_back(entry);
        Some(found)
    }

    fn keep(&self, key: String, found: Arc<Report>) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(k, _)| *k != key);
        kept.push_back((key, found));
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }
}

/// A schema refused, as a tool error: where and why, with what is valid there, or
/// `describe` of the workbook where nothing is (rule 2).
fn bad_schema(call: &BookCall<'_>, bad: BadSchema) -> ToolError {
    let way_out = WayOut::options(bad.options).unwrap_or_else(|| describe(call));
    ToolError::refusal(Refusal::InvalidArguments, bad.message, way_out)
        .at("schema")
        .with_detail("code", Value::from("bad_schema"))
        .with_detail("path", Value::from(bad.path))
}

/// The workbook checked against the schema (0.1's `schema.validate`).
fn validate(call: &BookCall<'_>, args: &XlsxValidateData) -> Result<Report, ToolError> {
    let (sheets, tables) = schema::parse(&args.schema, call.book.date1904()).map_err(|bad| bad_schema(call, bad))?;
    let mut out = Problems::default();
    for name in &sheets {
        if let Err(error) = call.regions.sheet_of(call.book, &SheetRef::Name(name.clone())) {
            let written = quote_sheet(name).unwrap_or_else(|_| name.clone());
            let nearest: Vec<Value> = error
                .valid_options
                .iter()
                .take(NEAREST)
                .map(|o| Value::from(o.as_str()))
                .collect();
            out.add_at(
                (-1, (0, 0)),
                "missing_sheet",
                &format_range(&written, None, Span::Sheet),
                (None, None),
                vec![("nearest", Value::Array(nearest))],
            );
        }
    }
    let mut checked = Vec::new();
    for (index, spec) in tables.iter().enumerate() {
        if let Some(region) = region(call, spec, index, &mut out)? {
            checked.push(check_table(call, &region, spec, index, &mut out)?);
        }
    }
    Ok(out.done(checked))
}

/// The table or region `spec` names, or `None` with its `missing_table` problem.
fn region<'c>(
    call: &BookCall<'c>,
    spec: &TableSpec,
    index: usize,
    out: &mut Problems,
) -> Result<Option<Cow<'c, Region>>, ToolError> {
    let label = spec.label();
    let found = match &spec.place {
        Place::Table(address) => call.regions.find(call.book, address, call.sources, call.settings),
        Place::Region {
            range,
            name,
            header_rows,
            headers,
        } => call
            .regions
            .region_of_spec(
                call.book,
                call.sources,
                call.settings,
                RegionSpec {
                    name,
                    range,
                    header_rows: *header_rows,
                    headers: headers.as_deref(),
                },
            )
            .map(Cow::Owned),
    };
    let error = match found {
        Ok(region) => return Ok(Some(region)),
        Err(error) => error,
    };
    let table = i64::try_from(index).unwrap_or(i64::MAX);
    let details = match &error.kind {
        SourceErrorKind::NotFound { what } => {
            let sheet = matches!(*what, "sheet" | "sheet id");
            let nearest: Vec<Value> = if sheet {
                Vec::new()
            } else {
                error
                    .valid_options
                    .iter()
                    .take(NEAREST)
                    .map(|o| Value::from(o.as_str()))
                    .collect()
            };
            let reason = if sheet { "sheet_not_found" } else { "not_found" };
            vec![("reason", Value::from(reason)), ("nearest", Value::Array(nearest))]
        }
        SourceErrorKind::Region(code) => {
            if matches!(*code, "bad_name" | "name_taken" | "bad_headers" | "headers_required") {
                let options = error.valid_options.iter().map(|o| Value::from(o.as_str())).collect();
                return Err(bad_schema(call, BadSchema::new(&spec.path, &error.message, options)));
            }
            let reason = if *code == "no_header" && matches!(spec.place, Place::Region { .. }) {
                "no_cells"
            } else {
                code
            };
            vec![("reason", Value::from(reason))]
        }
        _ => return Err(read_error(call, error)),
    };
    out.add_at((table, (0, 0)), "missing_table", &label, (Some(&label), None), details);
    Ok(None)
}

/// `region` checked as `spec` says, its problems added to `out` (0.1's `_check`).
fn check_table(
    call: &BookCall<'_>,
    region: &Region,
    spec: &TableSpec,
    index: usize,
    out: &mut Problems,
) -> Result<CheckedTable, ToolError> {
    let label = spec.label();
    let table = i64::try_from(index).unwrap_or(i64::MAX);
    let mut folded: HashMap<String, usize> = HashMap::new();
    for (i, column) in region.columns.iter().enumerate() {
        folded.insert(casefold(column), i);
    }
    for (i, header) in region.headers.iter().enumerate() {
        folded.entry(casefold(header)).or_insert(i);
    }
    let column_name = |offset: usize| region.columns.get(offset).cloned().unwrap_or_default();
    let names: Vec<&str> = region.columns.iter().map(String::as_str).collect();
    let missing = |out: &mut Problems, name: &str| {
        let nearest: Vec<Value> = nearest(name, &names)
            .into_iter()
            .take(NEAREST)
            .map(Value::from)
            .collect();
        out.add_at(
            (table, (0, 0)),
            "missing_column",
            &label,
            (Some(&label), Some(name)),
            vec![("nearest", Value::Array(nearest))],
        );
    };
    let mut key_offsets = Vec::new();
    for name in &spec.key {
        match folded.get(&casefold(name)) {
            Some(offset) => key_offsets.push(*offset),
            None => missing(out, name),
        }
    }
    let key_names: Vec<String> = key_offsets.iter().map(|o| casefold(&column_name(*o))).collect();
    let date1904 = call.book.date1904();
    let mut checks: Vec<Check> = Vec::new();
    for column in &spec.columns {
        let folded_name = casefold(&column.name);
        let Some(offset) = folded.get(&folded_name).copied() else {
            if !spec.key.iter().any(|k| casefold(k) == folded_name) {
                missing(out, &column.name);
            }
            continue;
        };
        let name = column_name(offset);
        let mut list = None;
        if column.validation_list {
            match allowed_values(call, region, offset)? {
                Ok(values) => list = Some(values),
                Err(reason) => out.add_at(
                    (table, (0, offset)),
                    "no_validation_list",
                    &label,
                    (Some(&label), Some(&name)),
                    vec![("reason", Value::from(reason))],
                ),
            }
        }
        let required = column.required || key_names.contains(&casefold(&name));
        checks.push(Check::new(column.clone(), (name, offset), required, list, date1904));
    }
    for offset in &key_offsets {
        if !checks.iter().any(|c| c.offset == *offset) {
            let name = column_name(*offset);
            let spec = ColumnSpec::key(&name, &spec.path);
            checks.push(Check::new(spec, (name, *offset), true, None, date1904));
        }
    }
    let rows = region.rows();
    if let (Some(data), false) = (region.data(), checks.is_empty()) {
        pass(call, region, data, (&mut checks, &key_offsets), (index, &label), out)?;
    }
    Ok(CheckedTable {
        table: label,
        range: region.whereabouts(),
        rows,
        columns: checks.len(),
    })
}

/// One pass over the checked columns' data rows: each cell checked, the formula caches
/// counted, each row's key looked up among the rows before it.
fn pass(
    call: &BookCall<'_>,
    region: &Region,
    data: ooxml_sheets::Area,
    (checks, key_offsets): (&mut [Check], &[usize]),
    (index, label): (usize, &str),
    out: &mut Problems,
) -> Result<(), ToolError> {
    let cells = read_region(call.book, region, (call.settings, call.sources)).map_err(|e| read_error(call, e))?;
    let left = checks.iter().map(|c| c.offset).min().unwrap_or(0);
    let right = checks.iter().map(|c| c.offset).max().unwrap_or(0);
    let window = pass_window(&cells, data, (left, right));
    let key_column = key_offsets
        .first()
        .map(|o| region.columns.get(*o).cloned().unwrap_or_default());
    let key_names: Option<Value> = (key_offsets.len() > 1).then(|| {
        key_offsets
            .iter()
            .map(|o| Value::from(region.columns.get(*o).cloned().unwrap_or_default()))
            .collect()
    });
    let mut keys: HashMap<Vec<check::Identity>, String> = HashMap::new();
    for position in 1..=region.rows() {
        let mut values = Vec::with_capacity(checks.len());
        for check in checks.iter_mut() {
            let value = pass_value(call, &cells, (position, check.offset), &window);
            if let Some(status) = value.json.get("cache").and_then(Value::as_str) {
                let external = value.json.get("external").and_then(Value::as_bool) == Some(true);
                out.count_cache(status, external);
            }
            let found = check
                .run(&value)
                .map_err(|why| pattern_gave_up(call, &check.spec.path, &why.why))?;
            let at = at_of(&value);
            for (code, details) in found {
                out.add_cell((index, check.offset), code, &at, (label, &check.name), details);
            }
            values.push((check.offset, value));
        }
        let Some(key_column) = &key_column else { continue };
        let parts: Vec<&super::page::ReadValue> = key_offsets
            .iter()
            .filter_map(|o| values.iter().find(|(offset, _)| offset == o).map(|(_, v)| v))
            .collect();
        let blank = |v: &&super::page::ReadValue| v.json.get("t").and_then(Value::as_str) == Some("blank");
        if parts.iter().any(blank) {
            continue;
        }
        let identity: Vec<check::Identity> = parts
            .iter()
            .map(|v| {
                let seen = super::query::Seen::of(&v.json);
                check::Identity::of(seen.t, seen.v)
            })
            .collect();
        let Some(lead) = parts.first() else { continue };
        let lead_at = at_of(lead);
        match keys.get(&identity) {
            None => {
                keys.insert(identity, lead_at.a.to_owned());
            }
            Some(first) => {
                let mut details = vec![("first", Value::from(first.as_str()))];
                if let Some(names) = &key_names {
                    details.push(("key", names.clone()));
                }
                out.add_cell(
                    (index, key_offsets.first().copied().unwrap_or(0)),
                    "duplicate_key",
                    &lead_at,
                    (label, key_column),
                    details,
                );
            }
        }
    }
    Ok(())
}

/// The cell a value was read from, as a problem names it.
fn at_of(value: &super::page::ReadValue) -> At<'_> {
    At {
        a: value.json.get("a").and_then(Value::as_str).unwrap_or_default(),
        sheet: &value.place.0,
        row: value.place.1.row,
        column: value.place.1.column,
    }
}

/// A pattern whose search gave up on a cell: refused, never answered in part.
fn pattern_gave_up(call: &BookCall<'_>, path: &str, why: &str) -> ToolError {
    bad_schema(
        call,
        BadSchema::new(
            &format!("{path}.pattern"),
            &format!("is not matched here as Python matches it ({why}); give a simpler pattern"),
            Vec::new(),
        ),
    )
}

/// The values of the data-validation lists over the column at `offset` (each list covering
/// any of its cells), or why there are none (0.1's `_allowed_values`).
fn allowed_values(
    call: &BookCall<'_>,
    region: &Region,
    offset: usize,
) -> Result<Result<Vec<Value>, String>, ToolError> {
    if region.data().is_none() {
        return Ok(Err("no_rows".to_owned()));
    }
    let lists = call
        .regions
        .column_lists(call.book, call.sources, call.settings, (region, offset))
        .map_err(|e| read_error(call, e))?;
    if lists.is_empty() {
        return Ok(Err("no_list".to_owned()));
    }
    let mut values: Vec<Value> = Vec::new();
    for found in &lists {
        let Some(found_values) = &found.values else {
            return Ok(Err(found.reason.clone().unwrap_or_else(|| "formula".to_owned())));
        };
        if found.cut {
            return Ok(Err(format!("over_{}_values", ooxml_sheets::source::ALLOWED_CAP)));
        }
        for value in found_values {
            let value = super::page::data(value);
            if !values.iter().any(|v| python_equal(v, &value)) {
                values.push(value);
            }
        }
    }
    Ok(Ok(values))
}

/// Two values equal as Python's `==` compares them (a number and a truth too: `1 == True`).
fn python_equal(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    };
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}
