//! Owns: a table's cells as the text tools address them (pptx-agent 0.1's `Table.cell` and
//! `_step`): a cell's step (`cell1,2`) read, checked against the table's rows and cells with
//! 0.1's words, and a cell of a table's frame changed in place, the rest of the frame kept.
//!
//! Must not: write text or formatting itself (`ooxml_drawingml::text_edit` and `text_format`
//! do), or stamp ids (the caller's `Working`).

use super::{text_address, Found};
use crate::checks::room::row_changes as row_changes_of;
use crate::checks::Measuring;
use crate::edit::Working;
use crate::tables::table_in;
use ooxml_slides::Deck;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};

/// `cellR,C` read: `(row, column)`, from 0.
#[must_use]
pub(crate) fn cell_step(step: &str) -> Option<(usize, usize)> {
    let (row, column) = step.strip_prefix("cell")?.split_once(',')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(row) && digits(column)).then(|| Some((row.parse().ok()?, column.parse().ok()?)))?
}

/// The `a:tbl` a graphic frame holds; `None` for any other shape.
#[must_use]
pub(crate) fn table_of(shape: &Element) -> Option<&Element> {
    if local(shape) != "graphicFrame" {
        return None;
    }
    let data = child(shape, "graphic").and_then(|g| child(g, "graphicData"))?;
    if !attr(data, "uri").is_some_and(|uri| uri.ends_with("/table")) {
        return None;
    }
    child(data, "tbl")
}

/// The rows an edit's text made taller or shorter in each table it wrote cells of, by the table's
/// address (`crate::checks::room`), the deck as it was `before` it.
///
/// # Errors
/// As [`table_in`].
pub(crate) fn row_changes(
    working: &mut Working,
    before: &Deck,
    written: &[(&Found, (usize, usize))],
    measuring: Measuring<'_>,
) -> Result<Map<String, Value>, ToolError> {
    let mut tables: Vec<(&Found, Vec<(usize, usize)>)> = Vec::new();
    for (found, cell) in written {
        match tables.iter_mut().find(|(table, _)| table == found) {
            Some((_, cells)) => cells.push(*cell),
            None => tables.push((found, vec![*cell])),
        }
    }
    let mut out = Map::new();
    for (table, cells) in tables {
        working.reads_design(&table.part);
        let frame = table_in(working, &table.part, &table.local)?;
        let Some(now) = table_of(&frame) else { continue };
        let address = text_address(table, None);
        if let Some(rows) = row_changes_of((before, now), &address, &cells, false, measuring) {
            out.insert(address, rows);
        }
    }
    Ok(out)
}

/// How many cells (`a:tc`) each row (`a:tr`) of `table` has.
#[must_use]
pub(crate) fn grid(table: &Element) -> Vec<usize> {
    table
        .child_elements()
        .filter(|e| local(e) == "tr")
        .map(|row| row.child_elements().filter(|e| local(e) == "tc").count())
        .collect()
}

/// How many columns `table`'s grid has (`a:gridCol`).
#[must_use]
pub(crate) fn columns(table: &Element) -> usize {
    child(table, "tblGrid").map_or(0, |g| g.child_elements().filter(|e| local(e) == "gridCol").count())
}

/// Why `(row, column)` is not a cell of the table at `address` with `grid` (0.1's words), or
/// `None` where it is.
#[must_use]
pub(crate) fn missing(address: &str, grid: &[usize], (row, column): (usize, usize)) -> Option<String> {
    let Some(cells) = grid.get(row) else {
        return Some(format!("{address}: no row {row} in a {}-row table", grid.len()));
    };
    (column >= *cells).then(|| format!("{address}: no cell ({row},{column})"))
}

/// `shape` (a table's frame) with `change` made to its cells at `cells`, each opened in turn
/// and handed over with its position;
/// `None` where nothing changed (`change` says whether it changed a cell).
pub(crate) fn with_cells(
    shape: &Element,
    cells: &[(usize, usize)],
    mut change: impl FnMut(&mut Owned, (usize, usize)) -> bool,
) -> Option<Element> {
    let mut owned = Owned::open(shape);
    let mut changed = false;
    {
        let table = owned.child("graphic")?.child("graphicData")?.child("tbl")?;
        let rows = table.places("tr");
        for (row, column) in cells {
            let Some(tr) = rows.get(*row).and_then(|at| table.at(*at)) else {
                continue;
            };
            let Some(tc) = tr.places("tc").get(*column).copied().and_then(|at| tr.at(at)) else {
                continue;
            };
            changed |= change(tc, (*row, *column));
        }
    }
    changed.then(|| owned.close())
}
