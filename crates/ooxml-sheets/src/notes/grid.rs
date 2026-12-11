//! Owns: a worksheet's columns and rows in pixels as a note's shape is placed on them
//! (xlsx-agent 0.1.27's `_Grid`, measured in Excel for Mac 16.106): a pixel a point, a hidden
//! column or row none, a column's stored width in the default font's widest digit
//! (ECMA-376 Part 1, 18.3.1.13), a row's height rounded as Python's `round` does.
//!
//! Must not: read anything but the sheet's root and the default font's digit.

use crate::items::{is_main, local};
use crate::widths::{stored_width, BASE_COLUMN_WIDTH, BASE_COLUMN_WIDTH_ABSENT};
use crate::{MAX_COLUMN, MAX_ROW};
use ooxml_xml::Element;
use std::collections::HashMap;

/// A note shape's size, in points (measured).
pub(crate) const NOTE_WIDTH: i64 = 104;
/// ... its height.
pub(crate) const NOTE_HEIGHT: i64 = 69;
/// Its left edge's distance right of the cell's right edge.
const RIGHT_OF: i64 = 15;
/// Its top's distance above the cell's top.
const ABOVE: i64 = 10;
/// The highest it goes: below the sheet's top.
const TOP_MIN: i64 = 2;
/// Its distance above the sheet's bottom, in the last rows.
const BOTTOM_GAP: i64 = 8;
/// A sheet's default row height when its `sheetFormatPr` gives none, in points.
const DEFAULT_ROW_HEIGHT: f64 = 15.0;

/// A sheet's columns and rows in pixels.
pub(crate) struct Grid {
    /// Each column's left edge, by number (1 the first), one past the last too.
    lefts: Vec<i64>,
    default_height: i64,
    /// The rows whose height differs from the default, ascending.
    rows: Vec<u32>,
    /// The height the rows before each of `rows` add beyond the default (`extra[i]` for the
    /// rows before `rows[i]`).
    extra: Vec<i64>,
}

impl Grid {
    /// The grid of the sheet `root`, `digit` the default font's widest digit in pixels.
    pub(crate) fn of(root: &Element, digit: u32) -> Grid {
        let format = root.child_elements().find(|e| is_main(e, "sheetFormatPr"));
        let default_width = default_width(format.map(|f| &**f), digit);
        let default = pixels(default_width, digit);
        let columns = usize::try_from(MAX_COLUMN).unwrap_or(16_384);
        let mut widths = vec![default; columns + 1];
        if let Some(none) = widths.first_mut() {
            *none = 0;
        }
        for cols in root.child_elements().filter(|e| is_main(e, "cols")) {
            for col in cols.child_elements().filter(|c| local(c) == "col") {
                let number = |name| col.attribute(None, name).and_then(|v| v.trim().parse::<usize>().ok());
                let (Some(low), Some(high)) = (number("min"), number("max")) else {
                    continue;
                };
                let width = if flag(col.attribute(None, "hidden")) {
                    0
                } else {
                    col.attribute(None, "width")
                        .and_then(|w| w.trim().parse::<f64>().ok())
                        .map_or(default, |w| pixels(w, digit))
                };
                for slot in widths.iter_mut().take(high.min(columns) + 1).skip(low.max(1)) {
                    *slot = width;
                }
            }
        }
        // lefts[n]: the left edge of column n (from 1); lefts[0] and lefts[1] are 0
        let mut lefts = vec![0i64, 0];
        let mut edge = 0i64;
        for width in widths.iter().skip(1) {
            edge += width;
            lefts.push(edge);
        }
        let mut height = DEFAULT_ROW_HEIGHT;
        let mut zero = false;
        if let Some(format) = format {
            if let Some(given) = format
                .attribute(None, "defaultRowHeight")
                .and_then(|v| v.trim().parse::<f64>().ok())
            {
                height = given;
            }
            zero = flag(format.attribute(None, "zeroHeight"));
        }
        let default_height = if zero { 0 } else { rounded(height) };
        let mut heights = HashMap::new();
        let mut number = 0u32;
        for data in root.child_elements().filter(|e| is_main(e, "sheetData")) {
            for row in data.child_elements().filter(|r| is_main(r, "row")) {
                number = row
                    .attribute(None, "r")
                    .and_then(|r| r.parse::<u32>().ok())
                    .unwrap_or(number + 1);
                if flag(row.attribute(None, "hidden")) {
                    heights.insert(number, 0);
                } else if let Some(given) = row.attribute(None, "ht").and_then(|h| h.trim().parse::<f64>().ok()) {
                    heights.insert(number, rounded(given));
                }
            }
        }
        let mut rows: Vec<u32> = heights
            .iter()
            .filter(|(_, h)| **h != default_height)
            .map(|(r, _)| *r)
            .collect();
        rows.sort_unstable();
        let mut extra = vec![0i64];
        for row in &rows {
            let last = extra.last().copied().unwrap_or(0);
            extra.push(last + heights.get(row).copied().unwrap_or(default_height) - default_height);
        }
        Grid {
            lefts,
            default_height,
            rows,
            extra,
        }
    }

    /// The left edge of column `number` (from 1).
    fn left(&self, number: usize) -> i64 {
        self.lefts.get(number).copied().unwrap_or(0)
    }

    /// The top of `row` (from 1).
    fn top(&self, row: u32) -> i64 {
        let index = self.rows.partition_point(|r| *r < row);
        i64::from(row.saturating_sub(1)) * self.default_height + self.extra.get(index).copied().unwrap_or(0)
    }

    fn total_height(&self) -> i64 {
        self.top(MAX_ROW + 1)
    }

    /// The note's left and top edges for the cell at `row`, `column` (measured: see the module
    /// of [`super`]).
    pub(crate) fn place(&self, row: u32, column: u32) -> (i64, i64) {
        let column = column as usize;
        let last = self.lefts.last().copied().unwrap_or(0);
        let mut left = self.left(column + 1) + RIGHT_OF;
        if left + NOTE_WIDTH > last {
            left = self.left(column) - RIGHT_OF - NOTE_WIDTH;
        }
        let mut top = (self.top(row) - ABOVE).max(TOP_MIN);
        let bottom = self.total_height() - BOTTOM_GAP;
        if top + NOTE_HEIGHT > bottom {
            top = bottom - NOTE_HEIGHT;
        }
        (left.max(0), top.max(0))
    }

    /// The column shown at `x` (from 0) and the offset into it.
    fn column_at(&self, x: i64) -> (i64, i64) {
        let columns = self.lefts.len().saturating_sub(2).max(1);
        let count = self
            .lefts
            .get(1..=columns)
            .map_or(0, |l| l.partition_point(|l| *l <= x));
        let number = count.clamp(1, columns);
        (number as i64 - 1, x - self.left(number))
    }

    /// The row shown at `y` (from 0) and the offset into it.
    fn row_at(&self, y: i64) -> (i64, i64) {
        let (mut low, mut high) = (1u32, MAX_ROW);
        while low < high {
            let middle = (low + high).div_ceil(2);
            if self.top(middle) <= y {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        (i64::from(low) - 1, y - self.top(low))
    }

    /// The shape's `x:Anchor` for its left and top edges: left column and offset, top row and
    /// offset, right column and offset, bottom row and offset.
    pub(crate) fn anchor(&self, left: i64, top: i64) -> [i64; 8] {
        let (c1, x1) = self.column_at(left);
        let (r1, y1) = self.row_at(top);
        let (c2, x2) = self.column_at(left + NOTE_WIDTH);
        let (r2, y2) = self.row_at(top + NOTE_HEIGHT);
        [c1, x1, r1, y1, c2, x2, r2, y2]
    }
}

/// The sheet's default column width in the file's unit: `defaultColWidth`, or `baseColWidth`
/// (8; 10 without a `sheetFormatPr`, as Excel for Mac wrote) as Excel stores it.
fn default_width(format: Option<&Element>, digit: u32) -> f64 {
    if let Some(width) = format
        .and_then(|f| f.attribute(None, "defaultColWidth"))
        .and_then(|w| w.trim().parse::<f64>().ok())
    {
        return width;
    }
    let base = format
        .and_then(|f| f.attribute(None, "baseColWidth"))
        .filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|b| b.parse::<u32>().ok())
        .unwrap_or(if format.is_some() {
            BASE_COLUMN_WIDTH
        } else {
            BASE_COLUMN_WIDTH_ABSENT
        });
    stored_width(f64::from(base), digit)
}

/// A stored column width in pixels (ECMA-376 Part 1, 18.3.1.13).
#[allow(clippy::cast_possible_truncation)]
fn pixels(width: f64, digit: u32) -> i64 {
    let digit = digit.max(1);
    // a column is at most 255 characters: a few thousand pixels
    (((256.0 * width + f64::from(128 / digit)) / 256.0) * f64::from(digit)).trunc() as i64
}

/// A height in points rounded as Python's `round` does (half to even).
#[allow(clippy::cast_possible_truncation)]
fn rounded(value: f64) -> i64 {
    // a row is at most 409 points
    value.round_ties_even() as i64
}

fn flag(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(inner: &str) -> Grid {
        let xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{inner}</worksheet>"#
        );
        let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).expect("well formed");
        Grid::of(tree.root(), 7)
    }

    #[test]
    fn a_default_sheet_places_the_note_right_of_and_above_the_cell() {
        // a 7 px digit: base 8 stored 8.7109375, 61 px a column; rows of 15 pt
        let g = grid(r#"<sheetFormatPr defaultRowHeight="15"/><sheetData/>"#);
        assert_eq!(g.place(3, 2), (122 + 15, 30 - 10));
        assert_eq!(g.place(1, 1), (61 + 15, 2));
        assert_eq!(g.anchor(137, 20), [2, 15, 1, 5, 3, 58, 5, 14]);
    }

    #[test]
    fn hidden_lines_take_no_room_and_the_last_column_goes_left() {
        let g = grid(
            r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="3" max="3" width="9" hidden="1"/></cols><sheetData><row r="2" hidden="1"/><row r="4" ht="30.5" customHeight="1"/></sheetData>"#,
        );
        assert_eq!(g.top(3) - g.top(2), 0);
        assert_eq!(g.top(5) - g.top(4), 30);
        assert_eq!(g.top(5), 15 + 15 + 30);
        // the note of B1 starts in D, C hidden
        assert_eq!(g.anchor(g.place(1, 2).0, 2)[0], 3);
        let (left, _) = g.place(1, MAX_COLUMN);
        assert_eq!(left, g.lefts[MAX_COLUMN as usize] - 15 - NOTE_WIDTH);
        let (_, top) = g.place(MAX_ROW, 1);
        assert_eq!(top, g.total_height() - 8 - NOTE_HEIGHT);
    }
}
