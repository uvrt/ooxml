//! Owns: what a whole pass finds of a sheet ([`SheetFacts`]: its used range, merged areas,
//! array blocks, rules, protection...) found without typing a cell ([`sheet_facts`]), equal to
//! what [`super::read_cells`] finds: the root's other children noted as a pass notes them, and
//! of each cell only what the facts ask -- whether it holds a value or a formula
//! ([`super::holds_value`]), an array formula's block, a shared string the table lacks. The
//! part is read by one streamed scan of its own ([`crate::store::facts`]): no row is kept, and
//! the sheet's store is read no further than its readers ask (round 69, PR4).
//!
//! Must not: type a value, or keep a cell.

use super::{area_of, format_language, holds_value, note_fact, shared_text, ReadSettings, SheetFacts};
use crate::book::SheetEntry;
use crate::store::{FormulaKind, Item, Kind};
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
    let mut facts = SheetFacts::default();
    let Some(part) = sheet.part.as_deref().filter(|p| workbook.package().has_part(p)) else {
        return Ok(facts);
    };
    // what a typing pass reads before the sheet, refused as it refuses it
    let strings = workbook.strings()?;
    workbook.styles(format_language(&settings.locale.language))?;
    let Some(source) = workbook.package().reader(part)? else {
        return Ok(facts);
    };
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    let mut arrays = Vec::new();
    let mut missing = false;
    crate::store::facts::scan(part, source, workbook.xml_limits(), &mut |item| match item {
        Item::Other(element) => note_fact(element, &mut facts),
        Item::Row(view) => {
            for node in view.cells().filter(|n| !n.off_grid()) {
                let (row, column) = (node.row(view.entry), node.column());
                let formula = node.formula();
                if let Some(f) = formula.filter(|f| f.kind() == FormulaKind::Array) {
                    let written = f.reference().filter(|r| !r.is_empty()).map_or_else(
                        || crate::address::column_letters(column).unwrap_or_default() + &row.to_string(),
                        str::to_owned,
                    );
                    if let Some(block) = area_of(&written) {
                        arrays.push(block);
                    }
                }
                if node.kind() == Kind::Shared && shared_text(node.v(), &strings).is_none() {
                    missing = true;
                }
                if formula.is_some() || holds_value(node, &strings) {
                    bounds = Some(match bounds {
                        None => (row, column, row, column),
                        Some((t, l, b, r)) => (t.min(row), l.min(column), b.max(row), r.max(column)),
                    });
                }
            }
        }
    })?;
    facts.arrays = arrays;
    facts.strings_missing = missing;
    facts.used = bounds.map(|(top, left, bottom, right)| Area {
        first: Cell { row: top, column: left },
        last: Cell {
            row: bottom,
            column: right,
        },
    });
    Ok(facts)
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
