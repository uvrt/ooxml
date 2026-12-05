//! Owns: a schema checked before anything is read (xlsx-agent 0.1.43's `schema.parse_schema`,
//! `_table`, `_column`): the sheets, the tables (a `t:` address, or a region spec beside it)
//! and their key and columns, each column's checks with its bounds, step, allowed values and
//! pattern read as the column's type reads them; a schema that is not one refused
//! ([`BadSchema`]) saying where, why and what is valid there -- never a value it was given.
//!
//! Must not: read the workbook.

use super::super::query::filter::{operand, ordered, Key};
use crate::args::{ValidateDataCase, ValidateDataColumns, ValidateDataSchema, ValidateDataTables, ValidateDataType};
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::{parse_address, Address, RangeAddress, TableAddress};
use ooxml_sheets::exact::Ratio;
use ooxml_tools::pyre::PyFullMatch;
use serde_json::Value;
use std::collections::HashSet;

/// The types `min` and `max` are for.
const ORDERED_TYPES: [&str; 5] = ["number", "percent", "date", "time", "datetime"];
/// The types `step` is for.
const STEP_TYPES: [&str; 2] = ["number", "percent"];
/// What a column takes.
const COLUMN_KEYS: [&str; 11] = [
    "name",
    "type",
    "required",
    "unique",
    "min",
    "max",
    "step",
    "enum",
    "case",
    "validation_list",
    "pattern",
];
const MAX_SHEETS: usize = 255;
const MAX_TABLES: usize = 50;
const MAX_COLUMNS: usize = 500;
const MAX_KEY: usize = 8;
/// The most values an `enum` takes (a filter's `in`).
const MAX_ENUM: usize = 1000;
const MAX_PATTERN: usize = 1000;
const MAX_HEADERS: usize = 16384;

/// A schema refused (0.1's `SchemaError`, code `bad_schema`): where in it, why, and what is
/// valid there instead.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct BadSchema {
    pub(super) path: String,
    pub(super) message: String,
    pub(super) options: Vec<Value>,
}

impl BadSchema {
    pub(super) fn new(path: &str, why: &str, options: Vec<Value>) -> BadSchema {
        let message = if path.is_empty() {
            format!("schema: {why}")
        } else {
            format!("schema {path}: {why}")
        };
        BadSchema {
            path: path.to_owned(),
            message,
            options,
        }
    }
}

fn fail(path: &str, why: &str) -> BadSchema {
    BadSchema::new(path, why, Vec::new())
}

fn options(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| Value::from(*n)).collect()
}

/// One column's checks.
#[derive(Debug, Clone, Default)]
pub(super) struct ColumnSpec {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) column_type: Option<&'static str>,
    pub(super) required: bool,
    pub(super) unique: bool,
    pub(super) low: Option<Key>,
    pub(super) high: Option<Key>,
    /// `min` and `max` as given, in that order.
    pub(super) shown: Vec<(&'static str, String)>,
    pub(super) step: Option<(Ratio, f64)>,
    /// `min` as a decimal (0 without one), and as a number.
    pub(super) base: (Ratio, f64),
    pub(super) allowed: Option<Vec<String>>,
    pub(super) ignore_case: bool,
    pub(super) validation_list: bool,
    pub(super) pattern: Option<PyFullMatch>,
}

impl ColumnSpec {
    /// A key column not otherwise checked: never blank.
    pub(super) fn key(name: &str, path: &str) -> ColumnSpec {
        ColumnSpec {
            name: name.to_owned(),
            path: path.to_owned(),
            required: true,
            ..ColumnSpec::default()
        }
    }
}

/// Where a table to check is: a `t:` address, or a region declared for the check.
#[derive(Debug, Clone)]
pub(super) enum Place {
    Table(TableAddress),
    Region {
        range: RangeAddress,
        name: String,
        header_rows: u32,
        headers: Option<Vec<String>>,
    },
}

/// One table's checks.
#[derive(Debug, Clone)]
pub(super) struct TableSpec {
    pub(super) path: String,
    pub(super) place: Place,
    pub(super) key: Vec<String>,
    pub(super) columns: Vec<ColumnSpec>,
}

impl TableSpec {
    /// What its problems name it by: its address, or `t:` and the region's name.
    pub(super) fn label(&self) -> String {
        match &self.place {
            Place::Table(address) => address.to_string(),
            Place::Region { name, .. } => format!("t:{name}"),
        }
    }
}

/// The schema checked: the sheets that must be there, the tables to check.
pub(super) fn parse(schema: &ValidateDataSchema, date1904: bool) -> Result<(Vec<String>, Vec<TableSpec>), BadSchema> {
    let sheets = match &schema.sheets {
        Some(sheets) => names(sheets, "sheets", MAX_SHEETS, "sheet names")?,
        None => Vec::new(),
    };
    let mut tables = Vec::new();
    if let Some(items) = &schema.tables {
        if items.len() > MAX_TABLES {
            return Err(fail("tables", &format!("is a list of at most {MAX_TABLES} tables")));
        }
        for (i, item) in items.iter().enumerate() {
            tables.push(table(item, &format!("tables[{i}]"), date1904)?);
        }
    }
    if sheets.is_empty() && tables.is_empty() {
        return Err(BadSchema::new(
            "",
            "names some sheets or tables to check",
            options(&["sheets", "tables"]),
        ));
    }
    Ok((sheets, tables))
}

/// A non-empty list of at most `most` non-empty names.
fn names(raw: &[String], path: &str, most: usize, what: &str) -> Result<Vec<String>, BadSchema> {
    if raw.is_empty() || raw.len() > most {
        return Err(fail(path, &format!("is a list of 1 to {most} {what}")));
    }
    if let Some(index) = raw.iter().position(String::is_empty) {
        return Err(fail(
            &format!("{path}[{index}]"),
            &format!("is a non-empty string, one of the {what}"),
        ));
    }
    Ok(raw.to_vec())
}

/// Where the table is: a `t:` address, or a region spec beside it, one of them.
fn place(item: &ValidateDataTables, path: &str) -> Result<Place, BadSchema> {
    Ok(match (&item.table, &item.range) {
        (Some(address), None) => {
            for (spec, given) in [
                ("name", item.name.is_some()),
                ("header_rows", item.header_rows.is_some()),
                ("headers", item.headers.is_some()),
            ] {
                if given {
                    return Err(BadSchema::new(
                        &format!("{path}.{spec}"),
                        "is for a declared region (with range), not with table",
                        options(&["range"]),
                    ));
                }
            }
            Place::Table(table_address(address, &format!("{path}.table"))?)
        }
        (None, Some(range)) => {
            let range = range_address(range, &format!("{path}.range"))?;
            let name = item.name.clone().filter(|n| !n.is_empty()).ok_or_else(|| {
                BadSchema::new(
                    &format!("{path}.name"),
                    "names the declared region (Returns): a region spec needs one",
                    options(&["Returns"]),
                )
            })?;
            let header_rows = match item.header_rows {
                None => 1,
                Some(n) => {
                    u32::try_from(n).map_err(|_| fail(&format!("{path}.header_rows"), "is a whole number from 0"))?
                }
            };
            let headers = match &item.headers {
                Some(headers) => Some(names(headers, &format!("{path}.headers"), MAX_HEADERS, "header names")?),
                None => None,
            };
            Place::Region {
                range,
                name,
                header_rows,
                headers,
            }
        }
        _ => {
            return Err(BadSchema::new(
                path,
                "names a table (t:Products) or declares a region (range, name, header_rows, headers), one of them",
                options(&["table", "range"]),
            ))
        }
    })
}

fn table(item: &ValidateDataTables, path: &str, date1904: bool) -> Result<TableSpec, BadSchema> {
    let place = place(item, path)?;
    let key = match &item.key {
        Some(key) => names(key, &format!("{path}.key"), MAX_KEY, "key columns")?,
        None => Vec::new(),
    };
    if key.iter().map(|k| casefold(k)).collect::<HashSet<_>>().len() != key.len() {
        return Err(fail(&format!("{path}.key"), "names each key column once"));
    }
    let mut columns = Vec::new();
    if let Some(items) = &item.columns {
        if items.len() > MAX_COLUMNS {
            return Err(fail(
                &format!("{path}.columns"),
                &format!("is a list of at most {MAX_COLUMNS} columns"),
            ));
        }
        for (i, raw) in items.iter().enumerate() {
            columns.push(column(raw, &format!("{path}.columns[{i}]"), date1904)?);
        }
        let folded: HashSet<String> = columns.iter().map(|c| casefold(&c.name)).collect();
        if folded.len() != columns.len() {
            return Err(fail(&format!("{path}.columns"), "names each column once, case aside"));
        }
    }
    if key.is_empty() && columns.is_empty() {
        return Err(BadSchema::new(
            path,
            "has a key or columns to check",
            options(&["key", "columns"]),
        ));
    }
    Ok(TableSpec {
        path: path.to_owned(),
        place,
        key,
        columns,
    })
}

fn table_address(raw: &str, path: &str) -> Result<TableAddress, BadSchema> {
    match parse_address(raw) {
        Err(error) => Err(fail(path, &format!("is not an address ({})", error.message))),
        Ok(Address::Table(address)) if address.selection().is_whole() => Ok(address),
        Ok(_) => Err(BadSchema::new(
            path,
            "is a table or region address, as t:Products or t:Stock!A1",
            options(&["t:Products"]),
        )),
    }
}

fn range_address(raw: &str, path: &str) -> Result<RangeAddress, BadSchema> {
    match parse_address(raw) {
        Err(error) => Err(fail(path, &format!("is not an address ({})", error.message))),
        Ok(Address::Range(range)) => Ok(range),
        Ok(_) => Err(BadSchema::new(
            path,
            "is a range, as Returns!A3:F200",
            options(&["Returns!A3:F200"]),
        )),
    }
}

fn type_name(t: ValidateDataType) -> &'static str {
    match t {
        ValidateDataType::Number => "number",
        ValidateDataType::Percent => "percent",
        ValidateDataType::Date => "date",
        ValidateDataType::Time => "time",
        ValidateDataType::Datetime => "datetime",
        ValidateDataType::Text => "text",
        ValidateDataType::Bool => "bool",
        ValidateDataType::Error => "error",
    }
}

fn column(item: &ValidateDataColumns, path: &str, date1904: bool) -> Result<ColumnSpec, BadSchema> {
    if item.name.is_empty() {
        return Err(fail(&format!("{path}.name"), "names the column, as its header does"));
    }
    let t = item.type_.map(type_name);
    let mut spec = ColumnSpec {
        name: item.name.clone(),
        path: path.to_owned(),
        column_type: t,
        required: item.required == Some(true),
        unique: item.unique == Some(true),
        validation_list: item.validation_list == Some(true),
        ..ColumnSpec::default()
    };
    bounds(item, &mut spec, date1904)?;
    if let Some(values) = &item.enum_ {
        if spec.validation_list {
            return Err(BadSchema::new(
                &format!("{path}.enum"),
                "is not with validation_list: one or the other",
                options(&["enum", "validation_list"]),
            ));
        }
        if values.is_empty() || values.len() > MAX_ENUM {
            return Err(fail(
                &format!("{path}.enum"),
                &format!("is a list of 1 to {MAX_ENUM} values"),
            ));
        }
        if let Some(t) = t {
            for (index, raw) in values.iter().enumerate() {
                value(raw, t, date1904, &format!("{path}.enum[{index}]"))?;
            }
        }
        spec.allowed = Some(values.clone());
    }
    if let Some(case) = item.case {
        if spec.allowed.is_none() && !spec.validation_list {
            return Err(fail(&format!("{path}.case"), "is for enum or validation_list"));
        }
        spec.ignore_case = case == ValidateDataCase::Ignore;
    }
    if let Some(pattern) = &item.pattern {
        spec.pattern = Some(pattern_of(pattern, t, path)?);
    }
    let checks = t.is_some()
        || spec.required
        || spec.unique
        || !spec.shown.is_empty()
        || spec.step.is_some()
        || spec.allowed.is_some()
        || spec.validation_list
        || spec.pattern.is_some();
    if !checks {
        return Err(BadSchema::new(
            path,
            "has nothing to check; give type, required, unique, min, max, step, enum, validation_list or pattern",
            options(COLUMN_KEYS.get(1..).unwrap_or_default()),
        ));
    }
    Ok(spec)
}

/// A column's `min`, `max` and `step`, read as its type reads them.
fn bounds(item: &ValidateDataColumns, spec: &mut ColumnSpec, date1904: bool) -> Result<(), BadSchema> {
    let (t, path) = (spec.column_type, spec.path.clone());
    for (bound, given) in [("min", &item.min), ("max", &item.max)] {
        let Some(given) = given else { continue };
        let Some(t) = t.filter(|t| ORDERED_TYPES.contains(t)) else {
            return Err(BadSchema::new(
                &format!("{path}.{bound}"),
                "needs the column's type, one that is ordered",
                options(&ORDERED_TYPES),
            ));
        };
        let key = value(given, t, date1904, &format!("{path}.{bound}"))?;
        if bound == "min" {
            spec.low = Some(key);
        } else {
            spec.high = Some(key);
        }
        spec.shown.push((bound, given.clone()));
    }
    if let (Some(low), Some(high)) = (&spec.low, &spec.high) {
        if ordered(low, high) == Some(std::cmp::Ordering::Greater) {
            return Err(fail(&format!("{path}.max"), "is less than min"));
        }
    }
    if let Some(step) = item.step {
        if !t.is_some_and(|t| STEP_TYPES.contains(&t)) {
            return Err(BadSchema::new(
                &format!("{path}.step"),
                "needs the column's type, a number or percent",
                options(&STEP_TYPES),
            ));
        }
        let exact = Ratio::of_repr(step).ok_or_else(|| fail(&format!("{path}.step"), "is a finite number"))?;
        if step <= 0.0 {
            return Err(fail(&format!("{path}.step"), "is more than 0"));
        }
        spec.step = Some((exact, step));
        if let Some(Key::Number(low)) = spec.low {
            spec.base = (Ratio::of_repr(low).unwrap_or_else(Ratio::zero), low);
        }
    }
    Ok(())
}

/// A bound or allowed value read as the column's type reads it.
fn value(raw: &str, t: &str, date1904: bool, path: &str) -> Result<Key, BadSchema> {
    operand(&Value::from(raw), t, date1904)
        .ok_or_else(|| fail(path, &format!("is not a {t} value, written as a filter's value is")))
}

/// A text column's pattern, compiled as Python compiles it: one Python refuses is refused
/// where Python says; one not matched here as Python matches it, refused as that.
fn pattern_of(pattern: &str, t: Option<&str>, path: &str) -> Result<PyFullMatch, BadSchema> {
    let at = format!("{path}.pattern");
    if t.is_some_and(|t| t != "text") {
        return Err(BadSchema::new(&at, "is for a text column", options(&["text"])));
    }
    if pattern.is_empty() || pattern.chars().count() > MAX_PATTERN {
        return Err(fail(
            &at,
            &format!("is a regular expression of 1 to {MAX_PATTERN} characters"),
        ));
    }
    PyFullMatch::new(pattern).map_err(|why| match why.python_pos {
        // where only: a pattern may hold a cell's text
        Some(at_char) => fail(
            &at,
            &format!("is not a Python regular expression (at character {})", at_char + 1),
        ),
        None => fail(
            &at,
            &format!(
                "is not matched here as Python matches it ({}); give a pattern without that construct",
                why.why
            ),
        ),
    })
}
