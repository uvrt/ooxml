//! Owns: how a declared table read as one rectangle of its own maps to the cells it is
//! ([`Span`], one [`Part`] per sheet), as xlsx-agent 0.1's `read/regions.py` maps it: a table
//! over several sheets (its rows in the sheets' order), or one with columns hidden from the
//! model.
//!
//! In its own rectangle, row 1 is the header row (the first sheet's; none when
//! `header_rows` is 0), the data rows follow sheet by sheet, and column `n` is the sheet
//! column `columns[n - 1]`; `left` to `right` are the sheet columns declared, `hidden` the
//! ones hidden from the model among them (a sheet column may be in `columns` twice: a field
//! derived from another reads its cells). `name` is the sheet its region reads through
//! (`t:<name>`: no sheet can be called that, since a sheet's name never holds `:`).
//!
//! Must not: read a cell.

use crate::address::{format_range, quote_sheet, Span as Extent};
use crate::config::Clean;
use crate::{Area, Cell, MAX_ROW};

/// One sheet of a [`Span`].
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The sheet's name, as the workbook spells it.
    pub sheet: String,
    /// Its `sheetId`.
    pub sheet_id: Option<i64>,
    /// Its header row; `None` without one.
    pub header: Option<u32>,
    /// Its first data row.
    pub first: u32,
    /// Its last data row (`first - 1` when it has none).
    pub last: u32,
    /// The last row its hidden columns are hidden to (`None`: the sheet's last row), just
    /// above the next table declared below it on the sheet.
    pub end: Option<u32>,
}

impl Part {
    /// How many data rows.
    #[must_use]
    pub fn rows(&self) -> u32 {
        (self.last + 1).saturating_sub(self.first)
    }

    /// Its top row: the header's, else the first data row's.
    #[must_use]
    pub fn top(&self) -> u32 {
        self.header.unwrap_or(self.first)
    }
}

/// A declared table read as one rectangle of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    /// The sheet name its region reads through: `t:<name>`.
    pub name: String,
    /// Its sheets, in the workbook's order.
    pub parts: Vec<Part>,
    /// The sheet column of each of its own columns.
    pub columns: Vec<u32>,
    /// How many header rows (0 or 1).
    pub header_rows: u32,
    /// The first sheet column declared.
    pub left: u32,
    /// The last sheet column declared.
    pub right: u32,
    /// The sheet columns hidden from the model.
    pub hidden: Vec<u32>,
    /// Each of its own columns' cleaning rules (empty: no column has any).
    pub clean: Vec<Option<Clean>>,
}

/// One run of a span's own rows on one sheet: which part, its first and last sheet rows,
/// and the first of the span's own rows they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// The part's index in [`Span::parts`].
    pub part: usize,
    /// The first sheet row.
    pub top: u32,
    /// The last sheet row.
    pub bottom: u32,
    /// The span's own row the first sheet row is.
    pub first: u32,
}

impl Span {
    /// How many data rows, every sheet's.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.parts.iter().map(Part::rows).sum()
    }

    /// Its own rectangle: the header row, then every data row; [`Span::columns`] wide.
    #[must_use]
    pub fn area(&self) -> Area {
        let width = u32::try_from(self.columns.len()).unwrap_or(u32::MAX);
        Area {
            first: Cell { row: 1, column: 1 },
            last: Cell {
                row: (self.header_rows + self.rows()).max(1),
                column: width,
            },
        }
    }

    /// Its own rows `top` to `bottom` as each sheet's.
    #[must_use]
    pub fn runs(&self, top: u32, bottom: u32) -> Vec<Run> {
        let mut out = Vec::new();
        if self.header_rows > 0 && top <= 1 && 1 <= bottom {
            if let Some(header) = self.parts.first().and_then(|p| p.header) {
                out.push(Run {
                    part: 0,
                    top: header,
                    bottom: header,
                    first: 1,
                });
            }
        }
        let mut offset = self.header_rows;
        for (index, part) in self.parts.iter().enumerate() {
            let (low, high) = (top.max(offset + 1), bottom.min(offset + part.rows()));
            if low <= high {
                out.push(Run {
                    part: index,
                    top: part.first + low - offset - 1,
                    bottom: part.first + high - offset - 1,
                    first: low,
                });
            }
            offset += part.rows();
        }
        out
    }

    /// Cells of its own rectangle as the sheets' ranges, as text, sheet by sheet; a run of
    /// columns broken by a hidden one is two ranges, and a sheet column two of its own
    /// columns read (a derived field) is named once.
    #[must_use]
    pub fn locate(&self, area: Area) -> Vec<String> {
        self.located(area)
            .into_iter()
            .map(|(sheet, cells)| format_range(&written(sheet), Some(cells), Extent::Cells))
            .collect()
    }

    /// [`Span::locate`]'s ranges as each sheet's name and area.
    #[must_use]
    pub fn located(&self, area: Area) -> Vec<(&str, Area)> {
        let mut real: Vec<u32> = Vec::new();
        for own in area.first.column..=area.last.column {
            let Some(column) = usize::try_from(own - 1).ok().and_then(|i| self.columns.get(i)).copied() else {
                continue;
            };
            if !real.contains(&column) {
                real.push(column);
            }
        }
        let mut spans: Vec<(u32, u32)> = Vec::new();
        for column in real {
            match spans.last_mut() {
                Some(last) if last.1 + 1 == column => last.1 = column,
                _ => spans.push((column, column)),
            }
        }
        let mut out = Vec::new();
        for run in self.runs(area.first.row, area.last.row) {
            let Some(part) = self.parts.get(run.part) else { continue };
            for (a, b) in &spans {
                let cells = Area {
                    first: Cell {
                        row: run.top,
                        column: *a,
                    },
                    last: Cell {
                        row: run.bottom,
                        column: *b,
                    },
                };
                out.push((part.sheet.as_str(), cells));
            }
        }
        out
    }

    /// Each sheet's cells of the table, header row to last data row, every column declared
    /// (hidden ones too).
    #[must_use]
    pub fn areas(&self) -> Vec<(&str, Area)> {
        self.parts
            .iter()
            .map(|part| {
                let top = part.top();
                let area = Area {
                    first: Cell {
                        row: top,
                        column: self.left,
                    },
                    last: Cell {
                        row: part.last.max(top),
                        column: self.right,
                    },
                };
                (part.sheet.as_str(), area)
            })
            .collect()
    }

    /// Each sheet's cells of the table as the model sees them: header row to last data row,
    /// from its first shown column to its last.
    #[must_use]
    pub fn extent(&self) -> Vec<(&str, Area)> {
        let low = self.columns.iter().copied().min().unwrap_or(self.left);
        let high = self.columns.iter().copied().max().unwrap_or(self.right);
        self.areas()
            .into_iter()
            .map(|(sheet, area)| {
                let cells = Area {
                    first: Cell {
                        row: area.first.row,
                        column: low,
                    },
                    last: Cell {
                        row: area.last.row,
                        column: high,
                    },
                };
                (sheet, cells)
            })
            .collect()
    }

    /// The cells of the columns hidden from the model, sheet by sheet: from the header row
    /// (the first data row, without one) to the sheet's last row, or to just above the next
    /// table declared below it on the sheet ([`Part::end`]).
    #[must_use]
    pub fn withheld(&self) -> Vec<(&str, Area)> {
        let mut out = Vec::new();
        for (part, (sheet, area)) in self.parts.iter().zip(self.areas()) {
            let end = part.end.unwrap_or(MAX_ROW);
            for column in &self.hidden {
                let cells = Area {
                    first: Cell {
                        row: area.first.row,
                        column: *column,
                    },
                    last: Cell {
                        row: end,
                        column: *column,
                    },
                };
                out.push((sheet, cells));
            }
        }
        out
    }
}

/// A sheet as an address writes it.
pub(crate) fn written(sheet: &str) -> String {
    quote_sheet(sheet).unwrap_or_else(|_| sheet.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(sheet: &str, header: Option<u32>, first: u32, last: u32) -> Part {
        Part {
            sheet: sheet.into(),
            sheet_id: None,
            header,
            first,
            last,
            end: None,
        }
    }

    fn span() -> Span {
        Span {
            name: "t:checks".into(),
            parts: vec![part("Area North", Some(3), 4, 6), part("Area South", Some(3), 4, 5)],
            columns: vec![1, 2, 4],
            header_rows: 1,
            left: 1,
            right: 4,
            hidden: vec![3],
            clean: Vec::new(),
        }
    }

    #[test]
    fn rows_run_sheet_by_sheet_below_the_first_sheets_header() {
        let span = span();
        assert_eq!(span.rows(), 5);
        assert_eq!(span.area().last, Cell { row: 6, column: 3 });
        let runs = span.runs(1, 6);
        assert_eq!(
            runs,
            vec![
                Run {
                    part: 0,
                    top: 3,
                    bottom: 3,
                    first: 1
                },
                Run {
                    part: 0,
                    top: 4,
                    bottom: 6,
                    first: 2
                },
                Run {
                    part: 1,
                    top: 4,
                    bottom: 5,
                    first: 5
                },
            ]
        );
    }

    #[test]
    fn a_hidden_column_breaks_a_range_in_two() {
        let span = span();
        let area = Area {
            first: Cell { row: 2, column: 1 },
            last: Cell { row: 2, column: 3 },
        };
        assert_eq!(span.locate(area), vec!["'Area North'!A4:B4", "'Area North'!D4"]);
        assert_eq!(span.withheld()[1].1.first, Cell { row: 3, column: 3 });
        assert_eq!(span.withheld()[1].1.last.row, MAX_ROW);
    }
}
