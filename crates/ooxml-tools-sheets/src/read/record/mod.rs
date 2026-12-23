//! Owns: `xlsx_record_values`'s handler (xlsx-agent 0.1.43's `tools/record.py`): values the
//! caller judged from a column's text, one per row by key, kept as dataset `d:<id>` traced
//! to the cells judged ([`engine`]); `xlsx_read`, `xlsx_trace`, `xlsx_derive` and a deck's
//! or document's `from` take it as they take a derive's dataset, and it goes stale when the
//! workbook changes.
//!
//! Recording an id again replaces the dataset (`replaced`, with a warning); with `add` the
//! call's values are added to it (`added`); `add` to an id there is not yet records it, with
//! a warning.
//!
//! The reply (rule 4): `recorded`, `counts` per value (at most [`LISTED`], the rest counted
//! in `counts_more`), `not_recorded` -- the rows with text in the source column and no
//! value: `count`, the first [`LISTED`] `keys` and `read`, the `xlsx_read` call that gives
//! their key and text, or `query`, an `xlsx_query` call, where another row holds one of
//! those keys too -- `no_key`, `shared_keys` and `refused` (at most [`LISTED`]). The values
//! themselves are not echoed: `xlsx_read` of `d:<id>` reads them.
//!
//! A refusal carries its way out (rule 2): the rows whose key is loosely equal, else the
//! call made again without what was refused.
//!
//! Must not: change the workbook; name a value in a summary or a message.

mod engine;
#[cfg(test)]
mod tests;

pub(crate) use engine::RecordedDetail;

use super::calculate::{self, served};
use super::found::table_value;
use super::query::PLAIN;
use super::{address_error, read_error};
use crate::args::{RecordValuesType, XlsxRecordValues};
use crate::call::{Asked, BookCall};
use engine::{check_column, earlier_rows, record_values, shared_way, Item, RecordError, Table, NOTE};
use ooxml_base::pystr::casefold;
use ooxml_base::Cancel;
use ooxml_sheets::address::{parse_address, Address, Column, Row, Selection, TableAddress};
use ooxml_sheets::source::{read_cached, read_table, SourceError, TableCells, Uncalculated};
use ooxml_tools::datasets::{DefinedFrom, Definition, DATASET_PREFIX};
use ooxml_tools::{Done, Refusal, ToolError, TryCall, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// The most keys `not_recorded` lists, and values `counts` gives; the rest are counted.
const LISTED: usize = 50;

/// `xlsx_record_values`'s handler (see the module's notes).
///
/// # Errors
/// A table, key or source column there is not; a call refused ([`RecordError`], every
/// problem at once).
pub(crate) fn xlsx_record_values(
    args: &XlsxRecordValues,
    call: &BookCall<'_>,
    _: &dyn Cancel,
) -> Result<Done, ToolError> {
    let asked = call.asked();
    let access = call.datasets.ok_or_else(|| super::no_datasets(call.tool))?;
    let address = format!("{DATASET_PREFIX}{}", args.id);
    let known = access.dataset(&address, Some("id")).ok();
    let add = args.add.unwrap_or(false);
    let number = args.type_ == Some(RecordValuesType::Number);
    let mut warnings: Vec<String> = Vec::new();
    if add && known.is_none() {
        warnings.push(format!("add: there is no {address} yet; recorded as a new dataset"));
    }
    let refused = |e: RecordError| record_error(asked, call, e);
    let target = match parse_address(&args.table).map_err(address_error)? {
        Address::Table(table) => table,
        _ => {
            return Err(refused(engine_error(
                "bad_table",
                "table names a table or region (t:Shelf)",
                "table",
            )))
        }
    };
    let whole = target.whole();
    let mut notes: Vec<String> = Vec::new();
    if whole != target {
        notes.push(format!(
            "table: {target} read as the whole table {whole}; key and source name its columns"
        ));
    }
    let mut cells = read_table(call.tables(), &whole, None).map_err(|e| read_error(call, e))?;
    let columns = [&args.key, &args.source].map(|name| cells.region.column_index(name).ok());
    served(call, &mut cells, columns.into_iter().flatten())?;
    let region = cells.region.as_ref();
    let name_of = |name: &str| -> Result<String, ToolError> {
        let offset = region.column_index(name).map_err(|e| read_error(call, e))?;
        Ok(region.columns.get(offset).cloned().unwrap_or_default())
    };
    let key_name = name_of(&args.key)?;
    let source_name = name_of(&args.source)?;
    check_column(&args.column, &key_name).map_err(refused)?;
    let made = RecordedDetail {
        table: region.whole_text(),
        key: key_name.clone(),
        source: source_name.clone(),
        column: args.column.clone(),
        type_: if number { "number" } else { "text" },
    };
    let earlier = match (&known, add) {
        (Some(named), true) => Some(earlier_rows(&named.dataset, &made).map_err(refused)?),
        _ => None,
    };
    let table = table_of(call, (&whole, &cells), key_name.clone(), source_name.clone())?;
    let items = items(asked);
    let recorded = record_values(&table, (&args.column, number), &items, earlier.clone(), notes).map_err(refused)?;
    let dataset = recorded
        .dataset(made)
        .map_err(|e| ToolError::internal(e.0, "tools-sheets record"))?;
    let definition = Definition {
        id: args.id.clone(),
        dataset: Arc::new(dataset),
        from: DefinedFrom::Call,
        origin: Some(region.whole_text()),
        also: Vec::new(),
    };
    let name = access.define(definition, "id")?;
    let said = Said {
        doc: call.doc,
        address: &address,
        region,
        key: &key_name,
        source: &source_name,
        column: &args.column,
        uncalculated: cells.uncalculated(),
        chars: call.limits.result_chars,
    };
    let state = match (earlier.is_some(), known.is_some()) {
        (true, _) => Kept::Added,
        (false, true) => Kept::Replaced,
        (false, false) => Kept::New,
    };
    Ok(reply(&said, &name, &recorded, state, warnings))
}

/// What the engine reads of the table `cells` hold (`whole` its address): each row's key
/// in the key column, and the key and source columns as a source reads them.
///
/// # Errors
/// The workbook's parts unreadable.
fn table_of<'c>(
    call: &BookCall<'_>,
    (whole, cells): (&TableAddress, &'c TableCells<'c>),
    key_name: String,
    source_name: String,
) -> Result<Table<'c>, ToolError> {
    let keys = cells.row_keys(Some(&key_name)).map_err(|e| read_error(call, e))?.keys;
    let column_rows = |name: &str| -> Result<_, ToolError> {
        let selection = Selection::new(None, Some(Column::Name(name.to_owned())))
            .and_then(|s| TableAddress::new(whole.base().clone(), s))
            .map_err(|e| ToolError::internal(e.0, "tools-sheets record"))?;
        read_cached(call.tables(), &selection, None).map_err(|e: SourceError| read_error(call, e))
    };
    let cache = cache_of(call, cells, [&key_name, &source_name])?;
    Ok(Table {
        cache,
        region: cells.region.as_ref(),
        key_rows: column_rows(&key_name)?,
        source_rows: column_rows(&source_name)?,
        key_name,
        source_name,
        keys,
    })
}

/// The formula cells of `columns` by cache status, as a read gives each (0.1's `_cache` of
/// the key and source columns' datasets: a saved value Excel recalculates on open, because
/// another application saved it last, `cached_unverified`), and those referring to another
/// workbook (`external`), in the order first met.
///
/// # Errors
/// A cell that cannot be read.
fn cache_of(
    call: &BookCall<'_>,
    cells: &TableCells<'_>,
    columns: [&str; 2],
) -> Result<Vec<(&'static str, i64)>, ToolError> {
    let mut out: Vec<(&'static str, i64)> = Vec::new();
    let mut add = |status: &'static str| match out.iter_mut().find(|(s, _)| *s == status) {
        Some((_, n)) => *n += 1,
        None => out.push((status, 1)),
    };
    for name in columns {
        let offset = cells.region.column_index(name).map_err(|e| read_error(call, e))?;
        for position in 1..=cells.region.rows() {
            let value = table_value(cells, position, offset, PLAIN, call)?;
            let Some(status) = value.json.get("cache").and_then(Value::as_str) else {
                continue;
            };
            add(match status {
                "cached_unverified" => "cached_unverified",
                "calculated" => "calculated",
                "invalidated" => "invalidated",
                _ => "absent",
            });
            if value.json.get("external").and_then(Value::as_bool) == Some(true) {
                add("external");
            }
        }
    }
    Ok(out)
}

/// What a reply names: the call's workbook, the dataset's address, the table and its
/// columns.
struct Said<'a> {
    doc: &'a str,
    address: &'a str,
    region: &'a ooxml_sheets::source::Region,
    key: &'a str,
    source: &'a str,
    column: &'a str,
    /// Why key and source cells are not calculated, and the most characters of the reply.
    uncalculated: &'a Uncalculated,
    chars: usize,
}

/// Whether the dataset was new, replaced one, or was added to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kept {
    New,
    Replaced,
    Added,
}

/// The reply (see the module's notes).
fn reply(said: &Said<'_>, name: &str, recorded: &engine::Recorded, state: Kept, mut warnings: Vec<String>) -> Done {
    warnings.extend(recorded.notes.iter().cloned());
    let from = said.region.whole_text();
    let mut data = Map::new();
    data.insert("dataset".into(), Value::from(name));
    data.insert("from".into(), Value::from(from.as_str()));
    data.insert("columns".into(), json!([said.key, said.column, NOTE]));
    data.insert("recorded".into(), Value::from(recorded.recorded()));
    if state == Kept::Added {
        data.insert("added".into(), Value::from(recorded.added));
    } else if state == Kept::Replaced {
        data.insert("replaced".into(), Value::Bool(true));
        warnings.push(format!(
            "{name} replaced: it holds this call's values only (add: true adds to it)"
        ));
    }
    let counts: Map<String, Value> = recorded
        .counts
        .iter()
        .take(LISTED)
        .map(|(k, n)| (k.clone(), Value::from(*n)))
        .collect();
    data.insert("counts".into(), Value::Object(counts));
    if recorded.counts.len() > LISTED {
        data.insert("counts_more".into(), Value::from(recorded.counts.len() - LISTED));
    }
    let missing = &recorded.not_recorded;
    if !missing.is_empty() {
        data.insert(
            "not_recorded".into(),
            not_recorded(said.doc, said.region, recorded, (said.key, said.source)),
        );
    }
    if !recorded.no_key.is_empty() {
        data.insert("no_key".into(), listed(&recorded.no_key));
    }
    if !recorded.shared.is_empty() {
        data.insert("shared_keys".into(), listed(&recorded.shared));
    }
    let refused_items = &recorded.refused;
    if !refused_items.is_empty() {
        refused(&mut data, &mut warnings, refused_items, said.source);
    }
    calculate::said(&mut data, said.uncalculated, said.chars);
    data.insert("read".into(), json!({"target": said.address, "sources": true}));
    let mut summary = format!("Recorded {} value(s) as {name} from {from}", recorded.recorded());
    if !refused_items.is_empty() {
        summary.push_str(&format!("; {} value(s) refused (refused)", refused_items.len()));
    }
    if !missing.is_empty() {
        summary.push_str(&format!(
            "; {} row(s) with text in {} not recorded",
            missing.len(),
            said.source
        ));
    }
    let mut done = Done::new(summary);
    done.datasets = vec![name.to_owned()];
    done.data = Some(Value::Object(data).into());
    done.total = Some(u64::try_from(recorded.recorded()).unwrap_or(u64::MAX));
    done.warnings = warnings;
    done
}

/// The values refused while the rest were recorded (a shared key): listed, at most
/// [`LISTED`], and said in a warning with the way out.
fn refused(data: &mut Map<String, Value>, warnings: &mut Vec<String>, items: &[Map<String, Value>], source: &str) {
    data.insert(
        "refused".into(),
        items.iter().take(LISTED).cloned().map(Value::Object).collect(),
    );
    if items.len() > LISTED {
        data.insert("refused_more".into(), Value::from(items.len() - LISTED));
    }
    let places: Vec<String> = items
        .iter()
        .take(LISTED)
        .map(|p| format!("values[{}]", p.get("item").and_then(Value::as_u64).unwrap_or(0)))
        .collect();
    let more = if items.len() > LISTED {
        format!(" and {} more", items.len() - LISTED)
    } else {
        String::new()
    };
    warnings.push(format!(
        "{} value(s) not recorded, each key held by two or more rows with text to judge: {}{more}; the rest are recorded. {}",
        items.len(),
        places.join(", "),
        shared_way("each refused item's", source)
    ));
}

/// The items of `values` as given (the host keeps a number a number).
fn items(asked: Asked<'_>) -> Vec<Item<'_>> {
    asked
        .arguments
        .get("values")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|v| Item {
                    key: v.get("key"),
                    value: v.get("value"),
                    note: v.get("note"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A count and the first [`LISTED`] places.
fn listed(rows: &[String]) -> Value {
    json!({"count": rows.len(), "rows": rows.iter().take(LISTED).collect::<Vec<_>>()})
}

/// The rows with text and no value: how many, their first keys, and the call that reads
/// them -- an `xlsx_read` by key, or an `xlsx_query` where another row holds one of those
/// keys too.
fn not_recorded(
    doc: &str,
    region: &ooxml_sheets::source::Region,
    recorded: &engine::Recorded,
    (key, source): (&str, &str),
) -> Value {
    let missing = &recorded.not_recorded;
    let keys: Vec<String> = missing.iter().take(LISTED).map(|(k, _)| k.clone()).collect();
    let mut out = Map::new();
    out.insert("count".into(), Value::from(missing.len()));
    out.insert("keys".into(), json!(keys));
    let columns = json!([key, source]);
    let whole = region.whole_text();
    if keys.iter().any(|k| recorded.repeated.contains(k)) {
        let mut once: Vec<&String> = Vec::new();
        for k in &keys {
            if !once.contains(&k) {
                once.push(k);
            }
        }
        out.insert(
            "query".into(),
            json!({"doc": doc, "table": whole, "columns": columns,
                   "where": [{"column": key, "op": "in", "values": once},
                             {"column": source, "op": "not_blank"}]}),
        );
    } else {
        let row = match keys.as_slice() {
            [one] => Row::Key(one.clone()),
            _ => Row::Keys(keys.clone()),
        };
        out.insert(
            "read".into(),
            json!({"doc": doc, "target": region.at(Some(row), None), "key": key, "columns": columns}),
        );
    }
    Value::Object(out)
}

fn engine_error(code: &'static str, message: &str, field: &'static str) -> RecordError {
    RecordError {
        code,
        message: message.to_owned(),
        field,
        problems: Vec::new(),
        valid_options: Vec::new(),
    }
}

/// A refusal as a tool error (0.1's `CODES`): its code, message, field and rows to read;
/// `details` its kind and every problem. Where 0.1 offered no rows, the way out is the call
/// that would be taken: the values refused left out (a key loosely equal to one row's sent
/// as that row holds it), `add` left out, another column name; else reading the table.
fn record_error(asked: Asked<'_>, call: &BookCall<'_>, error: RecordError) -> ToolError {
    let code = match error.code {
        "unknown_key" => Refusal::NotFound,
        "key_shared" | "empty_source" | "already_recorded" | "add_mismatch" | "add_stale" => Refusal::Refused,
        _ => Refusal::InvalidArguments,
    };
    let way_out = WayOut::names(error.valid_options.iter().cloned()).unwrap_or_else(|| {
        if error.field == "table" {
            super::describe(call)
        } else {
            WayOut::call(retry(asked, call, &error))
        }
    });
    ToolError::refusal(code, error.message, way_out)
        .at(error.field)
        .with_detail("code", Value::from(error.code))
        .with_detail("problems", error.problems.into_iter().map(Value::Object).collect())
}

/// The call that would be taken after `error` (see [`record_error`]).
fn retry(asked: Asked<'_>, call: &BookCall<'_>, error: &RecordError) -> TryCall {
    let again = |arguments: Map<String, Value>| TryCall {
        tool: asked.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    };
    let mut arguments = asked.arguments.clone();
    match error.field {
        "add" => {
            arguments.remove("add");
            return again(arguments);
        }
        "column" => {
            let key = asked.arguments.get("key").and_then(Value::as_str).unwrap_or_default();
            let name = if casefold(key) == "value" { "judged" } else { "value" };
            arguments.insert("column".into(), Value::from(name));
            return again(arguments);
        }
        _ => {}
    }
    let mut kept: Vec<Value> = Vec::new();
    if error.field == "values" {
        let given = asked
            .arguments
            .get("values")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (n, item) in given.into_iter().enumerate() {
            let problem = error
                .problems
                .iter()
                .find(|p| p.get("item").and_then(Value::as_u64) == u64::try_from(n).ok());
            match problem {
                None => kept.push(item),
                Some(p) => {
                    let like = p.get("like").and_then(Value::as_array);
                    if let (Some([one]), Value::Object(mut item)) = (like.map(Vec::as_slice), item) {
                        if let Some(key) = one.get("key") {
                            item.insert("key".into(), key.clone());
                            kept.push(Value::Object(item));
                        }
                    }
                }
            }
        }
    }
    if kept.is_empty() {
        let table = asked.arguments.get("table").cloned().unwrap_or(Value::Null);
        let mut read = Map::new();
        read.insert("doc".into(), Value::from(call.doc));
        read.insert("target".into(), table);
        for field in ["key", "source"] {
            if let Some(name) = asked.arguments.get(field) {
                read.entry("columns").or_insert_with(|| Value::Array(Vec::new()));
                if let Some(Value::Array(columns)) = read.get_mut("columns") {
                    columns.push(name.clone());
                }
            }
        }
        return TryCall {
            tool: "xlsx_read".to_owned(),
            arguments: read,
            fill: Vec::new(),
        };
    }
    arguments.insert("values".into(), Value::Array(kept));
    again(arguments)
}
