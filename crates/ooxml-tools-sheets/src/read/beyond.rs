//! Owns: what a read of a sheet's range gives past its values (round 63, R2). The rows of a
//! range, whole columns or rows, or a whole sheet are clipped to the used range (the cells
//! with a value or a formula), but a note, a link or a merged area may lie past it, on cells
//! that hold nothing. The first page gives those inside the range asked for:
//! - `annotated`: each cell past the values with a comment or link asked for, as a row's
//!   cell gives it (blank, with its `comment` and `link`), in reading order. At most
//!   [`ANNOTATED`] are listed; past that, `cut.annotated` counts the rest and names the
//!   first not listed (rule 4).
//! - `merges` (with `merges`): the merged areas there that no row given meets.
//!
//! Must not: give a cell withheld from the model, or anything outside the range asked for.

use super::annotate::Annotations;
use super::found::Found;
use super::page::ReadValue;
use super::read_error;
use crate::call::BookCall;
use ooxml_sheets::address::{format_cell, format_range, Span};
use ooxml_sheets::Area;
use ooxml_tools::ToolError;
use serde_json::{Map, Value};

/// The most cells past the values one page lists.
pub(super) const ANNOTATED: usize = 100;

/// What lies past the values of a sheet's range read.
#[derive(Debug, Default)]
pub(super) struct Beyond {
    /// The cells with a comment or link asked for, as a read gives them.
    pub(super) annotated: Vec<Value>,
    /// How many were not listed, and the first of them.
    pub(super) more: Option<(usize, String)>,
    /// The merged areas no row of the read meets, as addresses.
    pub(super) merges: Vec<String>,
}

impl Beyond {
    /// What lies past the values of `found`, a sheet's range clipped to its used range: none
    /// for any other target. The annotations' texts are cut at `cap`.
    pub(super) fn of(
        call: &BookCall<'_>,
        found: &Found<'_>,
        annotations: &Annotations,
        (merges, cap): (bool, Option<usize>),
    ) -> Result<Beyond, ToolError> {
        let mut out = Beyond::default();
        let Some((sheet, written, whole, read)) = found.past_values() else {
            return Ok(out);
        };
        let withheld = found.withheld(call);
        let hidden = |cell: ooxml_sheets::Cell| {
            withheld
                .iter()
                .any(|(w, areas)| w == written && areas.iter().any(|a| inside(*a, cell)))
        };
        let cells: Vec<_> = annotations
            .cells(written, whole)
            .into_iter()
            .filter(|cell| !read.is_some_and(|a| inside(a, *cell)) && !hidden(*cell))
            .collect();
        for cell in cells.iter().take(ANNOTATED) {
            let place = (written.to_owned(), *cell);
            let mut json: Map<String, Value> = ReadValue::blank(place.clone()).json;
            annotations.add(&place, &mut json, cap);
            out.annotated.push(Value::Object(json));
        }
        if let Some(first) = cells.get(ANNOTATED) {
            out.more = Some((cells.len() - ANNOTATED, format_cell(written, first.row, first.column)));
        }
        if merges && sheet.holds_cells() {
            let facts = call
                .sources
                .facts(call.book, sheet, call.settings)
                .map_err(|e| read_error(call, e))?;
            out.merges = facts
                .merges
                .iter()
                .filter(|m| overlaps(**m, whole) && !read.is_some_and(|a| overlaps(**m, a)))
                .map(|m| format_range(written, Some(*m), Span::Cells))
                .collect();
        }
        Ok(out)
    }

    /// `room` (what a page's budget is measured on) with what [`Beyond::give`] adds.
    pub(super) fn room(&self, room: &mut Map<String, Value>) {
        if !self.annotated.is_empty() {
            room.insert("annotated".into(), Value::Array(self.annotated.clone()));
        }
        if self.more.is_some() {
            room.insert("annotated_cut".into(), Value::from("{\"count\": 0, \"from\": \"\"}"));
        }
        if !self.merges.is_empty() {
            room.insert(
                "merges_past_values".into(),
                self.merges.iter().map(|m| Value::from(m.as_str())).collect(),
            );
        }
    }

    /// `data` (a first page's) with what lies past the values: `annotated`, `cut.annotated`,
    /// and the merged areas added to `merges`.
    pub(super) fn give(self, data: &mut Map<String, Value>) {
        if !self.annotated.is_empty() {
            data.insert("annotated".into(), Value::Array(self.annotated));
        }
        if let Some((count, from)) = self.more {
            let mut more = Map::new();
            more.insert("count".into(), Value::from(count));
            more.insert("from".into(), Value::from(from));
            let cut = data
                .entry("cut")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(cut) = cut {
                cut.insert("annotated".into(), Value::Object(more));
            }
        }
        if !self.merges.is_empty() {
            let list = data
                .entry("merges")
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(list) = list {
                for merge in self.merges {
                    if !list.iter().any(|m| m.as_str() == Some(merge.as_str())) {
                        list.push(Value::from(merge));
                    }
                }
            }
        }
    }
}

fn inside(area: Area, cell: ooxml_sheets::Cell) -> bool {
    (area.first.row..=area.last.row).contains(&cell.row) && (area.first.column..=area.last.column).contains(&cell.column)
}

fn overlaps(one: Area, two: Area) -> bool {
    !(one.last.row < two.first.row
        || two.last.row < one.first.row
        || one.last.column < two.first.column
        || two.last.column < one.first.column)
}
