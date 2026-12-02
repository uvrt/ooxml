//! Owns: the application's declared tables, checked for their form as xlsx-agent 0.1.43's
//! `parse_declarations` checks them ([`declarations`]): tables of rows or key-value pairs
//! ([`TableSpec`], their fields [`FieldSpec`]), sheets withheld from the model
//! ([`HiddenSheets`]) and terms redacted ([`super::RedactTerms`]).
//!
//! Must not: look into a workbook (E2 declares them on one).

use super::rules::{parse_clean, parse_redact, RuleRefusal, CLEAN_KEYS, REDACT_KEYS};
use super::{chars, int, nearest, strip, Clean, ConfigError, RedactTerms};
use ooxml_base::pystr::{casefold, decimal_value};
use ooxml_sheets::address::is_name;
use ooxml_sheets::column_index;
use serde_json::{Map, Value};

/// What a declared table is.
const TYPES: [&str; 2] = ["rows", "key_value"];
/// The keys a table's declaration takes.
const TABLE_KEYS: [&str; 12] = [
    "name",
    "sheets",
    "type",
    "header_row",
    "first_row",
    "last_row",
    "columns",
    "key",
    "description",
    "fields",
    "optional",
    "capacity",
];
/// The keys a declaration of sheets withheld from the model takes.
const SHEET_KEYS: [&str; 3] = ["sheets", "hidden", "optional"];
/// The keys a header found by its text takes.
const MATCH_KEYS: [&str; 2] = ["match", "rows"];
/// The most texts a header is found by.
const MAX_MATCH: usize = 50;
/// The keys a field takes.
const FIELD_KEYS: [&str; 7] = ["header", "column", "id", "description", "hidden", "clean", "from_field"];
/// The longest description, and the longest column id.
const MAX_DESCRIPTION: usize = 300;
const MAX_ID: usize = 64;
/// A sheet's last row, and its last column.
const MAX_SHEET_ROW: i64 = 1_048_576;
const MAX_SHEET_COLUMN: u32 = 16_384;

/// One declaration, checked for its form.
#[derive(Debug, Clone, PartialEq)]
pub enum Declared {
    /// A table.
    Table(TableSpec),
    /// Sheets withheld from the model.
    Hidden(HiddenSheets),
    /// Terms redacted from every text.
    Redact(RedactTerms),
}

/// What a declared table is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableType {
    /// Rows under a header.
    Rows,
    /// A field column and a value column.
    KeyValue,
}

/// One table's declaration, checked for its form (not yet against a workbook).
#[derive(Debug, Clone, PartialEq)]
pub struct TableSpec {
    /// Where, in the declarations (`tables[0]`).
    pub path: String,
    /// Its name.
    pub name: String,
    /// The sheets it is on: names or globs.
    pub sheets: Vec<String>,
    /// What it is.
    pub kind: TableType,
    /// Its header row (0: none).
    pub header_row: i64,
    /// Its first data row, where given.
    pub first_row: Option<i64>,
    /// Its last data row, where given.
    pub last_row: Option<i64>,
    /// Its first and last columns, from 1, where given.
    pub columns: Option<(u32, u32)>,
    /// Its key column's header or id.
    pub key: Option<String>,
    /// What `describe` says of it.
    pub description: Option<String>,
    /// Its fields.
    pub fields: Vec<FieldSpec>,
    /// Skipped where its sheets are not there.
    pub optional: bool,
    /// The texts its header row is found by (empty: the header is on `header_row`).
    pub header_match: Vec<String>,
    /// The rows the header is looked for in, where given.
    pub header_within: Option<(i64, i64)>,
    /// The most data rows it holds, where given.
    pub capacity: Option<i64>,
}

/// One field of a table, checked for its form.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpec {
    /// Where, in the declarations.
    pub path: String,
    /// Its column's header.
    pub header: Option<String>,
    /// Its column, from 1.
    pub column: Option<u32>,
    /// Its id.
    pub id: Option<String>,
    /// What `describe` says of it.
    pub description: Option<String>,
    /// Withheld from the model.
    pub hidden: bool,
    /// The rules its text is cleaned by.
    pub clean: Option<Clean>,
    /// The field it is derived from (its id or header).
    pub from_field: Option<String>,
}

/// Sheets withheld from the model, checked for their form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenSheets {
    /// Where, in the declarations.
    pub path: String,
    /// The sheets: names or globs.
    pub sheets: Vec<String>,
    /// Skipped where they are not there.
    pub optional: bool,
}

fn refuse<T>(code: &str, path: &str, message: impl AsRef<str>, valid: &[&str]) -> Result<T, ConfigError> {
    Err(refusal(
        code,
        path,
        message.as_ref(),
        valid.iter().map(|v| (*v).to_owned()).collect(),
    ))
}

fn refusal(code: &str, path: &str, message: &str, valid_options: Vec<String>) -> ConfigError {
    ConfigError {
        code: code.to_owned(),
        path: path.to_owned(),
        message: if path.is_empty() {
            format!("declaration: {message}")
        } else {
            format!("declaration {path}: {message}")
        },
        valid_options,
    }
}

/// `value` (a declaration, a list of them, or `{"tables": [...]}`; `null`, `[]` and `{}`:
/// none) read as the declarations, in order.
///
/// # Errors
/// [`ConfigError`] with 0.1's code, path and words for the first thing not in the form.
pub fn declarations(value: &Value) -> Result<Vec<Declared>, ConfigError> {
    if !super::truthy(value) {
        return Ok(Vec::new());
    }
    let one;
    let items = match value {
        Value::Object(map) if map.contains_key("tables") => {
            let mut extra: Vec<&String> = map.keys().filter(|k| *k != "tables").collect();
            extra.sort();
            if let Some(first) = extra.first() {
                return refuse(
                    "bad_declaration",
                    first,
                    "unknown key; the declarations are {\"tables\": [...]}",
                    &["tables"],
                );
            }
            map.get("tables")
        }
        Value::Object(_) => {
            one = Value::Array(vec![value.clone()]);
            Some(&one)
        }
        _ => Some(value),
    };
    let Some(Value::Array(items)) = items else {
        return refuse("bad_declaration", "tables", "a list of table declarations", &[]);
    };
    let specs = items
        .iter()
        .enumerate()
        .map(|(n, item)| declared(item, &format!("tables[{n}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen: Vec<(String, &str)> = Vec::new();
    for spec in &specs {
        let Declared::Table(table) = spec else {
            continue;
        };
        let folded = casefold(&table.name);
        if let Some((_, first)) = seen.iter().find(|(f, _)| *f == folded) {
            return refuse(
                "duplicate_name",
                &format!("{}.name", table.path),
                format!("t:{} is declared twice (first at {first})", table.name),
                &[],
            );
        }
        seen.push((folded, &table.path));
    }
    Ok(specs)
}

/// A rule's refusal as a declaration's, at `path` and the rule's key.
fn from_rule((code, key, message): RuleRefusal, path: &str, keys: &[&str]) -> ConfigError {
    let at = if key.is_empty() {
        path.to_owned()
    } else {
        format!("{path}.{key}")
    };
    let valid = if code == "bad_declaration" {
        keys.iter().map(|k| (*k).to_owned()).collect()
    } else {
        Vec::new()
    };
    refusal(code, &at, &message, valid)
}

fn declared(item: &Value, path: &str) -> Result<Declared, ConfigError> {
    let Some(item) = item.as_object() else {
        return refuse(
            "bad_declaration",
            path,
            "a table's declaration is a mapping with name, sheets and more",
            &TABLE_KEYS,
        );
    };
    if item.contains_key("redact") {
        return parse_redact(item, path)
            .map(Declared::Redact)
            .map_err(|refused| from_rule(refused, path, &REDACT_KEYS));
    }
    if item.contains_key("hidden") {
        return hidden_sheets(item, path).map(Declared::Hidden);
    }
    table(item, path).map(Declared::Table)
}

/// A sheet name or glob, or a non-empty list of them.
fn sheet_names(value: Option<&Value>) -> Option<Vec<String>> {
    let names: Vec<&Value> = match value? {
        text @ Value::String(_) => vec![text],
        Value::Array(items) => items.iter().collect(),
        _ => return None,
    };
    let names: Vec<String> = names
        .iter()
        .map(|n| n.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
        .collect::<Option<_>>()?;
    (!names.is_empty()).then_some(names)
}

/// `true` or `false`, `default` where absent.
fn flag(item: &Map<String, Value>, key: &str, path: &str, default: bool) -> Result<bool, ConfigError> {
    match item.get(key) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => refuse("bad_declaration", &format!("{path}.{key}"), "true or false", &[]),
    }
}

/// A table's declaration's keys checked, and its name, sheets and type.
fn head(item: &Map<String, Value>, path: &str) -> Result<(String, Vec<String>, TableType), ConfigError> {
    if let Some(key) = item.keys().find(|k| !TABLE_KEYS.contains(&k.as_str())) {
        let valid = nearest(key, &TABLE_KEYS);
        return Err(refusal(
            "bad_declaration",
            &format!("{path}.{key}"),
            "unknown key",
            valid,
        ));
    }
    for key in ["name", "sheets"] {
        if !item.contains_key(key) {
            return refuse("bad_declaration", &format!("{path}.{key}"), "is required", &[]);
        }
    }
    let name = match item.get("name").and_then(Value::as_str) {
        Some(name) if is_name(name) => name.to_owned(),
        _ => {
            return refuse(
                "bad_name",
                &format!("{path}.name"),
                "a table's name is a name as ECMA-376 defines one: a letter, _ or \\ first, then letters, digits, \
                 _ and .; not TRUE, FALSE or a cell reference",
                &["checks", "run_info"],
            )
        }
    };
    let Some(sheets) = sheet_names(item.get("sheets")) else {
        return refuse(
            "bad_declaration",
            &format!("{path}.sheets"),
            "a sheet name or glob (Area *), or a list of them",
            &[],
        );
    };
    let kind = match item.get("type").map(Value::as_str) {
        None | Some(Some("rows")) => TableType::Rows,
        Some(Some("key_value")) => TableType::KeyValue,
        Some(_) => return refuse("bad_declaration", &format!("{path}.type"), "unknown table type", &TYPES),
    };
    Ok((name, sheets, kind))
}

fn table(item: &Map<String, Value>, path: &str) -> Result<TableSpec, ConfigError> {
    let (name, sheets, kind) = head(item, path)?;
    let rows = rows(item, path, kind)?;
    let columns = match item.get("columns") {
        Some(value) => Some(column_span(value, &format!("{path}.columns"))?),
        None => None,
    };
    let key = match item.get("key") {
        None | Some(Value::Null) => None,
        Some(Value::String(key)) if !key.is_empty() => Some(key.clone()),
        Some(_) => {
            return refuse(
                "bad_declaration",
                &format!("{path}.key"),
                "a column's header or id",
                &[],
            )
        }
    };
    let description = description(item, path)?;
    let fields = match item.get("fields") {
        None => &[][..],
        Some(Value::Array(fields)) => fields.as_slice(),
        Some(_) => return refuse("bad_declaration", &format!("{path}.fields"), "a list of fields", &[]),
    };
    let optional = flag(item, "optional", path, false)?;
    let capacity = capacity(item, path, kind, rows.last_row)?;
    let fields = fields
        .iter()
        .enumerate()
        .map(|(n, f)| field(f, &format!("{path}.fields[{n}]")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TableSpec {
        path: path.to_owned(),
        name,
        sheets,
        kind,
        header_row: rows.header_row,
        first_row: rows.first_row,
        last_row: rows.last_row,
        columns,
        key,
        description,
        fields,
        optional,
        header_match: rows.header_match,
        header_within: rows.header_within,
        capacity,
    })
}

/// A table's rows: its header, found by row or by text, and its data rows.
struct Rows {
    header_row: i64,
    first_row: Option<i64>,
    last_row: Option<i64>,
    header_match: Vec<String>,
    header_within: Option<(i64, i64)>,
}

fn rows(item: &Map<String, Value>, path: &str, kind: TableType) -> Result<Rows, ConfigError> {
    let mut header_match = Vec::new();
    let mut header_within = None;
    let header_row = if let Some(Value::Object(found)) = item.get("header_row") {
        (header_match, header_within) = header_by_text(found, &format!("{path}.header_row"))?;
        for key in ["first_row", "last_row"] {
            if item.contains_key(key) {
                return refuse(
                    "bad_rows",
                    &format!("{path}.{key}"),
                    "a header found by its text has its data rows under it, to the first blank row or the next \
                     row it matches: no first_row or last_row; give header_row.rows to look in fewer rows",
                    &[],
                );
            }
        }
        1
    } else {
        let default = if kind == TableType::Rows { 1 } else { 0 };
        row(item, "header_row", path, 0)?.unwrap_or(default)
    };
    let first_row = row(item, "first_row", path, 1)?;
    let last_row = row(item, "last_row", path, 1)?;
    if let Some(first) = first_row {
        if header_row != 0 && first <= header_row {
            return refuse(
                "bad_rows",
                &format!("{path}.first_row"),
                "the first data row is below the header row",
                &[],
            );
        }
    }
    let top = first_row.unwrap_or(header_row + 1);
    if last_row.is_some_and(|last| last < top - 1) {
        return refuse(
            "bad_rows",
            &format!("{path}.last_row"),
            "the last data row is at or below the first (one above it: no data rows)",
            &[],
        );
    }
    Ok(Rows {
        header_row,
        first_row,
        last_row,
        header_match,
        header_within,
    })
}

/// `capacity`: a whole number of rows, on a table of rows with no `last_row`.
fn capacity(
    item: &Map<String, Value>,
    path: &str,
    kind: TableType,
    last_row: Option<i64>,
) -> Result<Option<i64>, ConfigError> {
    let Some(value) = item.get("capacity") else {
        return Ok(None);
    };
    let at = format!("{path}.capacity");
    let Some(value) = int(value).filter(|v| (1..=MAX_SHEET_ROW).contains(v)) else {
        return refuse(
            "bad_capacity",
            &at,
            "the most data rows the table holds, a whole number from 1",
            &[],
        );
    };
    if kind != TableType::Rows {
        return refuse(
            "bad_capacity",
            &at,
            "a key-value table has no capacity: its fields are its rows",
            &[],
        );
    }
    if last_row.is_some() {
        return refuse(
            "bad_capacity",
            &at,
            "capacity takes the place of last_row: the data rows end where the cells do, the empty rows below \
             them, to the capacity, are where new rows go",
            &[],
        );
    }
    Ok(Some(value))
}

fn hidden_sheets(item: &Map<String, Value>, path: &str) -> Result<HiddenSheets, ConfigError> {
    if let Some(key) = item.keys().find(|k| !SHEET_KEYS.contains(&k.as_str())) {
        return refuse(
            "bad_declaration",
            &format!("{path}.{key}"),
            "a declaration of sheets hidden from the model takes sheets, hidden and optional only (hide a \
             table's column with a field's hidden)",
            &SHEET_KEYS,
        );
    }
    if item.get("hidden") != Some(&Value::Bool(true)) {
        return refuse(
            "bad_declaration",
            &format!("{path}.hidden"),
            "true: the sheets are hidden from the model (leave a sheet out to show it)",
            &[],
        );
    }
    let Some(sheets) = sheet_names(item.get("sheets")) else {
        return refuse(
            "bad_declaration",
            &format!("{path}.sheets"),
            "a sheet name or glob (Notes *), or a list of them",
            &[],
        );
    };
    let optional = flag(item, "optional", path, false)?;
    Ok(HiddenSheets {
        path: path.to_owned(),
        sheets,
        optional,
    })
}

/// A header's text as it is matched: white space runs as one space, none at the ends, case
/// aside.
fn folded(text: &str) -> String {
    casefold(&super::words(text).join(" "))
}

/// `header_row: {"match": [...], "rows": "5:40"}`: the texts, and the rows.
#[allow(clippy::type_complexity)]
fn header_by_text(value: &Map<String, Value>, path: &str) -> Result<(Vec<String>, Option<(i64, i64)>), ConfigError> {
    if let Some(key) = value.keys().find(|k| !MATCH_KEYS.contains(&k.as_str())) {
        let valid = nearest(key, &MATCH_KEYS);
        return Err(refusal(
            "bad_declaration",
            &format!("{path}.{key}"),
            "unknown key",
            valid,
        ));
    }
    let texts: Option<Vec<&Value>> = match value.get("match") {
        Some(text @ Value::String(_)) => Some(vec![text]),
        Some(Value::Array(items)) => Some(items.iter().collect()),
        _ => None,
    };
    let texts = texts.filter(|t| {
        !t.is_empty() && t.len() <= MAX_MATCH && t.iter().all(|v| v.as_str().is_some_and(|s| !folded(s).is_empty()))
    });
    let Some(texts) = texts else {
        return refuse(
            "bad_declaration",
            &format!("{path}.match"),
            format!("1 to {MAX_MATCH} of the header's texts, each a cell's whole text (case and spaces aside)"),
            &["Ref", "Item"],
        );
    };
    let texts = texts.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
    let mut within = None;
    if let Some(rows) = value.get("rows") {
        let number = |part: &str| -> Option<i64> {
            let part = strip(part);
            if part.is_empty() {
                return None;
            }
            part.chars().try_fold(0_i64, |n, c| {
                n.checked_mul(10)?.checked_add(i64::from(decimal_value(c)?))
            })
        };
        let parts: Vec<&str> = rows.as_str().map(|r| r.split(':').collect()).unwrap_or_default();
        let span = match parts.as_slice() {
            [first, last] => number(first).zip(number(last)),
            _ => None,
        };
        match span {
            Some((first, last)) if 1 <= first && first <= last && last <= MAX_SHEET_ROW => {
                within = Some((first, last));
            }
            _ => {
                return refuse(
                    "bad_rows",
                    &format!("{path}.rows"),
                    "the rows to look in, first to last, as 5:40",
                    &["5:40"],
                )
            }
        }
    }
    Ok((texts, within))
}

fn field(item: &Value, path: &str) -> Result<FieldSpec, ConfigError> {
    let Some(item) = item.as_object() else {
        return refuse(
            "bad_declaration",
            path,
            "a field is a mapping with header or column, and id, description or hidden",
            &FIELD_KEYS,
        );
    };
    if let Some(key) = item.keys().find(|k| !FIELD_KEYS.contains(&k.as_str())) {
        let valid = nearest(key, &FIELD_KEYS);
        return Err(refusal(
            "bad_declaration",
            &format!("{path}.{key}"),
            "unknown key",
            valid,
        ));
    }
    if item.contains_key("from_field") {
        derived_form(item, path)?;
    } else if item.contains_key("header") == item.contains_key("column") {
        return refuse(
            "bad_declaration",
            path,
            "a field names its column by header or by column (its letter), one of the two",
            &["header", "column"],
        );
    }
    let header = match item.get("header") {
        None => None,
        Some(Value::String(h)) if !h.is_empty() => Some(h.clone()),
        Some(_) => return refuse("bad_declaration", &format!("{path}.header"), "the header's text", &[]),
    };
    let column = match item.get("column") {
        Some(value) => Some(letter(value, &format!("{path}.column"))?),
        None => None,
    };
    let id = match item.get("id") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() && chars(id) <= MAX_ID && strip(id) == id && !id.contains('\n') => {
            Some(id.clone())
        }
        Some(_) => {
            return refuse(
                "bad_id",
                &format!("{path}.id"),
                format!("a column id is a name of 1 to {MAX_ID} characters, no space at its ends"),
                &["rating"],
            )
        }
    };
    let hidden = flag(item, "hidden", path, false)?;
    let clean = match item.get("clean") {
        Some(rules) => {
            let clean =
                parse_clean(rules).map_err(|refused| from_rule(refused, &format!("{path}.clean"), &CLEAN_KEYS))?;
            if hidden {
                return refuse(
                    "bad_declaration",
                    &format!("{path}.clean"),
                    "a column hidden from the model is never shown: its text is not cleaned",
                    &[],
                );
            }
            Some(clean)
        }
        None => None,
    };
    Ok(FieldSpec {
        path: path.to_owned(),
        header,
        column,
        id,
        description: description(item, path)?,
        hidden,
        clean,
        from_field: item.get("from_field").and_then(Value::as_str).map(str::to_owned),
    })
}

/// A field derived from another (`from_field`): the other's id or header, an `id` and a
/// `clean` of its own, no column of its own.
fn derived_form(item: &Map<String, Value>, path: &str) -> Result<(), ConfigError> {
    if !item
        .get("from_field")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        return refuse(
            "bad_declaration",
            &format!("{path}.from_field"),
            "the id or header of the column the field reads",
            &["notes"],
        );
    }
    for key in ["header", "column"] {
        if item.contains_key(key) {
            return refuse(
                "bad_declaration",
                &format!("{path}.{key}"),
                "a field derived from another reads that field's column: no header or column of its own",
                &["from_field"],
            );
        }
    }
    if item.get("hidden").is_some_and(super::truthy) {
        return refuse(
            "bad_declaration",
            &format!("{path}.hidden"),
            "a field derived from another is there to be shown: leave it out to hide it",
            &[],
        );
    }
    if !item.contains_key("id") {
        return refuse(
            "bad_declaration",
            &format!("{path}.id"),
            "is required: a field derived from another is addressed by its id",
            &[],
        );
    }
    if !item.contains_key("clean") {
        return refuse(
            "bad_declaration",
            &format!("{path}.clean"),
            "is required: its rules are what it reads the other field's cells by",
            &CLEAN_KEYS,
        );
    }
    Ok(())
}

fn description(item: &Map<String, Value>, path: &str) -> Result<Option<String>, ConfigError> {
    match item.get("description") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !strip(text).is_empty() && chars(text) <= MAX_DESCRIPTION => {
            Ok(Some(text.clone()))
        }
        Some(_) => refuse(
            "bad_declaration",
            &format!("{path}.description"),
            format!("a description is text of 1 to {MAX_DESCRIPTION} characters"),
            &[],
        ),
    }
}

/// A row number from `minimum`, `None` where absent or `null`.
fn row(item: &Map<String, Value>, key: &str, path: &str, minimum: i64) -> Result<Option<i64>, ConfigError> {
    match item.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match int(value).filter(|v| (minimum..=MAX_SHEET_ROW).contains(v)) {
            Some(v) => Ok(Some(v)),
            None => refuse(
                "bad_rows",
                &format!("{path}.{key}"),
                format!("a row number from {minimum}"),
                &[],
            ),
        },
    }
}

/// A column's letters, A to XFD, as its number from 1.
fn letter(value: &Value, path: &str) -> Result<u32, ConfigError> {
    let found = value
        .as_str()
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic()))
        .and_then(|s| column_index(&s.to_ascii_uppercase()).ok())
        .filter(|n| (1..=MAX_SHEET_COLUMN).contains(n));
    match found {
        Some(n) => Ok(n),
        None => refuse("bad_columns", path, "a column's letters, A to XFD", &["D"]),
    }
}

/// `A:F`, as the first and last columns' numbers.
fn column_span(value: &Value, path: &str) -> Result<(u32, u32), ConfigError> {
    let Some(text) = value.as_str().filter(|s| s.matches(':').count() == 1) else {
        return refuse("bad_columns", path, "the columns as letters, A:F", &["A:F"]);
    };
    let (first, last) = text.split_once(':').unwrap_or((text, ""));
    let first = letter(&Value::from(strip(first)), path)?;
    let last = letter(&Value::from(strip(last)), path)?;
    if first > last {
        return refuse("bad_columns", path, "the first column comes first, A:F", &["A:F"]);
    }
    Ok((first, last))
}
