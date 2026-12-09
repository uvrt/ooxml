//! Owns: a graphic frame's box and a table followed, as pptx-agent 0.1.27 follows them
//! (`_frame_box`, `_follow_table`, `_row_map`, `_merges`): the frame's box the sample's, a
//! table's height its rows' where it has another number of rows than the sample's; the table
//! style and its options, the column widths, each row's height and its cells' properties and
//! text formatting from the sample's row its design comes from (the header row from the
//! sample's first, a total row from its last, the others from its body rows in turn); a table
//! with other columns kept as it is, rows merging cells unlike the sample's too (reported).
//!
//! Must not: read a deck, or decide which shapes are paired.

use super::bring::{first, Unbrought};
use super::pair::{put_in_place, replace, Pair, GRAPHIC_FRAME, STRUCTURE};
use super::text::follow_body;
use ooxml_schema::orders::local::{TABLE, TABLE_CELL};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::Element;

/// A graphic frame's box from the sample; a table's height its rows' where they differ in
/// number from the sample's.
///
/// # Errors
/// [`Unbrought`] where the box uses a relationship that cannot be carried.
pub(super) fn frame_box(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) -> Result<(), Unbrought> {
    let Some(theirs) = child(sample, "xfrm") else {
        return Ok(());
    };
    let mine = target.read_child("xfrm");
    if pair.sides.same(Some(theirs), mine.as_deref()) {
        return Ok(());
    }
    let mut new = Owned::open(&pair.sides.bring(theirs)?);
    let closed = target.clone().close();
    if let (Some(s_tbl), Some(c_tbl)) = (first(sample, "tbl"), first(&closed, "tbl")) {
        let rows = children(c_tbl, "tr").count();
        if children(s_tbl, "tr").count() != rows {
            let total: i64 = children(c_tbl, "tr")
                .map(|row| attr(row, "h").and_then(|h| h.parse::<i64>().ok()).unwrap_or(0))
                .sum();
            if total != 0 {
                if let Some(extent) = new.child("ext") {
                    extent.set_attr("cy", &total.to_string());
                }
            }
        }
    }
    let new = new.close();
    if pair.sides.same(Some(&new), mine.as_deref()) {
        return Ok(());
    }
    put_in_place(target, "xfrm", new, GRAPHIC_FRAME);
    pair.changed("box");
    Ok(())
}

/// For each of the copy's `copy_rows` rows, the sample's row whose design it takes (`first`:
/// a header row, `last`: a total row, on the sample).
pub(super) fn row_map(sample_rows: usize, copy_rows: usize, first: bool, last: bool) -> Vec<usize> {
    if sample_rows == copy_rows {
        return (0..copy_rows).collect();
    }
    let from = usize::from(first && sample_rows > 1);
    let to = if last && sample_rows > 1 {
        sample_rows - 1
    } else {
        sample_rows
    };
    let mut body: Vec<usize> = (from..to).collect();
    if body.is_empty() {
        body = (0..sample_rows).collect();
    }
    (0..copy_rows)
        .map(|index| {
            if first && index == 0 {
                0
            } else if last && index + 1 == copy_rows {
                sample_rows.saturating_sub(1)
            } else {
                let at = index.wrapping_sub(usize::from(first));
                body.get(at % body.len()).copied().unwrap_or(0)
            }
        })
        .collect()
}

/// How a row's cells merge: each cell's spans and merges.
fn merges(row: &Element) -> Vec<[Option<&str>; 4]> {
    children(row, "tc")
        .map(|cell| ["gridSpan", "rowSpan", "hMerge", "vMerge"].map(|name| attr(cell, name)))
        .collect()
}

/// Whether a table option is on.
fn on(properties: Option<&Element>, name: &str) -> bool {
    properties
        .and_then(|p| attr(p, name))
        .is_some_and(|v| v == "1" || v == "true")
}

/// The sample's table on the copy's frame `target`.
///
/// # Errors
/// [`Unbrought`] where a piece of the sample uses a relationship that cannot be carried.
pub(super) fn follow_table(pair: &mut Pair<'_, '_>, sample: &Element, target: &mut Owned) -> Result<(), Unbrought> {
    let Some(theirs) = first(sample, "tbl") else {
        return Ok(());
    };
    let Some(mine) = target
        .child("graphic")
        .and_then(|g| g.child("graphicData"))
        .and_then(|d| d.child("tbl"))
    else {
        return Ok(());
    };
    let sides = pair.sides;
    let properties = child(theirs, "tblPr");
    if replace(sides, mine, "tblPr", properties, TABLE)? {
        pair.changed("table style");
    }
    if !columns(pair, theirs, mine) {
        return Ok(());
    }
    rows(pair, theirs, mine, properties)
}

/// The table's columns: their widths the sample's (`column widths`) where it has as many as
/// the sample's (`true`), else reported.
fn columns(pair: &mut Pair<'_, '_>, theirs: &Element, mine: &mut Owned) -> bool {
    let s_cols: Vec<&Element> = child(theirs, "tblGrid")
        .map(|g| children(g, "gridCol").collect())
        .unwrap_or_default();
    let c_cols = mine.child("tblGrid").map(|g| g.places("gridCol")).unwrap_or_default();
    if s_cols.len() != c_cols.len() {
        pair.not_followed(
            STRUCTURE,
            format!(
                "the table has {} column(s), the sample's {}: its column widths, row heights and cells are the copy's",
                c_cols.len(),
                s_cols.len()
            ),
        );
        return false;
    }
    let mut widths = false;
    if let Some(grid) = mine.child("tblGrid") {
        for (s_col, at) in s_cols.iter().zip(&c_cols) {
            let Some(column) = grid.at(*at) else { continue };
            if let Some(w) = attr(s_col, "w").filter(|w| column.attr("w") != Some(*w)) {
                column.set_attr("w", w);
                widths = true;
            }
        }
    }
    if widths {
        pair.changed("column widths");
    }
    true
}

/// The table's rows, each taking the design of the sample's row it maps to: its height, its
/// cells' properties and text formatting (`row heights`, `cells`); rows merging cells unlike
/// their sample row reported.
fn rows(
    pair: &mut Pair<'_, '_>,
    theirs: &Element,
    mine: &mut Owned,
    properties: Option<&Element>,
) -> Result<(), Unbrought> {
    let sides = pair.sides;
    let s_rows: Vec<&Element> = children(theirs, "tr").collect();
    let c_rows = mine.places("tr");
    if s_rows.len() != c_rows.len() {
        pair.note(
            None,
            format!(
                "the table has {} rows, the sample's {}: rows past the sample's take its body rows' design in turn",
                c_rows.len(),
                s_rows.len()
            ),
        );
    }
    let mapping = row_map(
        s_rows.len(),
        c_rows.len(),
        on(properties, "firstRow"),
        on(properties, "lastRow"),
    );
    let (mut heights, mut cells) = (false, false);
    let mut unmerged = Vec::new();
    for (number, (at, source)) in c_rows.into_iter().zip(mapping).enumerate() {
        let (Some(s_row), Some(row)) = (s_rows.get(source), mine.at(at)) else {
            continue;
        };
        if let Some(h) = attr(s_row, "h").filter(|h| row.attr("h") != Some(*h)) {
            row.set_attr("h", h);
            heights = true;
        }
        if merges(s_row) != merges(&row.clone().close()) {
            unmerged.push(number);
            continue;
        }
        for (s_cell, at) in children(s_row, "tc").zip(row.places("tc")) {
            let Some(cell) = row.at(at) else { continue };
            if replace(sides, cell, "tcPr", child(s_cell, "tcPr"), TABLE_CELL)? {
                cells = true;
            }
            let before = pair.what.len();
            if let (Some(s_body), Some(body)) = (child(s_cell, "txBody"), cell.child("txBody")) {
                follow_body(pair, s_body, body, "cell ")?;
            }
            if pair.what.len() != before {
                cells = true;
            }
        }
    }
    pair.what.retain(|what| !what.starts_with("cell "));
    if heights {
        pair.changed("row heights");
    }
    if cells {
        pair.changed("cells");
    }
    if !unmerged.is_empty() {
        let rows: Vec<String> = unmerged.iter().take(10).map(ToString::to_string).collect();
        pair.not_followed(
            STRUCTURE,
            format!(
                "row(s) {} (from 0) merge cells unlike the sample's: their cells are the copy's",
                rows.join(", ")
            ),
        );
    }
    Ok(())
}
