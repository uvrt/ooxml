//! Owns: a whole sheet's cells read once, typed, a window of rows at a time, without the
//! sheet's store ([`SheetReader`], round 71: the workbook stream): the part walked by the one
//! store-less walker ([`crate::store::alone`]), each window's rows typed by the pass every
//! reader types with, then let go; the root's other children handed as the file places them
//! (a `dimension` and the `cols` before the rows, the merged areas after).
//!
//! Must not: keep a window's rows after it is handed, or read the sheet's store.

use super::super::{Pass, ReadSettings, SheetFacts, TypedCell};
use crate::book::SheetEntry;
use crate::store::alone::{RowWindows, Window};
use crate::{SheetsError, Workbook};
use ooxml_xml::Element;

/// A row of a sheet as [`SheetReader`] hands it.
#[derive(Debug, Clone)]
pub struct TypedRow {
    /// Its number, from 1.
    pub number: u32,
    /// Its cells, typed, in the order of the file (a cell with only a style a blank; a
    /// cell off the grid left out). A cell whose `r` names another row is kept in the row
    /// that holds it.
    pub cells: Vec<TypedCell>,
}

/// What [`SheetReader::next_piece`] hands out, in the order of the file.
#[derive(Debug)]
pub enum SheetPiece {
    /// A child of the sheet's root other than `sheetData`.
    Element(Element),
    /// The next window of rows (at most the window's size, at least one).
    Rows(Vec<TypedRow>),
}

/// Every row a sheet stores, typed, read a window at a time as asked
/// ([`SheetReader::next_piece`]). The shared strings and styles are read whole first (as
/// the store reads them); of the sheet, at most one window is held.
pub struct SheetReader<'s> {
    pass: Pass<'s>,
    windows: Option<RowWindows>,
}

impl std::fmt::Debug for SheetReader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SheetReader").finish_non_exhaustive()
    }
}

impl<'s> SheetReader<'s> {
    /// `sheet`'s rows, typed with `settings`, in windows of at most `window` rows (at least
    /// 1); none where the sheet has no part.
    ///
    /// # Errors
    /// The shared strings' or the styles' XML error, or the sheet part's prolog's.
    pub fn new(
        workbook: &Workbook,
        sheet: &SheetEntry,
        settings: &'s ReadSettings,
        window: usize,
    ) -> Result<SheetReader<'s>, SheetsError> {
        let pass = Pass::new(workbook, sheet, settings)?;
        let part = sheet.part.as_deref().filter(|p| workbook.package().has_part(p));
        let windows = match part {
            Some(part) => match workbook.package().reader(part)? {
                Some(source) => Some(RowWindows::new(part, source, workbook.xml_limits(), window)?),
                None => None,
            },
            None => None,
        };
        Ok(SheetReader { pass, windows })
    }

    /// The formula text `member`, a shared formula group's other cell from a window this
    /// reader handed, holds: its group's first cell's text moved to `member`'s place (as
    /// Excel shows it). `None` where `member` is no such cell, its text is withheld (it holds
    /// a term the workbook redacts), or a reference would leave the grid. The groups are the
    /// ones the reader notes to type the cells (each group's first cell and its text, for
    /// the sheet).
    #[must_use]
    pub fn member_text(&self, member: &TypedCell) -> Option<String> {
        self.pass.member_text(member)
    }

    /// The next piece: another child of the root, or the next window of rows; `None` past
    /// the sheet's end.
    ///
    /// # Errors
    /// The sheet part's XML error.
    pub fn next_piece(&mut self) -> Result<Option<SheetPiece>, SheetsError> {
        let Some(windows) = self.windows.as_mut() else {
            return Ok(None);
        };
        Ok(match windows.next()? {
            None => {
                self.windows = None;
                None
            }
            Some(Window::Other(element)) => {
                self.pass.note(&element, &mut SheetFacts::default());
                Some(SheetPiece::Element(element))
            }
            Some(Window::Rows(block)) => {
                let pass = &mut self.pass;
                let rows = (0..block.rows())
                    .filter_map(|k| block.row(k))
                    .map(|view| {
                        let mut cells = Vec::new();
                        pass.row(view, &mut |cell| {
                            cells.push(cell);
                            true
                        });
                        TypedRow {
                            number: view.entry.number(),
                            cells,
                        }
                    })
                    .collect();
                Some(SheetPiece::Rows(rows))
            }
        })
    }
}
