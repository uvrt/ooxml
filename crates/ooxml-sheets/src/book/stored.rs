//! Owns: a sheet's cells as its part stores them ([`Workbook::stored_cells`]): each cell's
//! value (a shared string looked up, so two packages compare whatever their string tables'
//! order), its formula as written (its kind, text, group and range) and its format index,
//! cells that hold only a format too. What a save compares a version with to know the
//! cells it changed and that they read back.
//!
//! Must not: type a value (a reader's work), or keep what it read.

use super::{decode_xstring, Workbook};
use crate::sheet::{typed, Missing};
use crate::store::{CellRef, FormulaKind, Item, Kind};
use crate::{Cell, SheetsError, Value};
use std::collections::BTreeMap;

/// One cell as its sheet stores it.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredCell {
    /// Its value (`None`: none written).
    pub value: Option<Value>,
    /// Its formula, as written.
    pub formula: Option<StoredFormula>,
    /// Its `s` (0 for none).
    pub style: i64,
}

impl StoredCell {
    /// Whether it stores what a save gave it: a text with its escapes read, an empty one or none
    /// as no value.
    #[must_use]
    pub fn stores(&self, given: &crate::calculated::Value) -> bool {
        use crate::calculated::Value as Given;
        match (&self.value, given) {
            (None, Given::Blank | Given::NotCalculated(_)) => true,
            (None, Given::Text(text)) => text.is_empty(),
            #[allow(clippy::float_cmp)] // written as the shortest text of the same number
            (Some(Value::Number(is) | Value::Integer(is)), Given::Number(number)) => is == number,
            (Some(Value::Text(is)), Given::Text(text)) => decode_xstring(is).as_str() == &**text,
            (Some(Value::Text(is)), Given::Error(error)) => is == error.code(),
            (Some(Value::Bool(is)), Given::Bool(value)) => is == value,
            _ => false,
        }
    }
}

/// A cell's formula as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredFormula {
    /// `normal`, `shared`, `array` or `dataTable`.
    pub kind: &'static str,
    /// Its text (`None`: a shared group's member, or empty).
    pub text: Option<String>,
    /// Its `si`.
    pub group: Option<String>,
    /// Its `ref`.
    pub reference: Option<String>,
}

impl Workbook {
    /// Every cell the sheet `part` stores (none when the package has no such part), by cell,
    /// a cell stored twice the later.
    ///
    /// # Errors
    /// The part's XML error. A shared-string cell whose value names no item of the table
    /// (or no table) stores no value, as the reader reads it (its `missing_string` issue).
    pub fn stored_cells(&self, part: &str) -> Result<BTreeMap<Cell, StoredCell>, SheetsError> {
        let mut out = BTreeMap::new();
        let Some(store) = self.store(part)? else {
            return Ok(out);
        };
        let mut failed = None;
        store.items_from(0, false, &mut |item| {
            let Item::Row(row) = item else { return true };
            for node in row.cells().filter(|c| !c.off_grid()) {
                let cell = Cell {
                    row: node.row(row.entry),
                    column: node.column(),
                };
                match self.stored(&node, part) {
                    Ok(stored) => {
                        out.insert(cell, stored);
                    }
                    Err(error) => {
                        failed = Some(error);
                        return false;
                    }
                }
            }
            true
        })?;
        failed.map_or(Ok(out), Err)
    }

    fn stored(&self, node: &CellRef<'_>, part: &str) -> Result<StoredCell, SheetsError> {
        let kind = match node.kind() {
            Kind::Shared => "s",
            Kind::Str => "str",
            Kind::Error => "e",
            Kind::Bool => "b",
            _ => "n",
        };
        let value = match (node.kind(), node.edit_value()) {
            (_, None) => None,
            (Kind::Inline, Some(text)) => Some(Value::Text(text.to_owned())),
            (_, Some(text)) => typed(kind, text.to_owned(), part, Missing::NoValue, &|index| {
                self.shared_string(index)
            })?,
        };
        let formula = node.formula().map(|f| StoredFormula {
            kind: match f.kind() {
                FormulaKind::Normal => "normal",
                FormulaKind::Shared => "shared",
                FormulaKind::Array => "array",
                FormulaKind::DataTable => "dataTable",
            },
            text: f.text().map(str::to_owned),
            group: f.group().map(str::to_owned),
            reference: f.reference().map(str::to_owned),
        });
        Ok(StoredCell {
            value,
            formula,
            style: node.style(),
        })
    }
}
