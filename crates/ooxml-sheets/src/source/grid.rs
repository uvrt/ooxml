//! Owns: a table's data cells read in one pass of each sheet they lie on ([`Grid`]), as 0.1's
//! reader gave them to `table_dataset`: an Excel table's or a declared table's rectangle; a
//! declared table over several sheets ([`Span`]) run by run, its hidden columns left out
//! and a field derived from another reading that column's cells again; and each declared
//! column's rules applied to its data cells ([`crate::clean`], 0.1's `Span.read` with
//! `clean_value`). Formula values are the saved ones: a reader sees them through
//! [`super::served`].
//!
//! Must not: change a cell, or clean a header or a key (the declaration refuses a key's
//! rules).

use super::{key_text, Region, SourceError, Span};
use crate::cells::{read_area, CellData, ReadSettings, SharedGroups, TypedCell, ValueType};
use crate::clean::{Cleaned, Rules};
use crate::config::CleanOn;
use crate::{Area, Cell, Workbook};
use ooxml_numfmt::CellFormat;
use std::collections::HashMap;

/// What a column's rules made of one value: its cleaned value (`None`: blank), whether a
/// rule changed it (a split's one item, the text as it was, is a list all the same),
/// whether its text held the extract's label but no value ([`crate::clean::UNMATCHED`]),
/// and whether it is a number whose shown text is not measured (0.1's
/// `unmeasured_format`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanedCell {
    pub(super) value: Option<Cleaned>,
    pub(super) changed: bool,
    pub(super) unmatched: bool,
    pub(super) unmeasured: bool,
}

/// The data rows of a table: a cell (or `None`) per column, and the values its rules
/// changed.
pub(super) struct Grid {
    rows: Vec<Vec<Option<TypedCell>>>,
    /// By position (from 1) and column offset (from 0).
    cleaned: HashMap<(usize, usize), CleanedCell>,
    /// Each column's rules, by its offset.
    rules: Vec<Option<Rules>>,
    /// Whether each column has a formula cell with no saved value a read keeps.
    pub(super) asks: Vec<bool>,
    /// The shared formula groups the pass over its rows passed.
    groups: SharedGroups,
}

impl Grid {
    /// No rows.
    pub(super) fn empty() -> Grid {
        Grid {
            rows: Vec::new(),
            cleaned: HashMap::new(),
            rules: Vec::new(),
            asks: Vec::new(),
            groups: SharedGroups::new(),
        }
    }

    /// `region`'s data cells, read with `settings`; a declared column's rules applied.
    pub(super) fn read(workbook: &Workbook, region: &Region, settings: &ReadSettings) -> Result<Grid, SourceError> {
        let Some(data) = region.data() else {
            return Ok(Grid::empty());
        };
        let width = usize::try_from(data.last.column - data.first.column + 1).unwrap_or(0);
        let height = region.rows();
        let mut rows: Vec<Vec<Option<TypedCell>>> = (0..height).map(|_| vec![None; width]).collect();
        let groups = match &region.span {
            None => read_rectangle(workbook, &region.sheet, data, settings, &mut rows)?,
            Some(span) => {
                // Known limit (e2b-2c): a declared table over several sheets keeps no shared
                // formula groups, so `xlsx_read`'s `formula_withheld` judges each of its
                // shared formula cells by the cell's own text at the cell, not by its group's
                // first text over the range the group fills, as 0.1 did.
                read_span(workbook, span, data, settings, &mut rows)?;
                SharedGroups::new()
            }
        };
        fill(&mut rows, &region.fills, data);
        let mut grid = Grid {
            asks: super::served::asking(&rows, width),
            rows,
            cleaned: HashMap::new(),
            rules: Vec::new(),
            groups,
        };
        if let Some(span) = &region.span {
            grid.clean(span, workbook, settings)?;
        }
        Ok(grid)
    }

    /// The shared formula groups the pass over its rows passed (none for a table over
    /// several sheets).
    pub(super) fn groups(&self) -> &SharedGroups {
        &self.groups
    }

    /// The cell at `position` (from 1) and `offset` (from 0).
    pub(super) fn cell(&self, position: usize, offset: usize) -> Option<&TypedCell> {
        self.rows.get(position.checked_sub(1)?)?.get(offset)?.as_ref()
    }

    /// The key the value at `position` and `offset` is, as read: a cleaned value's text (a
    /// list or a blank is none), else its cell's ([`key_text`]).
    pub(super) fn key(&self, position: usize, offset: usize) -> Option<String> {
        match self.cleaned(position, offset) {
            Some(CleanedCell {
                value: Some(Cleaned::Text(text)),
                ..
            }) => Some(text.clone()),
            Some(_) => None,
            None => key_text(self.cell(position, offset)),
        }
    }

    /// What the rules made of the value at `position` and `offset`, when they changed it or
    /// made it a list.
    pub(super) fn cleaned(&self, position: usize, offset: usize) -> Option<&CleanedCell> {
        self.cleaned.get(&(position, offset))
    }

    /// Each column's rules applied to its cells: text, or (`on` `shown`) a number or percent
    /// as the text Excel shows it, which is then always cleaned.
    fn clean(&mut self, span: &Span, workbook: &Workbook, settings: &ReadSettings) -> Result<(), SourceError> {
        let date1904 = workbook.date1904();
        for (offset, clean) in span.clean.iter().enumerate() {
            let Some(clean) = clean else { continue };
            let rules = Rules::compile(clean).map_err(|e| SourceError::unreadable(e.message))?;
            for (index, row) in self.rows.iter().enumerate() {
                let Some(cell) = row.get(offset).and_then(Option::as_ref) else {
                    continue;
                };
                if let Some(cleaned) = clean_cell(&rules, cell, (workbook, date1904), settings) {
                    self.cleaned.insert((index + 1, offset), cleaned);
                }
            }
            self.rules.resize_with(offset, || None);
            self.rules.push(Some(rules));
        }
        Ok(())
    }

    /// What the rules of the column `offset` make of `cell`, one of its cells with another
    /// value, as [`Grid::cleaned`] gives it.
    pub(super) fn clean_as(
        &self,
        offset: usize,
        cell: &TypedCell,
        (workbook, settings): (&Workbook, &ReadSettings),
    ) -> Option<CleanedCell> {
        let rules = self.rules.get(offset)?.as_ref()?;
        clean_cell(rules, cell, (workbook, workbook.date1904()), settings)
    }
}

/// What `rules` make of `cell`, when they change it or make it a list (0.1's `clean_value`
/// and `shown`: the text shown redacted as the workbook's texts are).
fn clean_cell(
    rules: &Rules,
    cell: &TypedCell,
    (workbook, date1904): (&Workbook, bool),
    settings: &ReadSettings,
) -> Option<CleanedCell> {
    let outcome = match (cell.t, &cell.v) {
        (ValueType::Number | ValueType::Percent, _) if rules.on == CleanOn::Shown => {
            let shown = cell
                .shown_value()
                .and_then(|v| CellFormat::new(cell.format.as_deref(), &settings.locale).text(v, date1904));
            let Some(text) = shown else {
                return Some(CleanedCell {
                    value: None,
                    changed: true,
                    unmatched: false,
                    unmeasured: true,
                });
            };
            // A number read as its shown text is cleaned whatever the rules do.
            crate::clean::Outcome {
                changed: true,
                ..rules.read(&workbook.redacted(&text))
            }
        }
        (ValueType::Text, CellData::Text(text)) => {
            let outcome = rules.read(text);
            if !outcome.changed && !matches!(outcome.value, Some(Cleaned::List(_))) {
                return None;
            }
            outcome
        }
        _ => return None,
    };
    Some(CleanedCell {
        unmeasured: false,
        unmatched: outcome.unmatched && outcome.value.is_none(),
        changed: outcome.changed,
        value: outcome.value,
    })
}

/// The cells of `data` on `sheet`, in one pass.
fn read_rectangle(
    workbook: &Workbook,
    sheet: &str,
    data: Area,
    settings: &ReadSettings,
    rows: &mut [Vec<Option<TypedCell>>],
) -> Result<SharedGroups, SourceError> {
    let Some(entry) = workbook.sheets().iter().find(|s| s.name == sheet) else {
        return Ok(SharedGroups::new());
    };
    let mut read = read_area(workbook, entry, data, settings)?;
    let groups = std::mem::take(&mut read.groups);
    for (slots, read) in rows.iter_mut().zip(read.hidden_filled()) {
        *slots = read;
    }
    Ok(groups)
}

/// The cells of a span's own data rows `data`, sheet by sheet: each own column its sheet
/// column's cell (a derived field's the column it reads), a cell the sheet does not store
/// blank and hidden where its sheet, row or column is (as [`read_rectangle`] gives it); a
/// hidden column read by none.
fn read_span(
    workbook: &Workbook,
    span: &Span,
    data: Area,
    settings: &ReadSettings,
    rows: &mut [Vec<Option<TypedCell>>],
) -> Result<(), SourceError> {
    let mut own: HashMap<u32, Vec<usize>> = HashMap::new();
    for (offset, column) in span.columns.iter().enumerate() {
        own.entry(*column).or_default().push(offset);
    }
    let (Some(left), Some(right)) = (own.keys().min().copied(), own.keys().max().copied()) else {
        return Ok(());
    };
    for run in span.runs(data.first.row, data.last.row) {
        let Some(part) = span.parts.get(run.part) else { continue };
        let Some(entry) = workbook.sheets().iter().find(|s| s.name == part.sheet) else {
            continue;
        };
        let area = Area {
            first: Cell {
                row: run.top,
                column: left,
            },
            last: Cell {
                row: run.bottom,
                column: right,
            },
        };
        let read = read_area(workbook, entry, area, settings)?;
        for (cells, row) in read.hidden_filled().into_iter().zip(run.top..) {
            let index = usize::try_from(run.first + (row - run.top) - data.first.row).unwrap_or(usize::MAX);
            let Some(slots) = rows.get_mut(index) else { continue };
            for cell in cells.into_iter().flatten() {
                for offset in own.get(&cell.cell.column).into_iter().flatten() {
                    if let Some(slot) = slots.get_mut(*offset) {
                        *slot = Some(cell.clone());
                    }
                }
            }
        }
    }
    Ok(())
}

/// Each cell of a merged area of `fills` but its first, blank and no formula, given the
/// first's value at its own place, as 0.1's reading of a detected region gives it.
fn fill(rows: &mut [Vec<Option<TypedCell>>], fills: &[Area], data: Area) {
    for merge in fills {
        let (Some(k), Some(column)) = (
            merge
                .first
                .row
                .checked_sub(data.first.row)
                .and_then(|k| usize::try_from(k).ok()),
            merge
                .first
                .column
                .checked_sub(data.first.column)
                .and_then(|c| usize::try_from(c).ok()),
        ) else {
            continue;
        };
        let Some(first) = rows.get(k).and_then(|r| r.get(column)).cloned().flatten() else {
            continue;
        };
        let sheet = first.address.rsplit_once('!').map_or("", |(sheet, _)| sheet).to_owned();
        let end = usize::try_from(merge.last.row - data.first.row).unwrap_or(0);
        for (offset, row) in rows.iter_mut().enumerate().take(end + 1).skip(k + 1) {
            let Some(slot) = row.get_mut(column) else { continue };
            let open = slot
                .as_ref()
                .is_none_or(|c| c.t == ValueType::Blank && c.formula.is_none());
            if !open {
                continue;
            }
            let at = crate::Cell {
                row: data.first.row + u32::try_from(offset).unwrap_or(0),
                column: merge.first.column,
            };
            *slot = Some(TypedCell {
                cell: at,
                address: crate::address::format_cell(&sheet, at.row, at.column),
                hidden: slot.as_ref().is_some_and(|c| c.hidden),
                formula: None,
                filled: None, // it has its first's value, whatever that has
                ..first.clone()
            });
        }
    }
}
