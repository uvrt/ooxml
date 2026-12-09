//! Owns: what refers to cells of a sheet by address (xlsx-agent 0.1.43's `edit/tables.py`,
//! `_totals_referenced` and `_reaches`), which a table's totals row moved down would leave
//! behind: whether a formula's text refers to any cells by address ([`by_address`]), and the
//! cells of every worksheet, and the defined names, whose formula reaches an area of a sheet
//! ([`referring`]). A whole column or row is never reached (a cell moved down its column stays
//! in it); a shared formula is taken to reach as far as its whole group (conservative).
//!
//! Must not: give a formula's text anywhere.

use super::reach::{references, Bound, Reference};
use crate::address::format_sheet;
use crate::book::SheetEntry;
use crate::cells::area_of;
use crate::items::{is, leading_text};
use crate::{Area, Cell, SheetsError, Workbook, MAX_COLUMN, MAX_ROW};
use ooxml_base::pystr::casefold;
use ooxml_xml::Element;

/// Whether the formula `text` refers to any cells by address (a reference, not a name or a
/// structured reference).
#[must_use]
pub fn by_address(text: &str) -> bool {
    references(text).iter().any(|r| matches!(r, Reference::Cells { .. }))
}

/// The cells of every worksheet (`Log!B3`, in the workbook's order, at most `limit`) whose
/// formula refers by address to a cell of `area` of `sheet`, then the defined names
/// (`name Rates`) whose formula does; a formula of `area`'s own cells is left out.
///
/// # Errors
/// A sheet part's XML error.
pub fn referring(book: &Workbook, sheet: &SheetEntry, area: Area, limit: usize) -> Result<Vec<String>, SheetsError> {
    let mut out = Vec::new();
    let package = book.package();
    for each in book.sheets() {
        let (Some(part), Some("worksheet")) = (each.part.as_deref(), each.kind.as_deref()) else {
            continue;
        };
        let Some(tree) = package.tree(part)? else { continue };
        let own = sheet.part.as_deref() == Some(part);
        let id = each.id.and_then(|id| u32::try_from(id).ok());
        let label = format_sheet(Some(&each.name), id).unwrap_or_else(|_| each.name.clone());
        let mut found = Vec::new();
        formulas(tree.root(), &mut found);
        for (formula, cell) in found {
            let Some(text) = leading_text(formula) else { continue };
            let at = cell.attribute(None, "r").unwrap_or_default();
            if own && !at.is_empty() && Cell::parse(at).is_ok_and(|c| area.contains(c)) {
                continue; // a cell of the area's own: read on its own
            }
            if reaches(&text, own, &sheet.name, area, spread(formula)) {
                out.push(if at.is_empty() {
                    label.clone()
                } else {
                    format!("{label}!{at}")
                });
                if out.len() >= limit {
                    return Ok(out);
                }
            }
        }
    }
    for name in book.defined_names()?.iter() {
        if !name.formula.is_empty() && reaches(&name.formula, false, &sheet.name, area, (0, 0)) {
            out.push(format!("name {}", name.name));
        }
    }
    Ok(out)
}

/// Every `f` element below `element` (lxml's `iter`), in document order, with the element
/// holding it (a cell).
fn formulas<'a>(element: &'a Element, out: &mut Vec<(&'a Element, &'a Element)>) {
    for child in element.child_elements() {
        if is(child, "f") {
            out.push((child, element));
        }
        formulas(child, out);
    }
}

/// How many rows and columns beyond its first cell a formula is filled: a shared formula's
/// group (its master's `ref`; the whole grid where that cannot be read), else none.
fn spread(formula: &Element) -> (u32, u32) {
    match (formula.attribute(None, "t"), formula.attribute(None, "ref")) {
        (Some("shared"), Some(group)) if !group.is_empty() => {
            area_of(group).map_or((MAX_ROW, MAX_COLUMN), |a| (a.rows() - 1, a.columns() - 1))
        }
        _ => (0, 0),
    }
}

/// Whether the formula `text` -- on the sheet named `sheet` when `own` -- refers by address to
/// a cell of `area` of that sheet, filled `spread` rows and columns beyond its first cell
/// (0.1's `_reaches`).
fn reaches(text: &str, own: bool, sheet: &str, area: Area, spread: (u32, u32)) -> bool {
    let folded = casefold(sheet);
    references(text).into_iter().any(|reference| {
        let Reference::Cells { sheets, first, last } = reference else {
            return false;
        };
        let on = match &sheets {
            None => own,
            Some(names) => names.iter().any(|n| casefold(n) == folded),
        };
        if !on || (first.row.is_none() && last.row.is_none()) {
            return false; // whole columns: a cell moved down its column stays in them
        }
        let (low_row, mut high_row) = ends(first.row, last.row, MAX_ROW);
        let (low_col, mut high_col) = ends(first.column, last.column, MAX_COLUMN);
        if moves(first, last, true) {
            high_row = high_row.saturating_add(spread.0);
        }
        if moves(first, last, false) {
            high_col = high_col.saturating_add(spread.1);
        }
        !(high_row < area.first.row
            || low_row > area.last.row
            || high_col < area.first.column
            || low_col > area.last.column)
    })
}

/// The lowest and highest line two ends of a reference reach (an end with none: from the
/// first line, or to `top`).
fn ends(a: Option<u32>, b: Option<u32>, top: u32) -> (u32, u32) {
    (
        a.unwrap_or(1).min(b.unwrap_or(1)),
        a.unwrap_or(top).max(b.unwrap_or(top)),
    )
}

/// Whether either end moves along rows (`rows`) or columns when the formula is filled.
fn moves(first: Bound, last: Bound, rows: bool) -> bool {
    if rows {
        first.row_moves || last.row_moves
    } else {
        first.column_moves || last.column_moves
    }
}

#[cfg(test)]
mod tests;
