//! Owns: `xlsx_format`'s `merge` (round 61): each target merged as Excel's Merge Cells merges
//! it, or with `false` the merged areas the targets meet split as Excel's Unmerge splits them.
//!
//! Measured (excel/observations/merge-excel.json, Excel for Mac 16.106, en_US):
//! - Merge keeps only the first cell's value: every other value goes (said in the reply's
//!   `dropped` and a note, never silently). Every cell of the area is written with the first
//!   cell's format (made where the sheet had none), but for its border: the outline keeps
//!   each side every cell along it draws alike, and nothing else ([`CellFormats::merged`]).
//! - Unmerge takes the area away and changes no cell: values and formats stay as they are.
//!   To give every cell of the area its first cell's format, as a template Excel merged
//!   already has, give `like` with the first cell in the same call.
//!
//! Refused before anything changes, every problem together (rule 2, each with the way out): a
//! target that is not a range of cells, a protected sheet, a merged area met only in part, two
//! targets that meet, a table or an array formula in the area, a shared formula's first cell
//! among the values dropped.
//!
//! Must not: name a dropped cell's value.

use super::{guard, internal, label, targets, Part, Problems, Target};
use crate::call::BookCall;
use crate::edit::Head;
use crate::ranges::{by_sheet, capped};
use ooxml_sheets::address::Span;
use ooxml_sheets::write::{CellFormats, CellWrite, Edges, MergedSides};
use ooxml_sheets::{Area, Cell, WorkbookWriter};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Each target merged (`true`) or its merged areas split.
pub(super) fn merge(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    given: &[String],
    merge: bool,
) -> Result<Part, ToolError> {
    if merge {
        merged(head, call, writer, given)
    } else {
        split(head, call, writer, given)
    }
}

/// Every reason `found` cannot be merged, each with its way out (rule 2).
fn refusals(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    found: &[Target<'_>],
    problems: &mut Problems,
) -> Result<(), ToolError> {
    let tables = head.book.tables().map_err(internal)?;
    for (i, item) in found.iter().enumerate() {
        guard(head, call, item, None, false, problems)?;
        let name = item.sheet.stored_name();
        for area in writer.merges(name).map_err(internal)? {
            if meets(area, item.area) && !inside(area, item.area) {
                let whole = area.reference().unwrap_or_default();
                problems.add(
                    "merged_cell",
                    &item.text,
                    format!(
                        "it meets the merged area {whole} only in part: take the target over it whole, or split it \
                         first (merge false on {}!{whole})",
                        label(item.sheet)
                    ),
                );
            }
        }
        if found
            .iter()
            .take(i)
            .any(|other| other.sheet.name == item.sheet.name && meets(other.area, item.area))
        {
            problems.add(
                "bad_target",
                &item.text,
                "it meets another target: merge areas that do not meet",
            );
        }
        for table in tables.iter().filter(|t| t.sheet == item.sheet.name) {
            if table.area.is_some_and(|a| meets(a, item.area)) {
                problems.add(
                    "table_overlap",
                    &item.text,
                    format!("table {} is there: Excel merges no cells of a table", table.name),
                );
            }
        }
        let facts = head
            .sources
            .facts(head.book, item.sheet, head.settings)
            .map_err(|e| ToolError::internal(e.message, super::WHERE))?;
        if facts.arrays.iter().any(|a| meets(*a, item.area)) {
            problems.add(
                "array_formula",
                &item.text,
                "an array formula is there, written as a whole",
            );
        }
        for cell in writer.cells_in(name, item.area).map_err(internal)? {
            let content = writer.content(name, cell).map_err(internal)?;
            let master = content.formula_type.as_deref() == Some("shared")
                && content.formula.as_deref().is_some_and(|f| !f.is_empty());
            if master && cell != item.area.first {
                let at = format!("{}!{}", label(item.sheet), cell.reference().unwrap_or_default());
                problems.add(
                    "shared_formula",
                    &at,
                    "merging would drop the first formula of a shared group other cells read: write those cells' \
                     formulas first (xlsx_set_cells)",
                );
            }
        }
    }
    Ok(())
}

/// Whether two areas share a cell.
fn meets(a: Area, b: Area) -> bool {
    !(a.last.row < b.first.row
        || b.last.row < a.first.row
        || a.last.column < b.first.column
        || b.last.column < a.first.column)
}

/// Whether `inner` lies wholly inside `outer`.
fn inside(inner: Area, outer: Area) -> bool {
    outer.contains(inner.first) && outer.contains(inner.last)
}

fn merged(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    given: &[String],
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    let found = targets(head, given, &[Span::Cells], &mut problems);
    refusals(head, call, writer, &found, &mut problems)?;
    problems.refuse_any(call)?;
    let mut changed = 0u64;
    let mut areas = Vec::new();
    let mut dropped: Vec<(String, u32, u32)> = Vec::new();
    let mut formats = CellFormats::default();
    for item in &found {
        if item.area.first == item.area.last {
            continue;
        }
        let name = item.sheet.stored_name();
        let sheet = label(item.sheet);
        let anchor = writer.style(name, item.area.first, true).map_err(internal)?;
        let sides = outline_sides(writer, &mut formats, name, item.area)?;
        let mut memo: HashMap<Edges, u32> = HashMap::new();
        for cell in item.area.cells() {
            let edges = edges_of(item.area, cell);
            let style = if let Some(style) = memo.get(&edges) {
                *style
            } else {
                let made = formats.merged(writer, anchor, &sides, edges).map_err(internal)?;
                memo.insert(edges, made);
                made
            };
            if cell == item.area.first {
                changed += u64::from(writer.set_style(name, cell, style).map_err(internal)?);
                continue;
            }
            if !writer.is_empty(name, cell).map_err(internal)? {
                dropped.push((sheet.clone(), cell.row, cell.column));
            }
            changed += u64::from(
                writer
                    .write(name, cell, &CellWrite::Blank, Some(style))
                    .map_err(internal)?,
            );
        }
        let mut kept: Vec<Area> = writer
            .merges(name)
            .map_err(internal)?
            .into_iter()
            .filter(|a| !inside(*a, item.area))
            .collect();
        kept.push(item.area);
        changed += u64::from(writer.put_merges(name, &kept).map_err(internal)?);
        areas.push(Value::from(item.text.as_str()));
    }
    let mut out = Map::new();
    let mut notes = Vec::new();
    if areas.is_empty() {
        notes.push("a single cell is not merged: nothing to merge".to_owned());
    }
    out.insert("merged".into(), Value::Array(areas));
    if !dropped.is_empty() {
        let grouped = by_sheet(dropped.iter().map(|(s, r, c)| (s.as_str(), *r, *c)));
        let (listed, _, _) = capped(&grouped);
        let map: Map<String, Value> = listed.into_iter().map(|(s, r)| (s, Value::from(r))).collect();
        out.insert("dropped".into(), Value::Object(map));
        notes.push(format!(
            "{} cell value(s) dropped (dropped): a merged area keeps only its first cell's value, as Excel merges",
            dropped.len()
        ));
    }
    Ok(Part { out, changed, notes })
}

fn split(
    head: &Head<'_>,
    call: &BookCall<'_>,
    writer: &mut WorkbookWriter,
    given: &[String],
) -> Result<Part, ToolError> {
    let mut problems = Problems::default();
    let found = targets(head, given, &[Span::Cells, Span::Columns, Span::Rows], &mut problems);
    for item in &found {
        guard(head, call, item, None, false, &mut problems)?;
    }
    problems.refuse_any(call)?;
    let mut changed = 0u64;
    let mut split = Vec::new();
    for item in &found {
        let name = item.sheet.stored_name();
        let (gone, kept): (Vec<Area>, Vec<Area>) = writer
            .merges(name)
            .map_err(internal)?
            .into_iter()
            .partition(|a| meets(*a, item.area));
        for area in &gone {
            let whole = area.reference().unwrap_or_default();
            split.push(Value::from(format!("{}!{whole}", label(item.sheet))));
        }
        if writer.put_merges(name, &kept).map_err(internal)? {
            changed += gone.len() as u64;
        }
    }
    let mut notes = Vec::new();
    if split.is_empty() {
        notes.push("no merged area there: nothing to split".to_owned());
    }
    let mut out = Map::new();
    out.insert("split".into(), Value::Array(split));
    Ok(Part { out, changed, notes })
}

/// The sides of `area` `cell` is on.
fn edges_of(area: Area, cell: Cell) -> Edges {
    Edges {
        top: cell.row == area.first.row,
        bottom: cell.row == area.last.row,
        left: cell.column == area.first.column,
        right: cell.column == area.last.column,
    }
}

/// The outline sides `area` keeps once merged, from the formats its edge cells have now
/// ([`CellFormats::merged_sides`]).
fn outline_sides(
    writer: &mut WorkbookWriter,
    formats: &mut CellFormats,
    name: &str,
    area: Area,
) -> Result<MergedSides, ToolError> {
    let (first, last) = (area.first, area.last);
    let line = |cells: Vec<Cell>, writer: &mut WorkbookWriter| -> Result<Vec<u32>, ToolError> {
        cells
            .into_iter()
            .map(|cell| writer.style(name, cell, true).map_err(internal))
            .collect()
    };
    let row = |r: u32| {
        (first.column..=last.column)
            .map(move |column| Cell { row: r, column })
            .collect()
    };
    let column = |c: u32| (first.row..=last.row).map(move |row| Cell { row, column: c }).collect();
    let top = line(row(first.row), writer)?;
    let bottom = line(row(last.row), writer)?;
    let left = line(column(first.column), writer)?;
    let right = line(column(last.column), writer)?;
    formats
        .merged_sides(writer, [&top, &bottom, &left, &right])
        .map_err(internal)
}
