//! Owns: a deck's table (`a:tbl` in a graphic frame) as pptx-agent 0.1's `Table` reads and
//! sizes it: its rows, grid columns and cells; each row's stored height and each column's
//! width; its Table Design flags ([`Flags`]) and style id; its merged regions as PowerPoint
//! spells them on the grid ([`regions`], [`region_at`]); a cell's text, and the labels of its
//! first column and header row; and the changes that size it -- a column's width
//! ([`set_column_width`]), rows' heights ([`set_row_heights`]), every cell's text size
//! ([`set_text_size`]); its look ([`format`]: style id, flags, cells' fill and borders); and
//! its structure ([`structure`]: rows and columns inserted and deleted, cells merged and split).
//!
//! Must not: lay a row out (a row's height as drawn is the layout's), find the frame that
//! holds the table, or stamp ids.

pub mod format;
pub mod structure;

use ooxml_base::pystr::py_int;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;

/// The Table Design flags, in 0.1's order: each name and its `a:tblPr` attribute.
pub const FLAGS: [(&str, &str); 6] = [
    ("first_row", "firstRow"),
    ("last_row", "lastRow"),
    ("first_column", "firstCol"),
    ("last_column", "lastCol"),
    ("banded_rows", "bandRow"),
    ("banded_columns", "bandCol"),
];

/// Which Table Design flags a table has on, in [`FLAGS`]' order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub [bool; 6]);

impl Flags {
    /// Whether the flag `name` (`first_row`...) is on.
    #[must_use]
    pub fn on(&self, name: &str) -> bool {
        FLAGS.iter().zip(self.0).any(|((flag, _), on)| *flag == name && on)
    }

    /// The names of the flags that are on, in order.
    #[must_use]
    pub fn names(&self) -> Vec<&'static str> {
        FLAGS
            .iter()
            .zip(self.0)
            .filter(|(_, on)| *on)
            .map(|((flag, _), _)| *flag)
            .collect()
    }
}

/// A merged area, inclusive: rows `top..=bottom`, columns `left..=right` (0.1's `Region`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// Its first row.
    pub top: usize,
    /// Its first column.
    pub left: usize,
    /// Its last row.
    pub bottom: usize,
    /// Its last column.
    pub right: usize,
}

impl Region {
    /// Whether the grid position `(row, column)` is inside.
    #[must_use]
    pub fn contains(&self, row: usize, column: usize) -> bool {
        (self.top..=self.bottom).contains(&row) && (self.left..=self.right).contains(&column)
    }
}

/// The `a:tbl` a graphic frame holds; `None` for any other shape.
#[must_use]
pub fn table_of(frame: &Element) -> Option<&Element> {
    if local(frame) != "graphicFrame" {
        return None;
    }
    let data = child(frame, "graphic").and_then(|g| child(g, "graphicData"))?;
    if !attr(data, "uri").is_some_and(|uri| uri.ends_with("/table")) {
        return None;
    }
    child(data, "tbl")
}

/// The table's rows (`a:tr`).
pub fn rows(table: &Element) -> impl Iterator<Item = &Element> {
    children(table, "tr")
}

/// A row's cells (`a:tc`).
pub fn cells(row: &Element) -> impl Iterator<Item = &Element> {
    children(row, "tc")
}

/// The table's grid columns (`a:tblGrid/a:gridCol`).
pub fn grid_columns(table: &Element) -> impl Iterator<Item = &Element> {
    child(table, "tblGrid")
        .into_iter()
        .flat_map(|grid| children(grid, "gridCol"))
}

/// Each row's stored height, EMU (`a:tr@h`, a minimum; 0 where it states none).
#[must_use]
pub fn row_heights(table: &Element) -> Vec<i64> {
    rows(table).map(|r| number(r, "h")).collect()
}

/// Each grid column's width, EMU.
#[must_use]
pub fn column_widths(table: &Element) -> Vec<i64> {
    grid_columns(table).map(|c| number(c, "w")).collect()
}

/// The flags `a:tblPr` sets (each off where absent; on for `1` or `true`).
#[must_use]
pub fn flags(table: &Element) -> Flags {
    let properties = child(table, "tblPr");
    Flags(FLAGS.map(|(_, name)| {
        properties
            .and_then(|p| attr(p, name))
            .is_some_and(|v| v == "1" || v == "true")
    }))
}

/// `a:tblPr/a:tableStyleId`'s text, trimmed; `None` where it states none.
#[must_use]
pub fn style_id(table: &Element) -> Option<String> {
    let id = child(table, "tblPr").and_then(|p| child(p, "tableStyleId"))?;
    let text = id.text_content();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Every region the table's cells spell (0.1's `_regions`): each cell that no merge covers
/// (`hMerge`, `vMerge` off) with its `rowSpan` and `gridSpan`, by its row and its index in the
/// row.
#[must_use]
pub fn regions(table: &Element) -> Vec<Region> {
    let mut out = Vec::new();
    for (r, row) in rows(table).enumerate() {
        for (c, tc) in cells(row).enumerate() {
            if is_set(tc, "hMerge") || is_set(tc, "vMerge") {
                continue;
            }
            let span = |name: &str| usize::try_from(number(tc, name).max(1)).unwrap_or(1);
            out.push(Region {
                top: r,
                left: c,
                bottom: r + span("rowSpan") - 1,
                right: c + span("gridSpan") - 1,
            });
        }
    }
    out
}

/// The region covering `(row, column)`: its merge's, or the position alone.
#[must_use]
pub fn region_at(table: &Element, row: usize, column: usize) -> Region {
    regions(table)
        .into_iter()
        .find(|r| r.contains(row, column))
        .unwrap_or(Region {
            top: row,
            left: column,
            bottom: row,
            right: column,
        })
}

/// The cell `(row, column)`: the `column`th `a:tc` of the `row`th `a:tr`.
#[must_use]
pub fn cell(table: &Element, row: usize, column: usize) -> Option<&Element> {
    rows(table).nth(row).and_then(|r| cells(r).nth(column))
}

/// The cell's text, raw: its paragraphs joined by `\n` (0.1's `TableCell.text`); empty where
/// it has none.
#[must_use]
pub fn cell_text(table: &Element, row: usize, column: usize) -> String {
    cell(table, row, column)
        .and_then(|tc| child(tc, "txBody"))
        .map(|body| children(body, "p").map(paragraph_text).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

/// The text of every row's cell in `column`, top to bottom, a position a merge covers read
/// from its region's first cell (0.1's `row_labels`).
#[must_use]
pub fn row_labels(table: &Element, column: usize) -> Vec<String> {
    (0..rows(table).count())
        .map(|row| {
            let origin = region_at(table, row, column);
            cell_text(table, origin.top, origin.left)
        })
        .collect()
}

/// The text of every column's cell in `row`, left to right, as [`row_labels`] (0.1's
/// `column_labels`).
#[must_use]
pub fn column_labels(table: &Element, row: usize) -> Vec<String> {
    (0..grid_columns(table).count())
        .map(|column| {
            let origin = region_at(table, row, column);
            cell_text(table, origin.top, origin.left)
        })
        .collect()
}

/// `table` (an `a:tbl`, opened) with the grid column `column` `width` EMU wide: the change in
/// width (0.1's `set_column_width`, whose frame grows by it); `None` where there is no such
/// column.
pub fn set_column_width(table: &mut Owned, column: usize, width: i64) -> Option<i64> {
    let grid = table.child("tblGrid")?;
    let at = *grid.places("gridCol").get(column)?;
    let node = grid.at(at)?;
    let before = node.attr("w").and_then(py_int).unwrap_or(0);
    node.set_attr("w", &width.to_string());
    Some(width - before)
}

/// `table` with each row `(row, height)` names stored `height` EMU tall (`a:tr@h`); a row it
/// does not have is left alone.
pub fn set_row_heights(table: &mut Owned, heights: &[(usize, i64)]) {
    let places = table.places("tr");
    for (row, height) in heights {
        if let Some(node) = places.get(*row).and_then(|at| table.at(*at)) {
            node.set_attr("h", &height.to_string());
        }
    }
}

/// `table` with every cell's text `size` hundredths of a point (0.1's `set_text_size`): each
/// run's, field's and break's `a:rPr@sz` (made first where it has none) and each paragraph's
/// `a:endParaRPr@sz` (made last where it has none), so an empty cell's line is that size too.
pub fn set_text_size(table: &mut Owned, size: u32) {
    let value = size.to_string();
    for row_at in table.places("tr") {
        let Some(row) = table.at(row_at) else { continue };
        for cell_at in row.places("tc") {
            let Some(body) = row.at(cell_at).and_then(|tc| tc.child("txBody")) else {
                continue;
            };
            for paragraph_at in body.places("p") {
                let Some(paragraph) = body.at(paragraph_at) else {
                    continue;
                };
                for (at, name) in paragraph.elements() {
                    if !matches!(name.as_str(), "r" | "fld" | "br") {
                        continue;
                    }
                    let Some(run) = paragraph.at(at) else { continue };
                    let like = run.name().clone();
                    if run.place("rPr").is_none() {
                        run.insert(0, Owned::like(&like, "rPr"));
                    }
                    if let Some(properties) = run.child("rPr") {
                        properties.set_attr("sz", &value);
                    }
                }
                if paragraph.place("endParaRPr").is_none() {
                    let like = paragraph.name().clone();
                    paragraph.push(Owned::like(&like, "endParaRPr"));
                }
                if let Some(end) = paragraph.child("endParaRPr") {
                    end.set_attr("sz", &value);
                }
            }
        }
    }
}

/// Whether `tc`'s `attribute` is on (0.1's `_is_set`: `1`, `true` or `on`, any case).
fn is_set(tc: &Element, attribute: &str) -> bool {
    attr(tc, attribute).is_some_and(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "on"))
}

/// `element`'s whole-number `name`, 0 where it has none.
fn number(element: &Element, name: &str) -> i64 {
    attr(element, name).and_then(py_int).unwrap_or(0)
}

#[cfg(test)]
mod tests;
