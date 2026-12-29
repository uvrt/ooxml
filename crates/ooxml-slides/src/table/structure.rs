//! Owns: a table's structure changed as pptx-agent 0.1's `Table` changes it
//! (`edit/table.py`): a row or a column inserted ([`insert_row`], [`insert_column`]: a copy
//! of the row or column `like` -- by default the one before, else the first -- emptied but
//! formatted as it was, with a fresh `a16:rowId`/`a16:colId`, a merged region it falls inside
//! grown by it) or deleted ([`delete_row`], [`delete_column`]: a merged region it passes
//! through shrunk, its first cell's content handed down when that one goes); cells merged
//! ([`merge`]: the covered cells' text moved to the first, a merge cut through refused) and a
//! merge split again ([`split`]). A merged region is spelled on the grid as PowerPoint
//! spells it: the first cell `gridSpan`/`rowSpan`, the rest of its top row `hMerge`, of its
//! left column `vMerge`, the others both. After each change every edge has one line, stated on
//! all the cells that state it (`structure/settle.rs`).
//!
//! Must not: size the frame to the change (the tool does: a row's height as drawn is the
//! layout's), or find the frame that holds the table.

use super::edges::Axis;
use super::{regions, Region};
use ooxml_base::pystr::{py_int, py_space};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, local};
use ooxml_xml::{Element, Node, QName};
use std::sync::Arc;

/// The attributes that spell a merge on a cell.
const SPANS: [&str; 4] = ["gridSpan", "rowSpan", "hMerge", "vMerge"];
/// The namespace of PowerPoint's row and column ids.
const A16: &str = "http://schemas.microsoft.com/office/drawing/2014/main";

/// Why a structure change was not made, in 0.1's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructureError {
    /// A row, column or cell the table does not have (0.1's `IndexError`).
    Outside(String),
    /// A change the table's shape refuses (0.1's `ArgumentError`): its last row or column,
    /// a merge cutting through another.
    Refused(String),
}

/// `table` (an `a:tbl`, opened) with an empty row put in before row `index` (at the bottom
/// by default), formatted as row `like` (by default the row above, the first row when put
/// first): its place.
///
/// # Errors
/// [`StructureError::Outside`] for a place or a `like` the table does not have.
pub fn insert_row(
    table: &mut Owned,
    address: &str,
    index: Option<usize>,
    like: Option<usize>,
) -> Result<usize, StructureError> {
    let places = table.places("tr");
    let count = places.len();
    let position = index.unwrap_or(count);
    if position > count {
        return Err(StructureError::Outside(format!(
            "{address}: cannot insert a row at {position}"
        )));
    }
    let template = like.unwrap_or(position.saturating_sub(1));
    let Some(&at) = places.get(template) else {
        return Err(no_row(address, template, count));
    };
    let closed = table.clone().close();
    let before = regions(&closed);
    let mut new = Owned::open(&*table.read(at).ok_or_else(|| no_row(address, template, count))?);
    refresh_ids(&mut new, &closed, "rowId");
    for place in new.places("tc") {
        if let Some(tc) = new.at(place) {
            blank_cell(tc);
        }
    }
    let tail = table.tail(at);
    put_copy(table, &places, position, new, &tail);
    let rows: Vec<usize> = (0..=count).collect();
    for region in before {
        if region.top < position && position <= region.bottom {
            spell(
                table,
                rows.get(region.top..=region.bottom + 1).unwrap_or_default(),
                &span(region.left, region.right),
            );
        }
    }
    settle::inserted(table, &closed, Axis::Rows, position, template);
    Ok(position)
}

/// `table` without row `index`, a merged region it passes through shrunk.
///
/// # Errors
/// [`StructureError::Outside`] for a row the table does not have; [`StructureError::Refused`]
/// for its only row.
pub fn delete_row(table: &mut Owned, address: &str, index: usize) -> Result<(), StructureError> {
    let places = table.places("tr");
    let count = places.len();
    let Some(&at) = places.get(index) else {
        return Err(no_row(address, index, count));
    };
    if count == 1 {
        return Err(StructureError::Refused(format!(
            "{address}: a table must keep at least one row"
        )));
    }
    let closed = table.clone().close();
    for region in regions(&closed) {
        if region.top == region.bottom || !(region.top..=region.bottom).contains(&index) {
            continue;
        }
        if index == region.top {
            // the first cell goes: its text and properties move down one row
            hand_over(table, (region.top, region.left), (region.top + 1, region.left));
        }
        let columns = span(region.left, region.right);
        clear(table, &span(region.top, region.bottom), &columns);
        let remaining: Vec<usize> = span(region.top, region.bottom)
            .into_iter()
            .filter(|r| *r != index)
            .collect();
        spell(table, &remaining, &columns);
    }
    table.remove(at);
    settle::deleted(table, &closed, Axis::Rows, index);
    Ok(())
}

/// `table` with an empty column put in before column `index` (at the right by default),
/// formatted as column `like` (by default the one to the left, the first when put first):
/// its place and its width, EMU.
///
/// # Errors
/// [`StructureError::Outside`] for a place or a `like` the table does not have.
pub fn insert_column(
    table: &mut Owned,
    address: &str,
    index: Option<usize>,
    like: Option<usize>,
) -> Result<(usize, i64), StructureError> {
    let grid_places = table.child("tblGrid").map(|g| g.places("gridCol")).unwrap_or_default();
    let count = grid_places.len();
    let position = index.unwrap_or(count);
    if position > count {
        return Err(StructureError::Outside(format!(
            "{address}: cannot insert a column at {position}"
        )));
    }
    let template = like.unwrap_or(position.saturating_sub(1));
    let Some(&grid_at) = grid_places.get(template) else {
        return Err(no_column(address, template, count));
    };
    let closed = table.clone().close();
    let before = regions(&closed);
    let Some(grid) = table.child("tblGrid") else {
        return Err(no_column(address, template, count));
    };
    let mut column = Owned::open(&*grid.read(grid_at).ok_or_else(|| no_column(address, template, count))?);
    refresh_ids(&mut column, &closed, "colId");
    let width = column.attr("w").and_then(py_int).unwrap_or(0);
    let tail = grid.tail(grid_at);
    put_copy(grid, &grid_places, position, column, &tail);
    for row_at in table.places("tr") {
        let Some(row) = table.at(row_at) else { continue };
        let cells = row.places("tc");
        let Some(&cell_at) = cells.get(template) else { continue };
        let Some(read) = row.read(cell_at) else { continue };
        let mut cell = Owned::open(&read);
        blank_cell(&mut cell);
        let tail = row.tail(cell_at);
        put_copy(row, &cells, position.min(cells.len()), cell, &tail);
    }
    let rows: Vec<usize> = (0..table.places("tr").len()).collect();
    for region in before {
        if region.left < position && position <= region.right {
            spell(
                table,
                rows.get(region.top..=region.bottom).unwrap_or_default(),
                &span(region.left, region.right + 1),
            );
        }
    }
    settle::inserted(table, &closed, Axis::Columns, position, template);
    Ok((position, width))
}

/// `table` without column `index`, a merged region it passes through shrunk: the width it
/// had, EMU.
///
/// # Errors
/// [`StructureError::Outside`] for a column the table does not have;
/// [`StructureError::Refused`] for its only column.
pub fn delete_column(table: &mut Owned, address: &str, index: usize) -> Result<i64, StructureError> {
    let grid_places = table.child("tblGrid").map(|g| g.places("gridCol")).unwrap_or_default();
    let count = grid_places.len();
    let Some(&grid_at) = grid_places.get(index) else {
        return Err(no_column(address, index, count));
    };
    if count == 1 {
        return Err(StructureError::Refused(format!(
            "{address}: a table must keep at least one column"
        )));
    }
    let closed = table.clone().close();
    for region in regions(&closed) {
        if region.left == region.right || !(region.left..=region.right).contains(&index) {
            continue;
        }
        if index == region.left {
            hand_over(table, (region.top, region.left), (region.top, region.left + 1));
        }
        let rows = span(region.top, region.bottom);
        clear(table, &rows, &span(region.left, region.right));
        let survivors: Vec<usize> = span(region.left, region.right)
            .into_iter()
            .filter(|c| *c != index)
            .collect();
        spell(table, &rows, &survivors);
    }
    let mut width = 0;
    if let Some(grid) = table.child("tblGrid") {
        width = grid
            .read(grid_at)
            .and_then(|g| attr(&g, "w").and_then(py_int))
            .unwrap_or(0);
    }
    for row_at in table.places("tr") {
        if let Some(row) = table.at(row_at) {
            if let Some(&cell_at) = row.places("tc").get(index) {
                row.remove(cell_at);
            }
        }
    }
    if let Some(grid) = table.child("tblGrid") {
        grid.remove(grid_at);
    }
    settle::deleted(table, &closed, Axis::Columns, index);
    Ok(width)
}

/// `table` with the cells of `area` merged: each covered cell's text appended to the first's
/// (row by row), the region spelled; one cell is no change.
///
/// # Errors
/// [`StructureError::Outside`] for an area outside the table; [`StructureError::Refused`] for
/// one that would cut through a merged region.
pub fn merge(table: &mut Owned, address: &str, area: Region) -> Result<(), StructureError> {
    let rows = table.places("tr").len();
    let columns = table.child("tblGrid").map_or(0, |g| g.places("gridCol").len());
    let Region {
        top,
        left,
        bottom,
        right,
    } = area;
    if !(top <= bottom && bottom < rows && left <= right && right < columns) {
        return Err(StructureError::Outside(format!(
            "{address}: ({top},{left})-({bottom},{right}) is outside the {rows}x{columns} table"
        )));
    }
    if top == bottom && left == right {
        return Ok(());
    }
    let closed = table.clone().close();
    for region in regions(&closed) {
        let inside = area.contains(region.top, region.left) && area.contains(region.bottom, region.right);
        let overlaps = !(region.bottom < top || region.top > bottom || region.right < left || region.left > right);
        if overlaps && !inside {
            return Err(StructureError::Refused(format!(
                "{address}: the merge would cut through the merged region Region(top={}, left={}, bottom={}, right={})",
                region.top, region.left, region.bottom, region.right
            )));
        }
    }
    for row in top..=bottom {
        for column in left..=right {
            if (row, column) != (top, left) {
                move_text(table, (row, column), (top, left));
            }
        }
    }
    spell(table, &span(top, bottom), &span(left, right));
    settle::reshaped(table, &closed, area);
    Ok(())
}

/// `table` with the merge covering `(row, column)` undone: its cells independent again.
///
/// # Errors
/// [`StructureError::Outside`] for a cell the table does not have.
pub fn split(table: &mut Owned, address: &str, row: usize, column: usize) -> Result<(), StructureError> {
    let closed = table.clone().close();
    if super::cell(&closed, row, column).is_none() {
        let rows = super::rows(&closed).count();
        let columns = super::grid_columns(&closed).count();
        return Err(StructureError::Outside(format!(
            "{address}: no cell ({row},{column}) in the {rows}x{columns} table"
        )));
    }
    let region = super::region_at(&closed, row, column);
    clear(
        table,
        &span(region.top, region.bottom),
        &span(region.left, region.right),
    );
    settle::reshaped(table, &closed, region);
    Ok(())
}

/// `first..=last`.
fn span(first: usize, last: usize) -> Vec<usize> {
    (first..=last).collect()
}

fn no_row(address: &str, row: usize, count: usize) -> StructureError {
    StructureError::Outside(format!("{address}: no row {row} in a {count}-row table"))
}

fn no_column(address: &str, column: usize, count: usize) -> StructureError {
    StructureError::Outside(format!("{address}: no column {column} in a {count}-column table"))
}

/// The cell `(row, column)` of `table`, opened.
pub(super) fn tc(table: &mut Owned, (row, column): (usize, usize)) -> Option<&mut Owned> {
    let at = *table.places("tr").get(row)?;
    let tr = table.at(at)?;
    let place = *tr.places("tc").get(column)?;
    tr.at(place)
}

/// `new` (a copy of the sibling whose text after it was `tail`) put in before the sibling at
/// `places[position]`, or after the last where `position` is past them (lxml's `addprevious`
/// and `addnext`: the copy takes the tail it was copied with).
fn put_copy(parent: &mut Owned, places: &[usize], position: usize, new: Owned, tail: &str) {
    let at = match places.get(position) {
        Some(&at) => at,
        None => places.last().map_or(usize::MAX, |&last| parent.after(last)),
    };
    let at = at.min(parent.len());
    parent.insert(at, new);
    if !tail.is_empty() {
        parent.insert_text(at + 1, tail);
    }
}

/// The merge spans cleared from the cells of `rows` x `columns`.
fn clear(table: &mut Owned, rows: &[usize], columns: &[usize]) {
    for &row in rows {
        for &column in columns {
            if let Some(cell) = tc(table, (row, column)) {
                clear_spans(cell);
            }
        }
    }
}

fn clear_spans(tc: &mut Owned) {
    for name in SPANS {
        tc.remove_attr(name);
    }
}

/// The region over `rows` x `columns` (each in order, not necessarily next to each other)
/// spelled as PowerPoint spells a merge (0.1's `_write_region`, `_write_region_columns`).
fn spell(table: &mut Owned, rows: &[usize], columns: &[usize]) {
    let (height, width) = (rows.len(), columns.len());
    for (i, &row) in rows.iter().enumerate() {
        for (j, &column) in columns.iter().enumerate() {
            let Some(cell) = tc(table, (row, column)) else { continue };
            clear_spans(cell);
            if i == 0 && height > 1 {
                cell.set_attr("rowSpan", &height.to_string());
            }
            if j == 0 && width > 1 {
                cell.set_attr("gridSpan", &width.to_string());
            }
            if j > 0 {
                cell.set_attr("hMerge", "1");
            }
            if i > 0 {
                cell.set_attr("vMerge", "1");
            }
        }
    }
}

/// A copied cell emptied, its formatting kept (0.1's `_blank_cell`): no spans; its first
/// paragraph alone, with its paragraph properties and its end's run properties -- made from
/// its first run's where it had none -- and nothing else.
pub(crate) fn blank_cell(tc: &mut Owned) {
    clear_spans(tc);
    let Some(body) = tc.child("txBody") else { return };
    let paragraphs = body.places("p");
    let Some((&first, rest)) = paragraphs.split_first() else {
        let like = body.name().clone();
        body.push(Owned::like(&like, "p"));
        return;
    };
    for &at in rest.iter().rev() {
        body.remove(at);
    }
    let Some(keep) = body.at(first) else { return };
    let mut run_properties: Option<Element> = None;
    for (at, name) in keep.elements() {
        if matches!(name.as_str(), "r" | "fld") && run_properties.is_none() {
            run_properties = keep
                .read(at)
                .and_then(|run| run.child_elements().find(|c| local(c) == "rPr").map(|p| (**p).clone()));
        }
    }
    for (at, name) in keep.elements().into_iter().rev() {
        if name != "pPr" && name != "endParaRPr" {
            keep.remove_with_space(at);
        }
    }
    if keep.place("endParaRPr").is_none() {
        if let Some(properties) = run_properties {
            let name = properties.name();
            let end = Element::new(
                Arc::new(QName::new(name.prefix(), "endParaRPr", name.namespace())),
                properties.namespaces().to_vec(),
                properties.attributes().to_vec(),
                properties.children().iter().cloned().collect(),
            );
            keep.push(Owned::open(&end));
        }
    }
}

/// The text of every `a:t` under `element`, one after another.
fn t_text(element: &Element) -> String {
    let mut out = String::new();
    for node in element.children().iter() {
        if let Node::Element(child) = node {
            if local(child) == "t" {
                out.push_str(&child.text_content());
            } else {
                out.push_str(&t_text(child));
            }
        }
    }
    out
}

/// The paragraphs of the cell at `source` that hold more than white space appended to the
/// cell at `origin` (an empty one there replaced), and the source emptied (0.1's
/// `_move_text`); a cell with no text body is left as it is.
fn move_text(table: &mut Owned, source: (usize, usize), origin: (usize, usize)) {
    let Some(body) = tc(table, source).and_then(|c| c.read_child("txBody")) else {
        return;
    };
    let paragraphs: Vec<Element> = body
        .child_elements()
        .filter(|p| local(p) == "p" && !t_text(p).trim_matches(py_space).is_empty())
        .map(|p| (**p).clone())
        .collect();
    if !paragraphs.is_empty() {
        if let Some(cell) = tc(table, origin) {
            let like = cell.name().clone();
            let at = cell.place("txBody").unwrap_or_else(|| {
                let mut new = Owned::like(&like, "txBody");
                new.push(Owned::like(&like, "bodyPr"));
                new.push(Owned::like(&like, "lstStyle"));
                let at = in_order(cell, "txBody");
                cell.insert(at, new);
                at
            });
            if let Some(target) = cell.at(at) {
                let existing = target.places("p");
                if let [only] = existing.as_slice() {
                    if target.read(*only).is_some_and(|p| t_text(&p).is_empty()) {
                        target.remove(*only);
                    }
                }
                for paragraph in &paragraphs {
                    target.push(Owned::open(paragraph));
                }
            }
        }
    }
    if let Some(cell) = tc(table, source) {
        blank_cell(cell);
    }
}

/// The place in a cell (`a:tc`: `a:txBody`, `a:tcPr`, `a:extLst`) where its child `name`
/// goes: before the first child ranked after it, else last.
fn in_order(cell: &Owned, name: &str) -> usize {
    const ORDER: [&str; 3] = ["txBody", "tcPr", "extLst"];
    let rank = |n: &str| ORDER.iter().position(|o| *o == n).unwrap_or(ORDER.len());
    cell.elements()
        .into_iter()
        .find(|(_, n)| rank(n) > rank(name))
        .map_or(cell.len(), |(at, _)| at)
}

/// The merge's first cell is going: its text body and properties replace those of the cell
/// taking its place (0.1's `_hand_over`).
fn hand_over(table: &mut Owned, origin: (usize, usize), successor: (usize, usize)) {
    for name in ["txBody", "tcPr"] {
        let mine = tc(table, origin).and_then(|c| c.read_child(name));
        let Some(cell) = tc(table, successor) else { return };
        if let Some(at) = cell.place(name) {
            cell.remove(at);
        }
        if let Some(mine) = mine {
            let at = in_order(cell, name);
            cell.insert(at, Owned::open(&mine));
        }
    }
}

/// A copied row or column given fresh PowerPoint ids (`a16:rowId`/`a16:colId` named `tag`):
/// one past the largest `table` holds (10000 where it holds none), counting up.
fn refresh_ids(copy: &mut Owned, table: &Element, tag: &str) {
    let mut used = Vec::new();
    collect_ids(table, tag, &mut used);
    let mut fresh = used.into_iter().max().unwrap_or(10000) + 1;
    renumber(copy, tag, &mut fresh);
}

fn is_id(name: &ooxml_xml::Name, tag: &str) -> bool {
    name.is(Some(A16), tag)
}

fn collect_ids(element: &Element, tag: &str, out: &mut Vec<i64>) {
    for child in element.child_elements() {
        if is_id(child.name(), tag) {
            if let Some(value) = attr(child, "val").and_then(py_int) {
                out.push(value);
            }
        }
        collect_ids(child, tag, out);
    }
}

fn renumber(element: &mut Owned, tag: &str, fresh: &mut i64) {
    if is_id(element.name(), tag) {
        element.set_attr("val", &fresh.to_string());
        *fresh += 1;
    }
    for (at, _) in element.elements() {
        if let Some(child) = element.at(at) {
            renumber(child, tag, fresh);
        }
    }
}

mod settle;
