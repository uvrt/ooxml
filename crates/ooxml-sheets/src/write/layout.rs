//! Owns: the writer's layout calls (xlsx-agent 0.1.43's `edit/layout.py` and the whole
//! columns and rows of `edit/format.py`), each on a sheet found by name: its column runs read
//! and written back ([`ColumnRuns`]), a row's own format and height, the cells an area holds,
//! frozen panes and gridlines; and what a fit reads of the cell formats as they are now (a
//! format in the same step included): a format's font and whether it shows its text on one
//! plain line ([`CellLook`]), the default font, and the number formats.
//!
//! Must not: measure a width (`crate::widths` does).

use super::{ColumnRuns, WorkbookWriter};
use crate::book::{BuiltinFormats, Styles};
use crate::items::local;
use crate::widths::{default_face, Face};
use crate::{Area, Cell, SheetsError};
use ooxml_xml::Element;
use std::sync::Arc;

/// What a fit reads of a cell format: its font, and whether it shows its text on one plain
/// line (no wrap, shrink, indent or rotation).
#[derive(Debug, Clone, PartialEq)]
pub struct CellLook {
    /// Its font.
    pub face: Face,
    /// Whether its text is on one plain line.
    pub plain: bool,
}

impl WorkbookWriter {
    /// The sheet `name`'s column runs.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn columns(&mut self, name: &str) -> Result<ColumnRuns, SheetsError> {
        Ok(self.opened(name)?.columns())
    }

    /// `columns` written as the sheet `name`'s `cols`, where they changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn put_columns(&mut self, name: &str, columns: &ColumnRuns) -> Result<(), SheetsError> {
        self.opened(name)?.put_columns(columns);
        Ok(())
    }

    /// The sheet `name`'s `sheetFormatPr`: `defaultColWidth`, `baseColWidth`, and whether
    /// it has one.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn sheet_format(&mut self, name: &str) -> Result<(Option<String>, Option<String>, bool), SheetsError> {
        Ok(self.opened(name)?.sheet_format())
    }

    /// Row `row`'s own format (0: none).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn row_style(&mut self, name: &str, row: u32) -> Result<u32, SheetsError> {
        Ok(self.opened(name)?.row_style(row))
    }

    /// Row `row` given its own format (`customFormat`; 0: none); whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a row number that is not one.
    pub fn set_row_style(&mut self, name: &str, row: u32, style: u32) -> Result<bool, SheetsError> {
        self.opened(name)?.set_row_style(row, style)
    }

    /// Row `row` given a height in points (`customHeight`; `None`: it fits its text again);
    /// whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a row number that is not one.
    pub fn set_row_height(&mut self, name: &str, row: u32, height: Option<f64>) -> Result<bool, SheetsError> {
        self.opened(name)?.set_row_height(row, height)
    }

    /// Whether row `row` of the sheet `name` is hidden (`hidden`, or a height of 0).
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn row_hidden(&mut self, name: &str, row: u32) -> Result<bool, SheetsError> {
        Ok(self.opened(name)?.row_hidden(row))
    }

    /// Row `row` of the sheet `name` hidden or shown; whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a row number that is not one.
    pub fn set_row_hidden(&mut self, name: &str, row: u32, hidden: bool) -> Result<bool, SheetsError> {
        self.opened(name)?.set_row_hidden(row, hidden)
    }

    /// The merged areas of the sheet `name`, in the file's order.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn merges(&mut self, name: &str) -> Result<Vec<Area>, SheetsError> {
        Ok(self.opened(name)?.merges())
    }

    /// `areas` written as the merged areas of the sheet `name`; whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; an area off the grid.
    pub fn put_merges(&mut self, name: &str, areas: &[Area]) -> Result<bool, SheetsError> {
        self.opened(name)?.put_merges(areas)
    }

    /// The `sheetProtection` of the sheet `name`, if any.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn protection(&mut self, name: &str) -> Result<Option<Arc<Element>>, SheetsError> {
        Ok(self.opened(name)?.protection())
    }

    /// The sheet `name`'s `sheetProtection` written with `attributes`
    /// ([`crate::protection::protection_attributes`]), or with `None` taken out; whether
    /// anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn put_protection(&mut self, name: &str, attributes: Option<&[(&str, String)]>) -> Result<bool, SheetsError> {
        Ok(self.opened(name)?.put_protection(attributes))
    }

    /// The positions in `area` of the sheet `name` that hold a cell, row by row.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; a reference that cannot be read.
    pub fn cells_in(&mut self, name: &str, area: Area) -> Result<Vec<Cell>, SheetsError> {
        self.opened(name)?.cells_in(area)
    }

    /// The top `rows` and left `columns` of the sheet `name` frozen (both 0: unfrozen);
    /// whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn freeze(&mut self, name: &str, rows: u32, columns: u32) -> Result<bool, SheetsError> {
        self.opened(name)?.freeze(rows, columns)
    }

    /// The sheet `name`'s gridlines shown or hidden; whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn set_gridlines(&mut self, name: &str, shown: bool) -> Result<bool, SheetsError> {
        Ok(self.opened(name)?.set_gridlines(shown))
    }

    /// The workbook's default font (the `Normal` style's); `None` without a stylesheet.
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn default_face(&mut self) -> Result<Option<Face>, SheetsError> {
        Ok(self.style_sheet()?.map(|s| default_face(Some(&s.root))))
    }

    /// Cell format `style`'s font and line (format 0's past the end).
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn cell_look(&mut self, style: u32) -> Result<CellLook, SheetsError> {
        let Some(sheet) = self.style_sheet()? else {
            return Ok(CellLook {
                face: Face::of(None),
                plain: true,
            });
        };
        let xfs = sheet.xfs();
        let plain = xfs.get(style as usize).is_none_or(|xf| {
            xf.child_elements().filter(|c| local(c) == "alignment").all(|a| {
                let on = |n| {
                    matches!(
                        a.attribute(None, n).map(|v| v.trim().to_lowercase()).as_deref(),
                        Some("1" | "true")
                    )
                };
                let zero = |n| a.attribute(None, n).unwrap_or("0") == "0";
                !on("wrapText") && !on("shrinkToFit") && zero("indent") && zero("textRotation")
            })
        });
        Ok(CellLook {
            face: Face::of(sheet.font(style).as_deref()),
            plain,
        })
    }

    /// The number formats as the cell formats are now, with `builtins` for ids without a code.
    ///
    /// # Errors
    /// The style part's XML error.
    pub fn number_formats(&mut self, builtins: BuiltinFormats) -> Result<Styles, SheetsError> {
        Ok(Styles::new(self.style_sheet()?.map(|s| &*s.root), builtins))
    }
}
