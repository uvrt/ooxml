//! Owns: the Markdown of a derive's text values that came from one cell whose text is more
//! than its characters (xlsx-agent 0.1.43's `derive.field_markdowns` and
//! `dataset.FieldMarkdown`, round 48): bold, italic or struck runs, lines that are list items
//! ([`field_markdown`]), by (row, column) from 0 -- what a document writing that value as
//! blocks writes, so its lists and emphasis are kept.
//!
//! A value qualifies when it is text, of a `text` column, and came from one cell: a row's own
//! cell (a group of one row, a `first` of one), not a measure over several. From a table, the
//! cells named are those that could have Markdown (the workbook has rich text, or the value
//! has a line break or starts like a list item) and still hold the value's text, uncleaned;
//! from a dataset, the places its source holds Markdown for; from joined rows, the cell each
//! value names as its own (a left value's own cell, a joined value's first source), where
//! that is a sheet's cell, uncleaned (a dataset's value names none). Nothing is worked out
//! when the dataset is made: each value's Markdown is, when a tool asks for it, from the
//! workbook's version the derive read (or the source dataset's); a joined value's cells are
//! read then, once, in one pass per sheet.
//!
//! Must not: read cells when the dataset is made, beyond the ones the derive read.

use super::finish::Derived;
use super::rows::RowsTable;
use crate::call::BookCall;
use crate::markdown::{could_list, field_markdown};
use ooxml_sheets::address::{parse_address, Address};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::cells::{read_area, CellData, ReadSettings, TypedCell, ValueType};
use ooxml_sheets::source::TableCells;
use ooxml_sheets::{Area, Cell, Workbook};
use ooxml_tools::datasets::{Dataset, LazyMarkdown, Markdown};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Where a value's Markdown comes from.
enum Field {
    /// A workbook's cell, as the derive read it.
    Cell(Box<TypedCell>),
    /// A place in the source dataset's Markdown, (row, column) from 0.
    Via(usize, usize),
    /// A sheet's cell by its address (the index of its sheet in [`Fields::sheets`]), read
    /// when first asked for, holding the value's text.
    At(usize, Cell, String),
}

/// The Markdown of a derived dataset's values, worked out when asked for.
struct Fields {
    book: Option<Arc<Workbook>>,
    via: Option<Arc<Dataset>>,
    places: Vec<((usize, usize), Field)>,
    /// The sheets [`Field::At`] cells are on, and the settings they are read with.
    sheets: Vec<SheetEntry>,
    settings: Option<ReadSettings>,
    /// The [`Field::At`] cells, read once: by sheet and cell.
    read: OnceLock<HashMap<(usize, Cell), TypedCell>>,
}

impl Fields {
    /// Every [`Field::At`] cell, in one pass per sheet over the area they span (a read that
    /// fails gives none of that sheet's: Markdown is an aid).
    fn read_at(&self) -> HashMap<(usize, Cell), TypedCell> {
        let mut out = HashMap::new();
        let (Some(book), Some(settings)) = (self.book.as_ref(), self.settings.as_ref()) else {
            return out;
        };
        for (index, sheet) in self.sheets.iter().enumerate() {
            let cells: Vec<Cell> = self
                .places
                .iter()
                .filter_map(|(_, f)| match f {
                    Field::At(i, cell, _) if *i == index => Some(*cell),
                    _ => None,
                })
                .collect();
            let (Some(top), Some(left)) = (cells.iter().map(|c| c.row).min(), cells.iter().map(|c| c.column).min())
            else {
                continue;
            };
            let bottom = cells.iter().map(|c| c.row).max().unwrap_or(top);
            let right = cells.iter().map(|c| c.column).max().unwrap_or(left);
            let area = Area {
                first: Cell { row: top, column: left },
                last: Cell {
                    row: bottom,
                    column: right,
                },
            };
            let Ok(read) = read_area(book, sheet, area, settings) else {
                continue;
            };
            for (k, row) in read.rows.into_iter().enumerate() {
                for (c, cell) in row.into_iter().enumerate() {
                    let (Ok(k), Ok(c)) = (u32::try_from(k), u32::try_from(c)) else {
                        continue;
                    };
                    let at = Cell {
                        row: top + k,
                        column: left + c,
                    };
                    if let Some(cell) = cell.filter(|_| cells.contains(&at)) {
                        out.insert((index, at), cell);
                    }
                }
            }
        }
        out
    }
}

impl LazyMarkdown for Fields {
    fn places(&self) -> Vec<(usize, usize)> {
        self.places.iter().map(|(place, _)| *place).collect()
    }

    fn markdown(&self, row: usize, column: usize) -> Option<String> {
        let (_, field) = self.places.iter().find(|(place, _)| *place == (row, column))?;
        match field {
            Field::Cell(cell) => {
                // a read that fails gives the value's text (Markdown is an aid)
                let runs = self.book.as_ref()?.text_runs(cell).ok()?;
                field_markdown(&runs)
            }
            Field::Via(r, c) => self.via.as_ref()?.markdown()?.get(*r, *c),
            Field::At(sheet, at, text) => {
                let cell = self.read.get_or_init(|| self.read_at()).get(&(*sheet, *at))?;
                if cell.t != ValueType::Text || !matches!(&cell.v, CellData::Text(t) if t == text) {
                    return None; // changed since: the value is written as its text
                }
                let runs = self.book.as_ref()?.text_runs(cell).ok()?;
                field_markdown(&runs)
            }
        }
    }
}

/// The text values that may have Markdown: each place, and the column and one row (a
/// table's own, a dataset's position) its value came from.
fn candidates(derived: &Derived) -> impl Iterator<Item = ((usize, usize), &str, (u32, usize))> {
    derived.rows.iter().enumerate().flat_map(move |(i, row)| {
        row.iter().enumerate().filter_map(move |(k, value)| {
            let Value::String(text) = value else { return None };
            if text.is_empty() || derived.types.get(k) != Some(&"text") {
                return None;
            }
            let single = derived.single.get(i)?.get(k).copied().flatten()?;
            Some(((i, k), text.as_str(), single))
        })
    })
}

/// The Markdown of `derived`'s values from a table's `cells` (its first data row `top`), in
/// `book`; `None` when no value may have any.
pub(super) fn from_table(
    derived: &Derived,
    cells: &TableCells<'_>,
    top: u32,
    book: &Arc<Workbook>,
) -> Option<Markdown> {
    if cells.region.span.is_some() {
        return None; // a declared table read as one: 0.1 names no cell
    }
    from_cells(derived, cells, book, |row| {
        Some(usize::try_from(row.checked_sub(top)?).ok()? + 1)
    })
}

/// The Markdown of a rows table's values (a derive with `where` alone) from the table's
/// `cells`, each value's one its own cell's, by its position (0.1 names that cell by its
/// address: a declared table read as one too); `None` when no value may have any.
pub(super) fn from_rows(derived: &Derived, cells: &TableCells<'_>, book: &Arc<Workbook>) -> Option<Markdown> {
    from_cells(derived, cells, book, |position| usize::try_from(position).ok())
}

/// The Markdown of `derived`'s values from `cells`, each value's cell at the position
/// `position_of` its row.
fn from_cells(
    derived: &Derived,
    cells: &TableCells<'_>,
    book: &Arc<Workbook>,
    position_of: impl Fn(u32) -> Option<usize>,
) -> Option<Markdown> {
    let mut rich: Option<bool> = None;
    let mut places = Vec::new();
    for (place, text, (row, offset)) in candidates(derived) {
        if !could_list(text) && !*rich.get_or_insert_with(|| book.maybe_rich().unwrap_or(false)) {
            continue;
        }
        let Some(position) = position_of(row) else {
            continue;
        };
        let Some(cell) = cells.cell(position, offset) else {
            continue;
        };
        let same = matches!(&cell.v, CellData::Text(t) if t == text);
        if cell.t != ValueType::Text || !same || cells.cleaned(position, offset).is_some_and(|c| c.changed) {
            continue;
        }
        places.push((place, Field::Cell(Box::new(cell.into_owned()))));
    }
    made(Fields {
        book: Some(Arc::clone(book)),
        via: None,
        places,
        sheets: Vec::new(),
        settings: None,
        read: OnceLock::new(),
    })
}

/// The Markdown of joined rows' values (0.1's `field_markdowns` of a joined table): each
/// value's own cell, the address it is named by (`table`'s value's `a`), where that is a
/// sheet's cell in `call`'s workbook and the value was read uncleaned; a value named by a
/// dataset's address has none. `None` when no value may have any.
pub(super) fn from_joined(derived: &Derived, table: &RowsTable, call: Option<&BookCall<'_>>) -> Option<Markdown> {
    let call = call?;
    let mut rich: Option<bool> = None;
    let mut sheets: Vec<SheetEntry> = Vec::new();
    let mut places = Vec::new();
    for (place, text, (position, offset)) in candidates(derived) {
        let Some(read) = usize::try_from(position)
            .ok()
            .and_then(|p| table.rows.get(p.checked_sub(1)?))
            .and_then(|r| r.get(offset))
        else {
            continue;
        };
        let at = read.a();
        if at.is_empty() || at.starts_with("d:") || read.cleaned {
            continue;
        }
        let Ok(Address::Range(range)) = parse_address(at) else {
            continue;
        };
        if !could_list(text) && !*rich.get_or_insert_with(|| call.book.maybe_rich().unwrap_or(false)) {
            continue;
        }
        let Ok(sheet) = call.regions.cell_sheet(call.book, range.sheet()) else {
            continue;
        };
        let index = match sheets.iter().position(|s| s == sheet) {
            Some(index) => index,
            None => {
                sheets.push(sheet.clone());
                sheets.len() - 1
            }
        };
        places.push((place, Field::At(index, range.area().first, text.to_owned())));
    }
    made(Fields {
        book: Some(Arc::clone(call.book)),
        via: None,
        places,
        sheets,
        settings: Some(call.settings.clone()),
        read: OnceLock::new(),
    })
}

/// The Markdown of `derived`'s values from the dataset `source`: the places it holds Markdown
/// for; `None` when none of them is a value's.
pub(super) fn from_dataset(derived: &Derived, source: &Arc<Dataset>) -> Option<Markdown> {
    let held = source.markdown()?;
    let places = candidates(derived)
        .filter_map(|(place, _, (row, column))| {
            let at = usize::try_from(row).ok()?.checked_sub(1)?;
            held.contains(at, column).then_some((place, Field::Via(at, column)))
        })
        .collect();
    made(Fields {
        book: None,
        via: Some(Arc::clone(source)),
        places,
        sheets: Vec::new(),
        settings: None,
        read: OnceLock::new(),
    })
}

fn made(fields: Fields) -> Option<Markdown> {
    (!fields.places.is_empty()).then(|| Markdown::lazy(Arc::new(fields)))
}
