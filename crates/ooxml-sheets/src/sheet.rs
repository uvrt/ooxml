//! Owns: [`Worksheet`] -- one sheet's cells read by position, as ooxml-edit's
//! `Worksheet.value` reads them -- and [`Value`], what a cell holds.
//!
//! The sheet is read through the workbook's store of it (`cells`: the part read to its end when
//! the sheet is opened, its cells decoded in that one scan; never the sheet's tree), with
//! ooxml-edit's rules: transitional rows and cells only; rows and cells may leave out `r`
//! (each is then the one after the one before); rows are numbered once, when a cell is first
//! asked for, and a row number that repeats keeps its first row; a cell is found by walking
//! its row up to it, so a malformed reference after it is never read.
//!
//! Must not: write cells, or evaluate a formula (a formula's cell holds its cached value).

use crate::items::{child, item_text, leading_text};
use crate::store::{CellRef, Decoded, Kind, SheetStore};
use crate::{Cell, SheetsError, Workbook};
use ooxml_base::pystr::{py_float, py_int, py_space};
use ooxml_xml::Element;
use std::sync::Arc;

/// What a cell holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Text: a shared or inline string, a formula's text result, an error's text (`#N/A`),
    /// or a value that is not a number where one was expected, as written.
    Text(String),
    /// A number written with a point or an exponent, or not whole (Python's `float`).
    Number(f64),
    /// A whole number written without a point or exponent (Python's `int`), kept as the
    /// `f64` it was read as: every digit of it is that float's.
    Integer(f64),
    /// A boolean.
    Bool(bool),
}

/// One sheet of a [`Workbook`].
pub struct Worksheet<'w> {
    workbook: &'w Workbook,
    name: String,
    cells: Decoded,
}

impl std::fmt::Debug for Worksheet<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worksheet")
            .field("name", &self.name)
            .field("part", &self.part())
            .finish_non_exhaustive()
    }
}

impl<'w> Worksheet<'w> {
    /// The sheet `name` read from `store`, to its end: a malformed part is refused here.
    ///
    /// # Errors
    /// The part's XML error, or a part with no `sheetData`.
    pub(crate) fn new(workbook: &'w Workbook, store: &Arc<SheetStore>, name: &str) -> Result<Self, SheetsError> {
        let cells = store.decoded()?;
        if !cells.has_data() {
            return Err(SheetsError::NoSheetData(name.to_owned()));
        }
        Ok(Worksheet {
            workbook,
            name: name.to_owned(),
            cells,
        })
    }

    /// The sheet's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The sheet's part, `xl/worksheets/sheet1.xml`.
    pub fn part(&self) -> &str {
        self.cells.part()
    }

    /// What `cell` holds; `None` for a cell that is not there or holds no value.
    ///
    /// # Errors
    /// A row or cell reference that cannot be read on the way to it, or a
    /// shared-string cell whose index is not one or not in the table.
    pub fn value(&self, cell: Cell) -> Result<Option<Value>, SheetsError> {
        let read = self.cells.edit_cell(cell, |node| self.read(node))?;
        Ok(read.flatten())
    }

    /// What the cell `node` holds, as ooxml-edit's `Worksheet._read` reads it.
    fn read(&self, node: CellRef<'_>) -> Result<Option<Value>, SheetsError> {
        let kind = node.kind();
        let text = node.edit_value();
        if kind == Kind::Inline {
            return Ok(text.map(|t| Value::Text(t.to_owned())));
        }
        let Some(text) = text else {
            return Ok(None);
        };
        let kind = match kind {
            Kind::Shared => "s",
            Kind::Str => "str",
            Kind::Error => "e",
            Kind::Bool => "b",
            _ => "n",
        };
        typed(kind, text.to_owned(), self.cells.part(), Missing::Refused, &|index| {
            self.workbook.shared_string(index)
        })
    }
}

/// What a `t="s"` cell whose value names no item of the shared-string table (not an index,
/// an index the table lacks, or no table at all) reads as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    /// An error ([`SheetsError::SharedStringIndex`], or the lookup's
    /// [`SheetsError::NoSharedString`]): ooxml-edit's `Worksheet._read`.
    Refused,
    /// No value, as the reader reads it (its `missing_string` issue): what an edit and a
    /// save's readback read, so a workbook opened with such a cell is still written
    /// (decision `xlsx-missing-string-no-value-2026-12-08`).
    NoValue,
}

/// What the cell `node` of the sheet `part` holds, its shared strings looked up with
/// `string`, as an edit reads it (ooxml-edit's `Worksheet._read`, a shared string the table
/// lacks read as no value: [`Missing::NoValue`]).
///
/// # Errors
/// `string`'s error other than [`SheetsError::NoSharedString`].
pub(crate) fn read_cell(
    node: &Element,
    part: &str,
    string: &dyn Fn(i64) -> Result<String, SheetsError>,
) -> Result<Option<Value>, SheetsError> {
    let kind = node.attribute(None, "t").unwrap_or("n");
    if kind == "inlineStr" {
        return Ok(child(node, "is").map(|item| Value::Text(item_text(item))));
    }
    let Some(text) = child(node, "v").and_then(leading_text) else {
        return Ok(None);
    };
    typed(kind, text, part, Missing::NoValue, string)
}

/// What a cell of the kind `kind` (its `t`) whose value is written `text` holds; `None` for
/// a shared string the table lacks read as [`Missing::NoValue`].
///
/// # Errors
/// With [`Missing::Refused`], a shared-string cell whose value is not an index, or
/// `string`'s error for one; otherwise `string`'s error other than
/// [`SheetsError::NoSharedString`].
pub(crate) fn typed(
    kind: &str,
    text: String,
    part: &str,
    missing: Missing,
    string: &dyn Fn(i64) -> Result<String, SheetsError>,
) -> Result<Option<Value>, SheetsError> {
    Ok(Some(match kind {
        "s" => match (py_int(&text), missing) {
            (None, Missing::NoValue) => return Ok(None),
            (None, Missing::Refused) => {
                return Err(SheetsError::SharedStringIndex {
                    part: part.to_owned(),
                    text,
                })
            }
            (Some(index), _) => match string(index) {
                Ok(found) => Value::Text(found),
                Err(SheetsError::NoSharedString(_)) if missing == Missing::NoValue => return Ok(None),
                Err(error) => return Err(error),
            },
        },
        "str" | "e" => Value::Text(text),
        "b" => Value::Bool(matches!(text.trim_matches(py_space), "1" | "true")),
        _ => number(text),
    }))
}

/// A numeric cell's value as Python's `float` reads it, whole when written without a point
/// or an exponent; the text itself when it is not a number.
fn number(text: String) -> Value {
    match py_float(&text) {
        None => Value::Text(text),
        Some(value) if value.is_finite() && value.fract() == 0.0 && !text.contains(['e', 'E', '.']) => {
            Value::Integer(value)
        }
        Some(value) => Value::Number(value),
    }
}
