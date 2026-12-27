//! Owns: a dataset row as a trace reads it (xlsx-agent 0.1.43's `Tracer.trace_dataset_row`,
//! `_source_rows` and `_cells`): its values (blanks left out), its key where the dataset has
//! a key column, and the rows its values came from -- each source unit (a range, or one key
//! of a table column's key set) as the table rows that hold it, or, outside every table, as
//! itself with the first [`MAX_SOURCE_CELLS`] values of its cells kept by address.
//!
//! Must not: follow names or lists (the tracer does), or page a reply.

use super::index::TraceIndex;
use super::table_rows;
use super::tracer::{Trace, Tracer};
use crate::call::BookCall;
use crate::dataset::DatasetTable;
use crate::read::{first_values, held, read_error};
use ooxml_sheets::address::{parse_address, Address, Row, Selection, TableAddress};
use ooxml_sheets::source::{source_units, SourceUnit};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// The most cells a source outside every table gives its values for.
const MAX_SOURCE_CELLS: usize = 50;

/// What the source units of one call's dataset rows name, each unit resolved once.
#[derive(Default)]
pub(super) struct SourceRows {
    /// Each unit (its table column's address, and its text) and the rows or cells it names.
    found: HashMap<(Option<String>, String), Vec<String>>,
    /// Each table column's address and its table's, as the index names it.
    tables: HashMap<String, String>,
}

/// Row `position` (from 1) of `table` traced: its values, its sources' rows, and the names
/// and lists of its text and of its source rows.
///
/// # Errors
/// A source naming a table column whose table is not found (0.1 raised it).
pub(super) fn trace_dataset_row(
    call: &BookCall<'_>,
    tracer: &mut Tracer,
    rows: &mut SourceRows,
    table: &DatasetTable<'_>,
    position: usize,
) -> Result<Trace, ToolError> {
    let address = table.address(Some(Row::Position(u32::try_from(position).unwrap_or(u32::MAX))), None);
    let columns = table.columns();
    let mut values = Map::new();
    for (offset, name) in columns.iter().enumerate() {
        let value = table.value(position, offset, None);
        if !value.v.is_null() && value.t != "blank" {
            values.insert(name.clone(), value.v);
        }
    }
    let mut sources: Vec<(String, Vec<String>)> = Vec::new();
    for (offset, name) in columns.iter().enumerate() {
        for unit in source_units(&table.cell_sources(position, offset)) {
            for found in rows.of(call, tracer, &unit)? {
                match sources.iter_mut().find(|(row, _)| *row == found) {
                    Some((_, named)) => {
                        if !named.contains(name) {
                            named.push(name.clone());
                        }
                    }
                    None => sources.push((found, vec![name.clone()])),
                }
            }
        }
    }
    let own = if table.dataset.keys() > 0 {
        columns.first().and_then(|c| values.get(c)).and_then(key_text_of)
    } else {
        None
    };
    Ok(tracer.trace_dataset_row(&address, values, own, sources))
}

/// A dataset value as a key (0.1's `key_text_of`): its text, or a whole number's digits.
fn key_text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => Some(i.to_string()),
            (None, Some(u), _) => Some(u.to_string()),
            (None, None, Some(f)) if f.is_finite() && f.fract() == 0.0 => Some(format!("{f:.0}")),
            _ => None,
        },
        _ => None,
    }
}

impl SourceRows {
    /// The rows (or cells) one source unit names.
    fn of(&mut self, call: &BookCall<'_>, tracer: &mut Tracer, unit: &SourceUnit) -> Result<Vec<String>, ToolError> {
        let key = (unit.column.as_ref().map(ToString::to_string), unit.text.clone());
        if let Some(found) = self.found.get(&key) {
            return Ok(found.clone());
        }
        let found = match &unit.column {
            Some(column) => self.keyed(call, tracer, column, &unit.text)?,
            None => unit_rows(call, tracer, &unit.text),
        };
        self.found.insert(key, found.clone());
        Ok(found)
    }

    /// A key set's key: the row holding it, where one row of a table named by key does; else
    /// the value it names, as cells.
    fn keyed(
        &mut self,
        call: &BookCall<'_>,
        tracer: &mut Tracer,
        column: &TableAddress,
        key: &str,
    ) -> Result<Vec<String>, ToolError> {
        let named = column.to_string();
        let whole = match self.tables.get(&named) {
            Some(whole) => whole.clone(),
            None => {
                let region = call
                    .regions
                    .find(call.book, &column.whole(), call.sources, call.settings)
                    .map_err(|e| read_error(call, e))?;
                let whole = region.whole_text();
                self.tables.insert(named, whole.clone());
                whole
            }
        };
        if let Some(row) = tracer.index.keyed(&whole, key) {
            return Ok(vec![row.address.clone()]);
        }
        let value = Selection::new(Some(Row::Key(key.to_owned())), column.selection().column().cloned())
            .and_then(|s| TableAddress::new(column.base().clone(), s))
            .map_or_else(|_| column.to_string(), |a| a.to_string());
        Ok(vec![cells(call, tracer, value)])
    }
}

/// The rows a source taken whole names (0.1's `_source_rows` without a column): a table's
/// rows, the table rows a range lies in, else the range itself as cells; anything else as it
/// is.
fn unit_rows(call: &BookCall<'_>, tracer: &mut Tracer, text: &str) -> Vec<String> {
    let index: Arc<TraceIndex> = Arc::clone(&tracer.index);
    match parse_address(text) {
        Ok(Address::Table(target)) => {
            let rows = Selection::new(target.selection().row().cloned(), None)
                .and_then(|s| TableAddress::new(target.base().clone(), s));
            match rows {
                Ok(rows) => table_rows(call, &index, &rows.to_string(), &mut Vec::new())
                    .unwrap_or_else(|_| vec![text.to_owned()]),
                Err(_) => vec![text.to_owned()],
            }
        }
        Ok(range @ Address::Range(_)) => {
            if let Some((_, rows)) = held(call, &range) {
                if let Ok(found) = table_rows(call, &index, &rows.to_string(), &mut Vec::new()) {
                    return found;
                }
            }
            vec![cells(call, tracer, text.to_owned())]
        }
        _ => vec![text.to_owned()],
    }
}

/// A source outside every table: its address, its cells' first values kept by it.
fn cells(call: &BookCall<'_>, tracer: &mut Tracer, text: String) -> String {
    tracer.keep_cells(&text, || first_values(call, &text, MAX_SOURCE_CELLS));
    text
}

#[cfg(test)]
mod tests {
    use super::key_text_of;
    use serde_json::json;

    #[test]
    fn a_key_is_text_or_a_whole_numbers_digits() {
        assert_eq!(key_text_of(&json!("S-03")), Some("S-03".into()));
        assert_eq!(key_text_of(&json!("")), None);
        assert_eq!(key_text_of(&json!(true)), None);
        assert_eq!(key_text_of(&json!(7)), Some("7".into()));
        assert_eq!(key_text_of(&json!(7.0)), Some("7".into()));
        assert_eq!(key_text_of(&json!(1e16)), Some("10000000000000000".into()));
        assert_eq!(key_text_of(&json!(7.5)), None);
        assert_eq!(key_text_of(&json!(["a"])), None);
    }
}
