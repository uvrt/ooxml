//! Owns: a sheet's cells as stored, for two workbooks compared cell by cell (xlsx-agent
//! 0.1.43's `integrity._cells`): each cell that holds a value or a formula, by its place, with
//! its formula as the file stores it ([`Stored`]: a shared group's member by its group's text
//! and its place in the group, an array's or data table's other cells as the block's) and its
//! value untyped ([`StoredValue`]: text, whichever form stores it, as stored before any
//! redaction); and the sheet's structure the same pass meets ([`SheetStructure`]).
//!
//! Must not: type a value by its format, evaluate a formula, or give a cell's content in a
//! message.

use super::area_of;
use super::structure::SheetStructure;
use super::EDITED;
use super::{CellData, TypedCell, ValueType};
use crate::book::{decode_xstring, Cache, SharedStrings, SheetEntry};
use crate::calculated::Serving;
use crate::store::{CellRef, FormulaKind, FormulaRef, Item, Kind};
use crate::{Area, Cell, SheetsError, Workbook};
use ooxml_base::pystr::{py_float, py_int, py_space};
use std::collections::{BTreeMap, HashMap};

/// A cell's formula as the file stores it.
#[derive(Debug, Clone, PartialEq)]
pub enum Stored {
    /// A formula of its own, or a shared group's first cell: its text.
    Normal(String),
    /// A shared group's other cell: the group's text, and its rows and columns from the
    /// group's first cell.
    Member {
        /// The group's first cell's text.
        text: String,
        /// Rows from the group's first cell.
        rows: i64,
        /// Columns from the group's first cell.
        columns: i64,
    },
    /// An array formula: its text and the range it fills (`ref`, in capitals).
    Array {
        /// Its text.
        text: String,
        /// Its `ref`.
        reference: String,
    },
    /// A data table: its range, its `r1`, `r2`, `dt2D`, `dtr`, `del1` and `del2`, its text.
    DataTable {
        /// Its `ref`.
        reference: String,
        /// Its attributes (`None`: not given).
        attributes: Vec<Option<String>>,
        /// Its text.
        text: String,
    },
    /// A value inside an array's or data table's range, other than its first cell: the
    /// block's `ref`.
    Block(String),
    /// A shared group's member whose group has no first cell: its `si`.
    Shared(String),
}

/// A cell's value as stored, untyped.
#[derive(Debug, Clone, PartialEq)]
pub enum StoredValue {
    /// Text: a shared string, an inline string or a `str` cell's.
    Text(String),
    /// A number.
    Number(f64),
    /// A boolean, as written (trimmed).
    Bool(String),
    /// An error, as written (trimmed).
    Error(String),
    /// An ISO 8601 date, as written (trimmed).
    Date(String),
    /// A value that cannot be read as its kind says: its text.
    Bad(String),
}

impl StoredValue {
    /// The value of `cell` as a file stores it, whatever its format; `None` for a blank.
    #[must_use]
    pub fn of(cell: &TypedCell) -> Option<StoredValue> {
        Some(match (&cell.v, cell.serial) {
            (_, Some(serial)) => StoredValue::Number(serial),
            (CellData::Blank, _) => return None,
            #[allow(clippy::cast_precision_loss)] // as a stored number is read
            (CellData::Integer(n), _) => StoredValue::Number(*n as f64),
            (CellData::Float(n), _) => StoredValue::Number(*n),
            (CellData::Bool(b), _) => StoredValue::Bool(u8::from(*b).to_string()),
            (CellData::Text(code), _) if cell.t == ValueType::Error => StoredValue::Error(code.clone()),
            (CellData::Text(text), _) => StoredValue::Text(text.clone()),
        })
    }
}

/// A cell that holds a value or a formula: its formula as stored (`None`: no formula) and its
/// value (a formula's cached one; `None`: none).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredCell {
    /// Its formula.
    pub formula: Option<Stored>,
    /// Its value.
    pub value: Option<StoredValue>,
    /// What a formula's value is worth (`None`: a cell with no formula of its own, unless the
    /// value of the block that fills it is taken out).
    pub cache: Option<Cache>,
    /// The first cell of the block that fills it, where an edit may have outdated its value.
    pub filled: Option<Cell>,
}

/// A sheet as stored: every cell that holds a value or a formula, by its row and column, and
/// what the same pass met of its structure.
#[derive(Debug, Clone, Default)]
pub struct StoredSheet {
    /// The cells.
    pub cells: BTreeMap<(u32, u32), StoredCell>,
    /// Its merges, data validations and conditional formats.
    pub structure: SheetStructure,
    /// Whether a formula among them asks for its calculated value ([`Serving::calculates`]), or
    /// a block fills some.
    pub asks: bool,
}

/// `sheet` as stored (see the module's notes); empty for a sheet without a part.
///
/// # Errors
/// The sheet's or the shared strings' XML error.
pub fn stored_sheet(workbook: &Workbook, sheet: &SheetEntry) -> Result<StoredSheet, SheetsError> {
    let mut found = StoredSheet::default();
    let Some(part) = sheet.part.as_deref() else {
        return Ok(found);
    };
    let Some(store) = workbook.store(part)? else {
        return Ok(found);
    };
    let strings = workbook.strings_as_stored()?;
    let worth = workbook.calculation().cache();
    let mut forms = Forms::default();
    let (out, structure, asks) = (&mut found.cells, &mut found.structure, &mut found.asks);
    store.items_from(0, true, &mut |item| {
        let view = match item {
            Item::Row(view) => view,
            Item::Other(element) => {
                structure.note(element);
                return true;
            }
        };
        for node in view.cells() {
            if node.off_grid() {
                continue;
            }
            let at = (node.row(view.entry), node.column());
            let value = value(&node, &strings);
            let Some(f) = node.formula() else {
                if value.is_some() {
                    let cell = StoredCell {
                        formula: None,
                        value,
                        cache: None,
                        filled: None,
                    };
                    out.insert(at, cell);
                }
                continue;
            };
            let formula = forms.formula(&f, at);
            let cache = if value.is_some() {
                worth.of(f.marked())
            } else {
                Cache::Absent
            };
            *asks |= Serving::calculates(cache);
            out.insert(
                at,
                StoredCell {
                    formula: Some(formula),
                    cache: Some(cache),
                    value,
                    filled: None,
                },
            );
        }
        true
    })?;
    for (row, column, group) in forms.members {
        if let (Some((first_row, first_column, text)), Some(cell)) =
            (forms.groups.get(&group), out.get_mut(&(row, column)))
        {
            cell.formula = Some(Stored::Member {
                text: text.clone(),
                rows: i64::from(row) - i64::from(*first_row),
                columns: i64::from(column) - i64::from(*first_column),
            });
        }
    }
    for (block, anchor, reference) in forms.blocks {
        let inside = out.range_mut((block.first.row, 0)..=(block.last.row, u32::MAX));
        for (at, cell) in inside {
            if (block.first.column..=block.last.column).contains(&at.1) && *at != anchor && cell.formula.is_none() {
                cell.formula = Some(Stored::Block(reference.clone()));
                cell.filled = (worth == EDITED).then_some(block.first);
                found.asks |= cell.filled.is_some();
            }
        }
    }
    Ok(found)
}

/// What a pass meets of the formulas that reach beyond their cell.
#[derive(Default)]
struct Forms {
    /// Each shared group's first cell and text, by `si` (the first met).
    groups: HashMap<String, (u32, u32, String)>,
    /// Each shared group's other cells, with their `si`.
    members: Vec<(u32, u32, String)>,
    /// Each array's and data table's range, first cell and `ref`.
    blocks: Vec<(Area, (u32, u32), String)>,
}

impl Forms {
    /// The formula `f` of the cell `at` as stored, its group or block noted.
    fn formula(&mut self, f: &FormulaRef<'_>, at: (u32, u32)) -> Stored {
        let text = f.text().unwrap_or_default().to_owned();
        match f.kind() {
            FormulaKind::Shared => {
                let group = f.group().unwrap_or_default().to_owned();
                if text.is_empty() {
                    self.members.push((at.0, at.1, group.clone()));
                    Stored::Shared(group)
                } else {
                    self.groups.entry(group).or_insert((at.0, at.1, text.clone()));
                    Stored::Normal(text)
                }
            }
            FormulaKind::Array | FormulaKind::DataTable => {
                let reference = f.reference().unwrap_or_default().to_uppercase();
                if let Some(block) = area_of(&reference) {
                    self.blocks.push((block, at, reference.clone()));
                }
                if f.kind() == FormulaKind::Array {
                    Stored::Array { text, reference }
                } else {
                    let attributes = f.table().into_iter().map(|a| a.map(str::to_owned)).collect();
                    Stored::DataTable {
                        reference,
                        attributes,
                        text,
                    }
                }
            }
            FormulaKind::Normal => Stored::Normal(text),
        }
    }
}

/// A cell's value as stored (0.1's `integrity._value`).
fn value(node: &CellRef<'_>, strings: &SharedStrings) -> Option<StoredValue> {
    let v = node.v();
    if node.kind() == Kind::Inline {
        if let Some(item) = node.is() {
            return Some(StoredValue::Text(decode_xstring(item)));
        }
        return v.map(|v| StoredValue::Text(v.to_owned()));
    }
    let v = v?;
    let trimmed = || v.trim_matches(py_space).to_owned();
    Some(match node.kind() {
        Kind::Shared => py_int(v)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| strings.get(i))
            .map_or_else(
                || StoredValue::Bad(v.to_owned()),
                |text| StoredValue::Text(text.to_owned()),
            ),
        Kind::Str | Kind::Inline => StoredValue::Text(v.to_owned()),
        Kind::Bool => StoredValue::Bool(trimmed()),
        Kind::Error => StoredValue::Error(trimmed()),
        Kind::Date => StoredValue::Date(trimmed()),
        Kind::Number => {
            if v.trim_matches(py_space).is_empty() {
                return None;
            }
            py_float(v).map_or_else(|| StoredValue::Bad(v.to_owned()), StoredValue::Number)
        }
    })
}
