//! Owns: what a whole pass finds of a sheet ([`SheetFacts`]: its used range, merged areas,
//! array blocks, rules, protection...) found without typing a cell ([`sheet_facts`]), equal to
//! what [`super::read_cells`] finds: the root's other children noted as a pass notes them, and
//! of each cell only what the facts ask -- whether it holds a value or a formula
//! ([`super::holds`]), an array formula's block, a shared string the table lacks. The
//! part is read by one streamed scan of its own ([`crate::store::facts`]): no row is kept, and
//! the sheet's store is read no further than its readers ask (round 69, PR4).
//!
//! Must not: type a value, or keep a cell.

use super::{area_of, holds, note_fact, shared_text, BuiltinFormats, ReadSettings, SheetFacts};
use crate::book::SheetEntry;
use crate::store::facts::Fact;
use crate::store::rows::SheetRows;
use crate::store::{FormulaKind, Kind};
use crate::{Area, Cell, SheetsError, Workbook};

/// What a whole pass over `sheet` with `settings` finds of it ([`super::read_cells`]'s facts),
/// found by one scan that types no cell.
///
/// # Errors
/// The sheet's, the shared strings' or the styles' XML error, as a typing pass meets it
/// (the sheet's node limit counted per chunk of rows: [`crate::store::facts`]).
pub(crate) fn sheet_facts(
    workbook: &Workbook,
    sheet: &SheetEntry,
    settings: &ReadSettings,
) -> Result<SheetFacts, SheetsError> {
    let Some(part) = sheet.part.as_deref().filter(|p| workbook.package().has_part(p)) else {
        return Ok(SheetFacts::default());
    };
    let strings = before_the_sheet(workbook, settings)?;
    let Some(source) = workbook.package().reader(part)? else {
        return Ok(SheetFacts::default());
    };
    let mut found = Noted::default();
    crate::store::facts::scan(part, source, workbook.xml_limits(), &mut |fact| {
        found.note(fact, &strings)
    })?;
    Ok(found.facts())
}

/// [`sheet_facts`], and the sheet's rows as a writer holds them, by the one pass over the
/// sheet part `part` of `package` (the workbook's version of it); `None` where that pass does
/// not read the rows ([`crate::store::rows::SheetRows::with_facts`]): nothing read.
///
/// # Errors
/// As [`sheet_facts`].
pub(crate) fn sheet_facts_and_rows(
    workbook: &Workbook,
    settings: &ReadSettings,
    package: &ooxml_opc::Package,
    part: &str,
) -> Result<Option<(SheetFacts, RowsFound)>, SheetsError> {
    let strings = before_the_sheet(workbook, settings)?;
    let mut found = Noted::default();
    let rows = SheetRows::with_facts(package, part, &mut |fact| found.note(fact, &strings))?;
    Ok(rows.map(|rows| (found.facts(), rows)))
}

/// The rows a pass found, or why the sheet is a tree.
pub(crate) type RowsFound = Result<SheetRows, crate::store::rows::TreeReason>;

/// What a typing pass reads before the sheet, refused as it refuses it: the shared strings.
fn before_the_sheet(
    workbook: &Workbook,
    settings: &ReadSettings,
) -> Result<std::sync::Arc<crate::book::SharedStrings>, SheetsError> {
    let strings = workbook.strings()?;
    workbook.styles(BuiltinFormats::for_locale(&settings.locale))?;
    Ok(strings)
}

/// The facts noted so far, fact by fact.
#[derive(Default)]
struct Noted {
    facts: SheetFacts,
    bounds: Option<(u32, u32, u32, u32)>,
    arrays: Vec<Area>,
    missing: bool,
}

impl Noted {
    fn note(&mut self, fact: Fact<'_>, strings: &crate::book::SharedStrings) {
        match fact {
            Fact::Other(element) => note_fact(element, &mut self.facts),
            Fact::Cell(cell) if cell.off_grid => {}
            Fact::Cell(cell) => {
                let (row, column) = (cell.row, cell.column);
                if let Some((FormulaKind::Array, reference)) = cell.formula {
                    let written = reference.filter(|r| !r.is_empty()).map_or_else(
                        || crate::address::column_letters(column).unwrap_or_default() + &row.to_string(),
                        str::to_owned,
                    );
                    if let Some(block) = area_of(&written) {
                        self.arrays.push(block);
                    }
                }
                if cell.kind == Kind::Shared && shared_text(cell.v, strings).is_none() {
                    self.missing = true;
                }
                if cell.formula.is_some() || holds(cell.kind, cell.v, cell.is, strings) {
                    self.bounds = Some(match self.bounds {
                        None => (row, column, row, column),
                        Some((t, l, b, r)) => (t.min(row), l.min(column), b.max(row), r.max(column)),
                    });
                }
            }
        }
    }

    fn facts(self) -> SheetFacts {
        let mut facts = self.facts;
        facts.arrays = self.arrays;
        facts.strings_missing = self.missing;
        facts.used = self.bounds.map(|(top, left, bottom, right)| Area {
            first: Cell { row: top, column: left },
            last: Cell {
                row: bottom,
                column: right,
            },
        });
        facts
    }
}

impl SheetFacts {
    /// The bytes it holds, about: what a cache keeping it charges.
    pub(crate) fn held_bytes(&self) -> usize {
        use std::mem::size_of;
        let text = |t: &Option<String>| t.as_ref().map_or(0, String::capacity);
        size_of::<SheetFacts>()
            + (self.merges.capacity() + self.arrays.capacity()) * size_of::<Area>()
            + text(&self.dimension)
            + self
                .hyperlinks
                .iter()
                .map(|h| size_of::<super::Hyperlink>() + text(&h.rel_id) + text(&h.location))
                .sum::<usize>()
            + self
                .validations
                .iter()
                .map(|v| {
                    size_of::<super::Validation>()
                        + v.kind.capacity()
                        + v.areas.capacity() * size_of::<Area>()
                        + text(&v.formula1)
                        + text(&v.formula2)
                        + text(&v.operator)
                        + v.sqref.capacity()
                })
                .sum::<usize>()
            + self.allowed.capacity() * size_of::<crate::protection::Allowance>()
            + self
                .widths
                .iter()
                .map(|w| size_of::<super::ColumnWidth>() + w.width.capacity())
                .sum::<usize>()
    }
}

#[cfg(test)]
mod tests;
