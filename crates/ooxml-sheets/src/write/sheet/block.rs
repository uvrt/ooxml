//! Owns: a row of cells written whole ([`SheetEdit::write_row`], phase 5 A3): where the sheet
//! holds no such row and its rows are staged, the row is made once with every cell in it,
//! each cell made whole (no row rebuilt a cell at a time, no reference read again); anything
//! else written a cell at a time by [`SheetEdit::write`], as before. The sheet, the shared
//! strings and the plain-write log end as the cells written one at a time leave them, byte
//! for byte.
//!
//! Must not: write a formula or rich text whole (those go a cell at a time), or put a cell
//! in a row the sheet holds.

use super::super::nodes::{element, new_cell_element, text_element, value_element, CellType};
use super::super::strings::Strings;
use super::super::styles::StyleSheet;
use super::cells::{checked, CellWrite};
use super::SheetEdit;
use crate::address::push_column_letters;
use crate::{Cell, SheetsError};
use ooxml_base::pyfmt::write_number_text;
use ooxml_xml::{Children, Element, Node};
use std::fmt::Write as _;
use std::sync::Arc;

/// One cell of a row written whole: its column, its value, and the format it is given
/// (`None` keeps the cell's, which a new cell does not have).
pub type RowCell = (u32, CellWrite, Option<u32>);

impl SheetEdit {
    /// Write `cells` (in the order given) into row `row`; how many changed a cell. What
    /// [`SheetEdit::write`] of each cell in turn does: the row made whole where the sheet
    /// holds no row `row`, its rows are staged, the columns ascend and every value is a
    /// blank, text, a number or a boolean; else each cell written by itself.
    ///
    /// # Errors
    /// As [`SheetEdit::write`], for the first cell refused (nothing is kept then: the writer
    /// is dropped by its caller).
    pub(crate) fn write_row(
        &mut self,
        row: u32,
        cells: &[RowCell],
        strings: &mut Option<Strings>,
        styles: Option<&StyleSheet>,
    ) -> Result<usize, SheetsError> {
        if !self.whole_row(row, cells) {
            let mut changed = 0;
            for (column, value, style) in cells {
                let cell = Cell { row, column: *column };
                changed += usize::from(self.write(cell, value, *style, strings, styles)?);
            }
            return Ok(changed);
        }
        for (column, value, _) in cells {
            checked(Cell { row, column: *column }, value)?;
        }
        // a blank without a format makes no cell, and no row where it makes none
        let made: Vec<&RowCell> = cells
            .iter()
            .filter(|(_, value, style)| !(matches!(value, CellWrite::Blank) && style.unwrap_or(0) == 0))
            .collect();
        if made.is_empty() {
            return Ok(0);
        }
        let place = self.new_row(i64::from(row))?;
        let bare = self
            .row(place)
            .cloned()
            .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
        let mut nodes = Vec::with_capacity(made.len());
        let mut filled = Vec::with_capacity(made.len());
        // the row's number written once for its cells' references; one buffer for each
        // cell's reference and one for its value's text
        let digits = row.to_string();
        let mut scratch = Scratch::default();
        for (column, value, style) in made {
            let cell = Cell { row, column: *column };
            let (node, shared) = new_cell(&bare, (cell, &digits), value, style.unwrap_or(0), strings, &mut scratch)?;
            self.string_cells += i64::from(shared);
            filled.push((cell, !matches!(value, CellWrite::Blank), Arc::clone(&node)));
            nodes.push(Node::Element(node));
        }
        let written = bare.with_children(Children::from_vec(nodes));
        // a cell made holds no formula before it: the cell itself stands for what was there
        self.note_plain_row(&filled, &written);
        self.put_row(place, written);
        self.changed = true;
        Ok(filled.len())
    }

    /// Whether row `row` is written whole: staged rows, none numbered `row`, columns that
    /// ascend, and values of the kinds [`new_cell`] makes.
    fn whole_row(&self, row: u32, cells: &[RowCell]) -> bool {
        self.staged.is_some()
            && self.row_place(i64::from(row)).is_none()
            && cells.windows(2).all(|pair| matches!(pair, [a, b] if a.0 < b.0))
            && cells.iter().all(|(_, value, _)| {
                matches!(
                    value,
                    CellWrite::Blank | CellWrite::Text(_) | CellWrite::Number(_) | CellWrite::Bool(_)
                )
            })
    }
}

/// The text buffers a row's cells are written through: one allocation each per row, not
/// per cell.
#[derive(Default)]
struct Scratch {
    reference: String,
    value: String,
}

/// A new cell `cell` of the row `row` (its number written `digits`) holding `value`, with
/// the format `style` (0: none): as [`SheetEdit::write`] makes it, `r`, then `s`, then `t`,
/// then its value; and whether it is a shared string's.
fn new_cell(
    row: &Element,
    (cell, digits): (Cell, &str),
    value: &CellWrite,
    style: u32,
    strings: &mut Option<Strings>,
    scratch: &mut Scratch,
) -> Result<(Arc<Element>, bool), SheetsError> {
    // what `cell.reference()` gives, the row's digits made once
    let reference = &mut scratch.reference;
    reference.clear();
    push_column_letters(reference, cell.column)?;
    reference.push_str(digits);
    let text = &mut scratch.value;
    text.clear();
    let (kind, content) = match value {
        CellWrite::Bool(b) => (CellType::Bool, Some(value_element(row, if *b { "1" } else { "0" }))),
        CellWrite::Number(n) => {
            write_number_text(text, *n);
            (CellType::Number, Some(value_element(row, text)))
        }
        CellWrite::Text(given) => match strings.as_mut() {
            Some(table) => {
                let _ = write!(text, "{}", table.add(given));
                (CellType::Shared, Some(value_element(row, text)))
            }
            None => {
                let inline = element(row, "is", &[], vec![Node::Element(Arc::new(text_element(row, given)))]);
                (CellType::Inline, Some(Arc::new(inline)))
            }
        },
        // a blank given a format: the cell holds the format alone
        _ => (CellType::Number, None),
    };
    let shared = matches!(kind, CellType::Shared);
    let content = content.map_or_else(Children::empty, |node| Children::one(Node::Element(node)));
    Ok((
        Arc::new(new_cell_element(row, reference, style, &kind, content)),
        shared,
    ))
}

#[cfg(test)]
mod tests;
