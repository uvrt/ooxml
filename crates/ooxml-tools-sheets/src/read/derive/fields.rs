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
//! from a dataset, the places its source holds Markdown for. Nothing is worked out when the
//! dataset is made: each value's Markdown is, when a tool asks for it, from the workbook's
//! version the derive read (or the source dataset's).
//!
//! Must not: read cells when the dataset is made, beyond the ones the derive read.

use super::finish::Derived;
use crate::markdown::{could_list, field_markdown};
use ooxml_sheets::cells::{CellData, TypedCell, ValueType};
use ooxml_sheets::source::TableCells;
use ooxml_sheets::Workbook;
use ooxml_tools::datasets::{Dataset, LazyMarkdown, Markdown};
use serde_json::Value;
use std::sync::Arc;

/// Where a value's Markdown comes from.
enum Field {
    /// A workbook's cell, as the derive read it.
    Cell(Box<TypedCell>),
    /// A place in the source dataset's Markdown, (row, column) from 0.
    Via(usize, usize),
}

/// The Markdown of a derived dataset's values, worked out when asked for.
struct Fields {
    book: Option<Arc<Workbook>>,
    via: Option<Arc<Dataset>>,
    places: Vec<((usize, usize), Field)>,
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
        places.push((place, Field::Cell(Box::new(cell.clone()))));
    }
    made(Fields {
        book: Some(Arc::clone(book)),
        via: None,
        places,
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
    })
}

fn made(fields: Fields) -> Option<Markdown> {
    (!fields.places.is_empty()).then(|| Markdown::lazy(Arc::new(fields)))
}
