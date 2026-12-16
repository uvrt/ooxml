//! Owns: a row of cells written whole ([`SheetEdit::write_row`], phase 5 A3): where the sheet
//! holds no such row and its rows are staged, the row is made once with every cell in it,
//! each cell made whole (no row rebuilt a cell at a time, no reference read again); anything
//! else written a cell at a time by [`SheetEdit::write`], as before. The sheet, the shared
//! strings and the plain-write log end as the cells written one at a time leave them, byte
//! for byte.
//!
//! Must not: write a formula or rich text whole (those go a cell at a time), or put a cell
//! in a row the sheet holds.

use super::super::nodes::{element, text_element};
use super::super::strings::Strings;
use super::super::styles::StyleSheet;
use super::cells::{checked, CellWrite};
use super::SheetEdit;
use crate::address::column_letters;
use crate::{Cell, SheetsError};
use ooxml_xml::{Atom, Children, Element, Node};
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
        // the row's number written once for its cells' references
        let digits = row.to_string();
        for (column, value, style) in made {
            let cell = Cell { row, column: *column };
            let node = new_cell(&bare, (cell, &digits), value, style.unwrap_or(0), strings)?;
            self.string_cells += i64::from(node.attribute(None, "t") == Some("s"));
            filled.push((cell, !matches!(value, CellWrite::Blank), Arc::clone(&node)));
            nodes.push(Node::Element(node));
        }
        let written = bare.with_children(Children::from_vec(nodes));
        for (cell, filled, node) in &filled {
            // a cell made holds no formula before it: the cell itself stands for what was there
            self.note_plain(*cell, (*filled, true, false), node, &written, node);
        }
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

/// A new cell `cell` of the row `row` (its number written `digits`) holding `value`, with
/// the format `style` (0: none): as [`SheetEdit::write`] makes it, `r`, then `s`, then `t`,
/// then its value.
fn new_cell(
    row: &Element,
    (cell, digits): (Cell, &str),
    value: &CellWrite,
    style: u32,
    strings: &mut Option<Strings>,
) -> Result<Arc<Element>, SheetsError> {
    // what `cell.reference()` gives, the row's digits made once
    let mut reference = column_letters(cell.column)?;
    reference.push_str(digits);
    let style = (style != 0).then(|| style.to_string());
    let mut attributes = vec![("r", reference.as_str())];
    if let Some(style) = style.as_deref() {
        attributes.push(("s", style));
    }
    let value_node = |text: &str| -> Vec<Node> {
        vec![Node::Element(Arc::new(element(
            row,
            "v",
            &[],
            vec![Node::Text(Atom::from(text))],
        )))]
    };
    let node = match value {
        CellWrite::Bool(b) => {
            attributes.push(("t", "b"));
            element(row, "c", &attributes, value_node(if *b { "1" } else { "0" }))
        }
        CellWrite::Number(n) => element(row, "c", &attributes, value_node(&ooxml_base::pyfmt::number_text(*n))),
        CellWrite::Text(text) => match strings.as_mut() {
            Some(table) => {
                attributes.push(("t", "s"));
                let index = table.add(text).to_string();
                element(row, "c", &attributes, value_node(&index))
            }
            None => {
                attributes.push(("t", "inlineStr"));
                let inline = element(row, "is", &[], vec![Node::Element(Arc::new(text_element(row, text)))]);
                element(row, "c", &attributes, vec![Node::Element(Arc::new(inline))])
            }
        },
        // a blank given a format: the cell holds the format alone
        _ => element(row, "c", &attributes, Vec::new()),
    };
    Ok(Arc::new(node))
}

#[cfg(test)]
mod tests;
