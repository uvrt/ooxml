//! Owns: `ppt_edit_table` (pptx-agent 0.1's): the table found ([`found_table`]), the call's
//! forms checked in 0.1's order, and its structure actions -- `set_cells` (each cell by
//! position or by label, [`find_label`]; its text written as `ppt_set_text` writes a cell,
//! the values written by reference kept), `insert_row`, `delete_row`, `insert_column`,
//! `delete_column`, `merge` and `split` (`ooxml_slides::table::structure`) -- with the table's
//! source record and its cells' facts following the change (`ooxml_slides::provenance`), the
//! frame kept in step with the grid (a row's height as drawn, through the layout; a column's
//! width), and the table as the reply reads it.
//!
//! `from` (T4c) and the sizing, formatting and style actions (T4b-2) wait for their ports,
//! refused as not supported; so does a slide's number by reference in a cell's text (T5).
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::add_table::again_without;
use super::{set_frame_extent, table_in, table_json, with_table};
use crate::args::{EditTable, EditTableAction, EditTableCells};
use crate::call::DeckCall;
use crate::checks::table_text_heights;
use crate::edit::{DeckEdit, Working};
use crate::read::compact::kind_word;
use crate::shapes::{change_shape, shape_at};
use crate::text::facts::{placed, Spot};
use crate::text::{names_a_slide_number, shape_options, waiting_form, write_cell_text, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::provenance::tags::{FACTS_TAG, PROVENANCE_TAG};
use ooxml_slides::provenance::{after_cells, after_column_delete, after_column_insert, after_rows, cells_moved, Moved};
use ooxml_slides::table::structure::{self, StructureError};
use ooxml_slides::table::{self as model, table_of, Region};
use ooxml_slides::Sheet;
use ooxml_slides_layout::fields::Clock;
use ooxml_tools::fold::loose;
use ooxml_tools::written::Written;
use ooxml_tools::{ArgEnum, Done, Failure, Refusal, ToolError, ToolResult, WayOut};
use ooxml_xml::view::{local, py_flat};
use serde_json::{json, Map, Value};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:edit_table";

/// `ppt_edit_table`.
pub fn edit_table(args: &EditTable, call: &DeckCall<'_>) -> ToolResult<Value> {
    let found = match found_table(call, &args.target) {
        Ok(found) => found,
        Err(error) => return ToolResult::failed(error),
    };
    if let Err(error) = forms(args, call) {
        return ToolResult::failed(error);
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = EditTableEdit {
        args,
        written: call.written,
        found: &found,
        clock: call.clock(),
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let address = address(&found);
    let mut done = Done::new(format!("{} on table {address}", args.action.as_str()));
    done.changed = edited
        .out
        .get("changed")
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    done.data = edited.out.get("table").cloned();
    ToolResult::done(done)
}

/// The frame's address, as 0.1 writes it (`256.7`).
fn address(found: &Found) -> String {
    format!("{}.{}", found.sheet, found.local)
}

/// The table `target` names (0.1's `_table`).
///
/// # Errors
/// 0.1's: the shape not found; a shape that holds no table, `invalid_arguments` at `target`
/// offering the sheet's graphic frames.
fn found_table(call: &DeckCall<'_>, target: &str) -> Result<Found, ToolError> {
    let found = shape_at(call.deck, target, "target")?;
    let element = found.element(call.deck);
    if element.as_deref().and_then(table_of).is_some() {
        return Ok(found);
    }
    let kind = kind_word(element.as_deref().map_or("", local));
    let sheet = found.sheet.to_string();
    let frames: Vec<String> = shape_options(call.deck, &found.part, &sheet)
        .into_iter()
        .filter(|o| o.contains("(graphic_frame"))
        .collect();
    let way_out = WayOut::names(frames).unwrap_or_else(|| WayOut::one(Value::from("ppt_add_table")));
    Err(ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{target} is a {kind}, not a table"),
        way_out,
    )
    .at("target"))
}

/// The forms checked before the action, in 0.1's order: `from` (with another action, or
/// beside `cells`; else waiting for T4c), `from`'s own options without it; then the actions
/// still waiting, and a slide's number by reference.
///
/// # Errors
/// As 0.1 refuses them; the waiting forms as not supported.
fn forms(args: &EditTable, call: &DeckCall<'_>) -> Result<(), ToolError> {
    let action = args.action;
    if args.from_.is_some() {
        if action != EditTableAction::SetCells {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{} takes no from; from is for set_cells", action.as_str()),
                WayOut::one(Value::from("set_cells")),
            )
            .at("from"));
        }
        if args.cells.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "from replaces cells: give one",
                WayOut::call(again_without(call, "cells")),
            )
            .at("cells"));
        }
        return Err(waiting_form("ppt_edit_table", "set_cells from a source"));
    }
    for (name, given) in [
        ("from_columns", args.from_columns.is_some()),
        ("header", args.header.is_some()),
        ("date_format", args.date_format.is_some()),
    ] {
        if given {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{name} is for from; give from too"),
                WayOut::call(again_without(call, name)),
            )
            .at(name));
        }
    }
    use EditTableAction as A;
    if matches!(
        action,
        A::SetWidths | A::SetHeights | A::FitRows | A::FormatCells | A::SetStyle | A::SetFlags
    ) {
        return Err(waiting_form("ppt_edit_table", action.as_str()));
    }
    if args
        .cells
        .iter()
        .flatten()
        .any(|c| names_a_slide_number(Some(&c.text), None))
    {
        return Err(waiting_form(
            "ppt_edit_table",
            "with a slide number by reference ({{slide:...}})",
        ));
    }
    Ok(())
}

/// A field an action needs, refused as 0.1 refuses it where it is missing.
fn need<'v, T>(action: EditTableAction, name: &str, value: Option<&'v T>) -> Result<&'v T, ToolError> {
    value.ok_or_else(|| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{} needs {name}", action.as_str()),
            WayOut::one(Value::from(name)),
        )
        .at(name)
    })
}

/// A whole number from the call (0 to 10000 by the schema) as an index.
fn index(value: i64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// The edit: the action taken, the records followed, the table read.
struct EditTableEdit<'a> {
    args: &'a EditTable,
    /// The values the host wrote into the cells' text by reference.
    written: &'a [Written],
    found: &'a Found,
    clock: Clock,
}

impl DeckEdit for EditTableEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let found = self.found;
        let address = address(found);
        let frame = Spot::of(found, None);
        let record = frame.record(working, PROVENANCE_TAG)?;
        let mut changed = vec![Value::from(address.clone())];
        let Acted { after, moved, gone } = self.act(working, record.as_ref(), &address, &mut changed)?;
        if after != record {
            frame.store(working, PROVENANCE_TAG, after.as_ref())?;
        }
        if let Some(moved) = moved {
            let kept = frame.record(working, FACTS_TAG)?;
            if let Some(facts) = cells_moved(kept.as_ref(), moved, &gone) {
                frame.store(working, FACTS_TAG, facts.as_ref())?;
            }
        }
        let element = table_in(working, &found.part, &found.local)?;
        let table = table_of(&element).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
        Ok(json!({
            "changed": changed,
            "table": table_json(working.deck(), &address, table)?,
        }))
    }
}

/// What an action did to the table's records: the table record after it, how its cells moved
/// (none: the facts stay), the cells written some other way (their facts go).
struct Acted {
    after: Option<Map<String, Value>>,
    moved: Option<Moved>,
    gone: Vec<(usize, usize)>,
}

impl Acted {
    fn new(after: Option<Map<String, Value>>, moved: Option<Moved>, gone: Vec<(usize, usize)>) -> Self {
        Self { after, moved, gone }
    }
}

impl EditTableEdit<'_> {
    /// The action taken on the table.
    fn act(
        &self,
        working: &mut Working,
        record: Option<&Map<String, Value>>,
        address: &str,
        changed: &mut Vec<Value>,
    ) -> Result<Acted, ToolError> {
        let address = address.to_owned();
        Ok(match self.args.action {
            EditTableAction::SetCells => {
                let cells = need(self.args.action, "cells", self.args.cells.as_ref())?;
                let written = self.set_cells(working, cells, changed)?;
                Acted::new(after_cells(record, &written), None, Vec::new())
            }
            EditTableAction::InsertRow => {
                let at = self.structure(working, |table| {
                    structure::insert_row(table, &address, self.args.index.map(index), self.args.like.map(index))
                })?;
                self.frame_to_rows(working)?;
                Acted::new(after_rows(record, at, 1), Some(Moved::RowIn(at)), Vec::new())
            }
            EditTableAction::DeleteRow => {
                let at = index(*need(self.args.action, "index", self.args.index.as_ref())?);
                self.structure(working, |table| structure::delete_row(table, &address, at))?;
                self.frame_to_rows(working)?;
                Acted::new(after_rows(record, at, -1), Some(Moved::RowOut(at)), Vec::new())
            }
            EditTableAction::InsertColumn => {
                let (at, width) = self.structure(working, |table| {
                    structure::insert_column(table, &address, self.args.index.map(index), self.args.like.map(index))
                })?;
                self.grow_frame(working, width)?;
                Acted::new(after_column_insert(record, at), Some(Moved::ColumnIn(at)), Vec::new())
            }
            EditTableAction::DeleteColumn => {
                let at = index(*need(self.args.action, "index", self.args.index.as_ref())?);
                let width = self.structure(working, |table| structure::delete_column(table, &address, at))?;
                self.grow_frame(working, -width)?;
                Acted::new(after_column_delete(record, at), Some(Moved::ColumnOut(at)), Vec::new())
            }
            EditTableAction::Merge => {
                let span = need(self.args.action, "span", self.args.span.as_ref())?;
                let area = Region {
                    top: index(span.row),
                    left: index(span.col),
                    bottom: index(span.to_row.unwrap_or(span.row)),
                    right: index(span.to_col.unwrap_or(span.col)),
                };
                self.structure(working, |table| structure::merge(table, &address, area))?;
                let merged: Vec<(usize, usize)> = (area.top..=area.bottom)
                    .flat_map(|row| (area.left..=area.right).map(move |column| (row, column)))
                    .collect();
                Acted::new(after_cells(record, &merged), Some(Moved::None), merged)
            }
            EditTableAction::Split => {
                let span = need(self.args.action, "span", self.args.span.as_ref())?;
                let (row, column) = (index(span.row), index(span.col));
                self.structure(working, |table| structure::split(table, &address, row, column))?;
                Acted::new(record.cloned(), None, Vec::new())
            }
            _ => {
                return Err(ToolError::internal(
                    "an action waiting for its port came through",
                    WHERE,
                ))
            }
        })
    }

    /// The table's structure changed by `change`: its answer, or its refusal in 0.1's code.
    fn structure<R>(
        &self,
        working: &mut Working,
        mut change: impl FnMut(&mut ooxml_xml::owned::Owned) -> Result<R, StructureError>,
    ) -> Result<R, ToolError> {
        let answer = change_shape(working, &self.found.part, &self.found.local, |frame, _| {
            let mut out = None;
            with_table(frame, |table| out = Some(change(table)));
            out
        })?;
        match answer {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) => {
                let shape = table_in(working, &self.found.part, &self.found.local)?;
                Err(refused(error, table_of(&shape)))
            }
            None => Err(ToolError::internal("the frame holds no table", WHERE)),
        }
    }

    /// The frame's height the rows' as drawn (0.1's `_frame_to_rows`): each row its stored
    /// height (a minimum) or its text's, where more; the stored heights off a slide.
    fn frame_to_rows(&self, working: &mut Working) -> Result<(), ToolError> {
        let found = self.found;
        let text = if matches!(found.sheet, Sheet::Slide(_)) {
            table_text_heights(&working.deck_now()?, &address(found), self.clock)
        } else {
            None
        };
        let element = table_in(working, &found.part, &found.local)?;
        let stored = table_of(&element).map(model::row_heights).unwrap_or_default();
        let total: i64 = match text {
            Some(text) if text.len() == stored.len() => stored.iter().zip(text).map(|(s, t)| (*s).max(t)).sum(),
            _ => stored.iter().sum(),
        };
        change_shape(working, &found.part, &found.local, |shape, _| {
            set_frame_extent(shape, None, Some(total));
            Some(())
        })?;
        Ok(())
    }

    /// The frame's width grown by `dx` EMU (0.1's `_grow_frame`).
    fn grow_frame(&self, working: &mut Working, dx: i64) -> Result<(), ToolError> {
        change_shape(working, &self.found.part, &self.found.local, |shape, _| {
            super::grow_frame_width(shape, dx);
            Some(())
        })?;
        Ok(())
    }

    /// `set_cells`: each cell found (by position or label, against the table as the cells
    /// before it left it) and its text written, keeping its formatting and the values written
    /// by reference; the cells written, in order.
    fn set_cells(
        &self,
        working: &mut Working,
        cells: &[EditTableCells],
        changed: &mut Vec<Value>,
    ) -> Result<Vec<(usize, usize)>, ToolError> {
        let found = self.found;
        let address = address(found);
        let mut written = Vec::new();
        for (i, cell) in cells.iter().enumerate() {
            let element = table_in(working, &found.part, &found.local)?;
            let table = table_of(&element).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
            let (row, column) = cell_of(table, &address, cell, i)?;
            let spot = Spot::of(found, Some((row, column)));
            let before = spot.text(working)?;
            write_cell_text(working, found, (row, column), &cell.text)?;
            let field = format!("cells[{i}]");
            let placed = placed(self.written, &field, None);
            spot.written(working, before.as_deref(), &placed)?;
            changed.push(Value::from(format!("{address}/cell{row},{column}")));
            written.push((row, column));
        }
        Ok(written)
    }
}

/// The cell `cell` (the `i`th of `set_cells`) names in `table`, as 0.1 finds it: each side by
/// position or by label.
///
/// # Errors
/// 0.1's: both or neither of a side; a position past the table; a label naming no row or
/// column, or more than one.
fn cell_of(
    table: &ooxml_xml::Element,
    address: &str,
    cell: &EditTableCells,
    i: usize,
) -> Result<(usize, usize), ToolError> {
    let rows = model::rows(table).count();
    let columns = model::grid_columns(table).count();
    for (given, label, side) in [
        (cell.row, cell.row_label.as_ref(), "row"),
        (cell.col, cell.col_label.as_ref(), "col"),
    ] {
        let label_name = format!("{side}_label");
        if given.is_some() && label.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("give {side} or {label_name}, not both"),
                WayOut::names([side.to_owned(), label_name.clone()]).unwrap_or_else(|| WayOut::one(Value::from(side))),
            )
            .at(format!("cells[{i}].{label_name}")));
        }
        if given.is_none() && label.is_none() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("give {side} (from 0) or {label_name}"),
                WayOut::names([side.to_owned(), label_name.clone()]).unwrap_or_else(|| WayOut::one(Value::from(side))),
            )
            .at(format!("cells[{i}].{side}")));
        }
    }
    let (row, column) = (cell.row.map(index), cell.col.map(index));
    if row.is_some_and(|r| r >= rows) || column.is_some_and(|c| c >= columns) {
        let shown = |v: Option<usize>| v.map_or_else(|| "*".to_owned(), |v| v.to_string());
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!(
                "no cell {},{}; the table is {rows}x{columns}",
                shown(row),
                shown(column)
            ),
            size_way_out(rows, columns),
        )
        .at(format!("cells[{i}]")));
    }
    let row = match (row, &cell.row_label) {
        (Some(row), _) => row,
        (None, Some(label)) => find_label(
            label,
            &model::row_labels(table, 0),
            "row",
            &format!("{address} (labels in column 0)"),
        )?,
        (None, None) => 0,
    };
    let column = match (column, &cell.col_label) {
        (Some(column), _) => column,
        (None, Some(label)) => find_label(
            label,
            &model::column_labels(table, 0),
            "column",
            &format!("{address} (labels in row 0)"),
        )?,
        (None, None) => 0,
    };
    if model::cell(table, row, column).is_none() {
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!("{address}: no cell ({row},{column})"),
            size_way_out(rows, columns),
        ));
    }
    Ok((row, column))
}

/// The one of `texts` (by position) that reads `label` (0.1's `find_label`): matched with its
/// white space collapsed, else -- where that finds none -- loosely (NFKC, case folded); either
/// pass must find exactly one.
///
/// # Errors
/// `label_not_found` in 0.1's words listing the labels; a text holding characters newer than
/// Unicode 15.0 (where the loose pass could differ from 0.1's) as not supported.
pub(crate) fn find_label(label: &str, texts: &[String], what: &str, place: &str) -> Result<usize, ToolError> {
    let candidates: Vec<String> = texts.iter().filter(|t| !t.is_empty()).map(|t| py_flat(t)).collect();
    let plural = format!("{what}s");
    for folding in [false, true] {
        let normalise = |text: &str| {
            let flat = py_flat(text);
            if folding {
                loose(&flat)
            } else {
                Some(flat)
            }
        };
        let Some(wanted) = normalise(label) else {
            return Err(newer_characters());
        };
        let mut hits = Vec::new();
        for (k, text) in texts.iter().enumerate() {
            match normalise(text) {
                Some(have) if have == wanted => hits.push(k),
                Some(_) => {}
                None => return Err(newer_characters()),
            }
        }
        match hits.as_slice() {
            [one] => return Ok(*one),
            [] => {}
            _ => {
                let listed: Vec<String> = hits.iter().map(ToString::to_string).collect();
                return Err(label_error(
                    format!(
                        "{place}: {} names {} {plural} ({}); give the position instead, or make the labels unique",
                        repr_str(label),
                        hits.len(),
                        listed.join(", ")
                    ),
                    &candidates,
                ));
            }
        }
    }
    let listed: Vec<String> = candidates.iter().map(|t| repr_str(t)).collect();
    let listed = if listed.is_empty() {
        "unlabelled".to_owned()
    } else {
        listed.join(", ")
    };
    Err(label_error(
        format!("{place}: no {what} {}; the {plural} are {listed}", repr_str(label)),
        &candidates,
    ))
}

/// A label naming nothing, or more than one thing: `label_not_found` with the labels there
/// are (0.1's `LabelError` as its tools map it).
fn label_error(message: String, candidates: &[String]) -> ToolError {
    let error = ToolError::failure(Failure::LabelNotFound, message);
    match WayOut::names(candidates.iter().take(50).cloned()) {
        Some(way_out) => error.with_way_out(way_out),
        None => error,
    }
}

fn newer_characters() -> ToolError {
    waiting_form(
        "ppt_edit_table",
        "with a label holding characters newer than Unicode 15.0",
    )
}

/// The way out of a position past the table: its size.
fn size_way_out(rows: usize, columns: usize) -> WayOut {
    WayOut::one(json!({"rows": rows, "columns": columns}))
}

/// A structure change the table refused, in 0.1's code and words (an `IndexError` is
/// `not_found`, an `ArgumentError` `invalid_arguments`), with the table's size as the way
/// out.
fn refused(error: StructureError, table: Option<&ooxml_xml::Element>) -> ToolError {
    let rows = table.map_or(0, |t| model::rows(t).count());
    let columns = table.map_or(0, |t| model::grid_columns(t).count());
    match error {
        StructureError::Outside(message) => ToolError::refusal(Refusal::NotFound, message, size_way_out(rows, columns)),
        StructureError::Refused(message) => {
            let merged: Vec<Value> = table
                .map(model::regions)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r.top != r.bottom || r.left != r.right)
                .map(|r| json!({"row": r.top, "col": r.left, "to_row": r.bottom, "to_col": r.right}))
                .collect();
            let way_out = WayOut::options(merged).unwrap_or_else(|| size_way_out(rows, columns));
            ToolError::refusal(Refusal::InvalidArguments, message, way_out)
        }
    }
}

#[cfg(test)]
mod tests;
