//! Owns: the application's write policy, checked for its form as xlsx-agent 0.1.43's
//! `as_policy` checks it ([`policy`]): where a workbook may be written ([`WritePolicy`]), a
//! table's data cells by column ([`TableEntry`]).
//!
//! Must not: look into a workbook (E5 checks a policy's sheets and tables against one).

use super::{list, nearest, strip, ConfigError};
use ooxml_sheets::address::{Address, Kind, TableAddress};
use ooxml_sheets::parse_address;
use serde_json::{Map, Value};

/// The keys a policy takes.
const POLICY_KEYS: [&str; 4] = ["cells", "tables", "formulas", "replace_formulas"];
/// The keys a policy's table entry takes.
const TABLE_ENTRY_KEYS: [&str; 3] = ["table", "columns", "new_rows"];
/// The most destinations one policy lists.
const MAX_DESTINATIONS: usize = 1_000;

/// Where a workbook may be written: cells and ranges with their sheet (canonical), tables'
/// data cells, and whether formulas may be written, and written over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WritePolicy {
    /// Cell and range addresses, canonical.
    pub cells: Vec<String>,
    /// Tables.
    pub tables: Vec<TableEntry>,
    /// A formula may be written.
    pub formulas: bool,
    /// A cell holding a formula may be written over.
    pub replace_formulas: bool,
}

/// A table a policy lets be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEntry {
    /// The table, as `t:<name>`.
    pub table: String,
    /// Its columns (`None`: every visible one).
    pub columns: Option<Vec<String>>,
    /// A new row by key may go into its capacity.
    pub new_rows: bool,
}

fn refuse<T>(path: &str, message: impl AsRef<str>, valid: Vec<String>) -> Result<T, ConfigError> {
    let message = message.as_ref();
    Err(ConfigError {
        code: "bad_policy".to_owned(),
        path: path.to_owned(),
        message: if path.is_empty() {
            format!("write policy: {message}")
        } else {
            format!("write policy {path}: {message}")
        },
        valid_options: valid.into_iter().take(50).collect(),
    })
}

fn names(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| (*k).to_owned()).collect()
}

/// Python's `f"{n:,}"`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `config` (a mapping of cells, tables, formulas and replace_formulas, or a list of cell
/// addresses) read as a write policy.
///
/// # Errors
/// [`ConfigError`] (`bad_policy`) with 0.1's path and words for the first entry not in the
/// form.
pub fn policy(config: &Value) -> Result<WritePolicy, ConfigError> {
    let wrapped;
    let config =
        match config {
            Value::Array(cells) => {
                let mut map = Map::new();
                map.insert("cells".into(), Value::Array(cells.clone()));
                wrapped = map;
                &wrapped
            }
            Value::Object(map) => map,
            _ => return refuse(
                "",
                "a policy is a mapping of cells, tables, formulas and replace_formulas, or a list of cell addresses",
                names(&POLICY_KEYS),
            ),
        };
    if let Some(key) = config.keys().find(|k| !POLICY_KEYS.contains(&k.as_str())) {
        return refuse(key, "unknown key", nearest(key, &POLICY_KEYS));
    }
    let empty = Vec::new();
    let of = |key: &str| -> Result<&Vec<Value>, ConfigError> {
        match config.get(key) {
            None => Ok(&empty),
            Some(value) => list(value).map_or_else(|| refuse(key, "a list", Vec::new()), Ok),
        }
    };
    let cells = of("cells")?;
    let tables = of("tables")?;
    let count = cells.len() + tables.len();
    if count > MAX_DESTINATIONS {
        return refuse(
            "",
            format!(
                "{} destinations; at most {}: give ranges",
                grouped(count),
                grouped(MAX_DESTINATIONS)
            ),
            Vec::new(),
        );
    }
    let cells = cells
        .iter()
        .enumerate()
        .map(|(n, item)| cell_range(item, &format!("cells[{n}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let tables = tables
        .iter()
        .enumerate()
        .map(|(n, item)| table(item, &format!("tables[{n}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let mut flags = [true, true];
    for (slot, key) in flags.iter_mut().zip(["formulas", "replace_formulas"]) {
        match config.get(key) {
            None => {}
            Some(Value::Bool(b)) => *slot = *b,
            Some(_) => return refuse(key, "true or false", Vec::new()),
        }
    }
    Ok(WritePolicy {
        cells,
        tables,
        formulas: flags[0],
        replace_formulas: flags[1],
    })
}

/// A cell or range address with its sheet, canonical.
fn cell_range(item: &Value, path: &str) -> Result<String, ConfigError> {
    let Some(text) = item.as_str().map(strip).filter(|t| !t.is_empty()) else {
        return refuse(
            path,
            "a cell or range address with its sheet: Stock!D10:E209",
            Vec::new(),
        );
    };
    match parse_address(text) {
        Ok(address @ Address::Range(_)) => Ok(address.to_string()),
        _ => refuse(
            path,
            "a cell or range address with its sheet (Stock!D10:E209, Stock!D:D, Stock! for the whole sheet); \
             a table goes in tables",
            Vec::new(),
        ),
    }
}

fn table(item: &Value, path: &str) -> Result<TableEntry, ConfigError> {
    let named;
    let item = match item {
        Value::String(name) => {
            let mut map = Map::new();
            map.insert("table".into(), Value::from(name.as_str()));
            named = map;
            &named
        }
        Value::Object(map) => map,
        _ => {
            return refuse(
                path,
                "a table: a mapping with table, and columns or new_rows",
                names(&TABLE_ENTRY_KEYS),
            )
        }
    };
    if let Some(key) = item.keys().find(|k| !TABLE_ENTRY_KEYS.contains(&k.as_str())) {
        return refuse(&format!("{path}.{key}"), "unknown key", nearest(key, &TABLE_ENTRY_KEYS));
    }
    let Some(name) = item
        .get("table")
        .and_then(Value::as_str)
        .map(strip)
        .filter(|t| !t.is_empty())
    else {
        return refuse(
            &format!("{path}.table"),
            "a table's name, as stock or t:stock",
            Vec::new(),
        );
    };
    let text = if name.starts_with("t:") {
        name.to_owned()
    } else {
        format!("t:{name}")
    };
    let address = TableAddress::parse(&text)
        .ok()
        .filter(|a| matches!(a.kind(), Kind::Table | Kind::Region));
    let Some(address) = address else {
        return refuse(
            &format!("{path}.table"),
            "a table's name, as stock or t:stock: its columns go in columns",
            Vec::new(),
        );
    };
    let columns = match item.get("columns") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let at = format!("{path}.columns");
            let Some(columns) = list(value) else {
                return refuse(&at, "a list", Vec::new());
            };
            let columns: Option<Vec<String>> = columns
                .iter()
                .map(|c| c.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
                .collect();
            match columns.filter(|c| !c.is_empty()) {
                Some(columns) => Some(columns),
                None => return refuse(&at, "column names, ids or headers", Vec::new()),
            }
        }
    };
    let new_rows = match item.get("new_rows") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return refuse(&format!("{path}.new_rows"), "true or false", Vec::new()),
    };
    Ok(TableEntry {
        table: Address::Table(address).to_string(),
        columns,
        new_rows,
    })
}
