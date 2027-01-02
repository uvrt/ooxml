//! Owns: the table tools (pptx-agent 0.1's `tools/tables.py`): `ppt_add_table` and its
//! measure form ([`add_table`], [`measure_table`]), `ppt_edit_table` ([`edit_table`], and its
//! `fit_rows` to a given end: [`fit_end`], its `fit_columns`: [`fit_columns`]); what they share -- a style a call names
//! found in the deck ([`style_id`]), a table as the reply reads it ([`table_json`]), the
//! size limits ([`MAX_ROWS`], [`MAX_COLUMNS`], [`MAX_CELLS`]), a placed table's rows
//! set to their text's height ([`fit_rows`]), and where its cells stand on the slide
//! ([`cell_places`]), with what ties a shape to one ([`cell_table`]).
//!
//! Must not: lay a row out (ooxml-slides-layout's, through [`crate::checks::table_text_heights`]),
//! or know a table's XML beyond `ooxml_slides::table` and `ooxml_slides::new_shapes`.

mod add_table;
pub(crate) mod cell_places;
pub(crate) mod cell_table;
mod continued;
pub(crate) mod default_size;
mod edit_table;
mod fit_columns;
mod fit_end;
pub(crate) mod from;
mod measure;
mod news;

pub use add_table::add_table;
pub use edit_table::edit_table;
pub use measure::measure_table;

use crate::checks::table_text_heights;
use crate::checks::Measuring;
use crate::edit::Working;
use crate::read::sheet::pt;
use crate::shapes::change_shape;
use ooxml_base::pystr::py_int;
use ooxml_slides::table::{self as model, table_of};
use ooxml_slides::table_styles::{TableStyleMissing, BUILTIN_NAMES};
use ooxml_slides::Deck;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use serde_json::{json, Value};

/// The most rows a table takes, the header included (0.1's `MAX_ROWS`).
pub const MAX_ROWS: i64 = 200;
/// The most columns a table takes (0.1's `MAX_COLUMNS`).
pub const MAX_COLUMNS: i64 = 50;
/// The most cells a table takes (0.1's `MAX_CELLS`).
pub const MAX_CELLS: i64 = 5000;

/// The rows, columns and cells a reply lists at most (0.1's `table_json`).
const LISTED_ROWS: usize = 40;
const LISTED_COLUMNS: usize = 10;

/// Where the table tools' internal errors say they came from.
const WHERE: &str = "tools-slides:tables";

/// The id of the style `style` names (0.1's `_style_id`); `None` where none is named.
///
/// # Errors
/// `not_found` at `style` in 0.1's words, offering the deck's own styles' names (else the
/// built-in default's); a deck whose styles cannot be read, as an internal error.
pub(crate) fn style_id(deck: &Deck, style: Option<&str>) -> Result<Option<String>, ToolError> {
    let Some(style) = style else {
        return Ok(None);
    };
    let found = deck
        .find_table_style(style)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let missing = match found {
        Ok(id) => return Ok(Some(id)),
        Err(missing) => missing,
    };
    let message = match &missing {
        TableStyleMissing::Blank => format!(
            "a table style is a name or a {{GUID}}, not {}",
            ooxml_base::pyfmt::repr_str(style)
        ),
        TableStyleMissing::Id(id) => format!(
            "no table style {id} in this deck or built into PowerPoint (PowerPoint would draw the table with no \
             style); deck.table_styles lists them"
        ),
        TableStyleMissing::Name { given, own } => format!(
            "no table style named {}; the deck's own: {}; built in: {BUILTIN_NAMES}",
            ooxml_base::pyfmt::repr_str(given),
            if own.is_empty() {
                "none".to_owned()
            } else {
                own.join(", ")
            }
        ),
    };
    let own: Vec<String> = deck
        .table_style_entries()
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
        .into_iter()
        .filter(|e| !e.builtin && !e.name.is_empty())
        .take(50)
        .map(|e| e.name)
        .collect();
    // a deck with no styles of its own: the built-in default, which PowerPoint gives a new table
    let way_out = WayOut::names(own).unwrap_or_else(|| WayOut::one(Value::from("Medium Style 2 - Accent 1")));
    Err(ToolError::refusal(Refusal::NotFound, message, way_out).at("style"))
}

/// The table `table` in the frame at `address` as the model reads it (0.1's `table_json`):
/// its size, its style's name (or id), the flags that are on, each row's stored height in
/// points (a minimum), its labels, and its cells' text (40 rows of 10 at most).
///
/// # Errors
/// A deck whose styles cannot be read, as an internal error.
pub(crate) fn table_json(deck: &Deck, address: &str, table: &Element) -> Result<Value, ToolError> {
    let rows = model::rows(table).count();
    let columns = model::grid_columns(table).count();
    let cells: Vec<Vec<String>> = (0..rows.min(LISTED_ROWS))
        .map(|row| {
            (0..columns.min(LISTED_COLUMNS))
                .map(|column| model::cell_text(table, row, column))
                .collect()
        })
        .collect();
    let style = match model::style_id(table) {
        Some(id) => {
            let entry = deck
                .table_style_of(&id)
                .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
            // an id neither the deck nor PowerPoint has is named by itself
            Value::from(entry.map(|e| e.name).filter(|n| !n.is_empty()).unwrap_or(id))
        }
        None => Value::Null,
    };
    let heights: Vec<Value> = model::row_heights(table)
        .into_iter()
        .take(LISTED_ROWS)
        .map(pt)
        .collect();
    Ok(json!({
        "address": address,
        "rows": rows,
        "columns": columns,
        "style": style,
        "flags": model::flags(table).names(),
        "heights": heights,
        "column_labels": model::column_labels(table, 0),
        "row_labels": model::row_labels(table, 0),
        "cells": cells,
    }))
}

/// The frame `local` of `part` and its table, as the edit has left them.
///
/// # Errors
/// As [`Working::tree`]; a frame that is gone or holds no table, as an internal error.
pub(crate) fn table_in(working: &mut Working, part: &str, local: &str) -> Result<Element, ToolError> {
    working.reads_shape(part, local);
    let tree = working.tree(part)?;
    let root = tree.root();
    ooxml_slides::ShapeIndex::of_part(root)
        .find(local)
        .and_then(|f| ooxml_slides::reshape::shape_at(root, &f.path))
        .filter(|frame| table_of(frame).is_some())
        .cloned()
        .ok_or_else(|| ToolError::internal(format!("{part} has no table {local}"), WHERE))
}

/// A placed table's rows set to their text's height (0.1's `Table.fit_rows` with every row):
/// each row's height its text needs, laid out as PowerPoint draws it; with `fill` and a
/// `height` (EMU) the room below the rows shared evenly among the body rows (every row but the
/// header, when the Header Row flag is on), the remainder to the first; the frame's height
/// the rows' sum. The rows' heights as stored.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn fit_rows(
    working: &mut Working,
    (part, address): (&str, &str),
    local: &str,
    height: Option<i64>,
    fill: bool,
    measuring: Measuring<'_>,
) -> Result<Vec<i64>, ToolError> {
    let measured = table_text_heights(&working.deck_now()?, address, measuring);
    working.reads_design(part);
    let frame = table_in(working, part, local)?;
    let count = table_of(&frame).map_or(0, |t| model::rows(t).count());
    let header = table_of(&frame).is_some_and(|t| model::flags(t).on("first_row")) && count > 1;
    let mut heights = measured.filter(|h| h.len() == count).unwrap_or_else(|| vec![0; count]);
    let spare = height.map_or(0, |h| h - heights.iter().sum::<i64>());
    let body = i64::try_from(count - usize::from(header)).unwrap_or(0);
    if fill && spare > 0 && body > 0 {
        let (share, rest) = (spare.div_euclid(body), spare.rem_euclid(body));
        for (index, slot) in heights.iter_mut().enumerate().skip(usize::from(header)) {
            let at = i64::try_from(index - usize::from(header)).unwrap_or(i64::MAX);
            *slot += share + i64::from(at < rest);
        }
    }
    let total: i64 = heights.iter().sum();
    let rows: Vec<(usize, i64)> = heights.iter().copied().enumerate().collect();
    change_shape(working, part, local, |shape, _| {
        with_table(shape, |table| model::set_row_heights(table, &rows));
        set_frame_extent(shape, None, Some(total));
        Some(())
    })?;
    Ok(heights)
}

/// The placeholders an edit's answer `out` says it removed.
fn removed(out: &Value) -> Vec<String> {
    let ids = out.get("removed").and_then(Value::as_array).into_iter().flatten();
    ids.filter_map(Value::as_str).map(str::to_owned).collect()
}

/// `shape` (a graphic frame, opened) with `change` made to its `a:tbl`.
pub(crate) fn with_table(shape: &mut Owned, change: impl FnOnce(&mut Owned)) {
    if let Some(table) = shape
        .child("graphic")
        .and_then(|g| g.child("graphicData"))
        .and_then(|d| d.child("tbl"))
    {
        change(table);
    }
}

/// `shape` (a graphic frame, opened) with its `p:xfrm/a:ext` `cx` and `cy` set where given.
pub(crate) fn set_frame_extent(shape: &mut Owned, cx: Option<i64>, cy: Option<i64>) {
    let Some(extent) = shape.child("xfrm").and_then(|x| x.child("ext")) else {
        return;
    };
    for (name, value) in [("cx", cx), ("cy", cy)] {
        if let Some(value) = value {
            extent.set_attr(name, &value.to_string());
        }
    }
}

/// `shape`'s frame width grown by `dx` EMU, never below 0 (0.1's `_grow_frame`).
pub(crate) fn grow_frame_width(shape: &mut Owned, dx: i64) {
    if dx == 0 {
        return;
    }
    let width = shape
        .child("xfrm")
        .and_then(|x| x.child("ext"))
        .and_then(|e| e.attr("cx").and_then(py_int));
    if let Some(width) = width {
        set_frame_extent(shape, Some((width + dx).max(0)), None);
    }
}

#[cfg(test)]
mod tests;
