//! Owns: a page's formulas whose text reaches a cell hidden from the model, given without
//! their text (`formula_withheld`), as xlsx-agent 0.1.43's `Workbook._formulas_withheld`
//! judged them ([`Regions::formula_withheld`]): a shared group whole, by its first cell's text
//! and the range it fills.
//!
//! Known limit: a declared table over several sheets has no shared groups (its read keeps
//! none: `ooxml_sheets::source::grid`), so each of its shared formula cells is judged by its
//! own text at its own cell, not by its group's as 0.1 judged it.
//!
//! Must not: give a formula's text anywhere.

use super::page::ReadValue;
use crate::call::BookCall;
use ooxml_sheets::cells::{area_of, SharedGroups};
use ooxml_sheets::{Area, Cell};
use serde_json::Value;

/// `rows` with the text of each formula that reaches a cell hidden from the model left out;
/// `groups` the shared groups the pass over them passed.
pub(super) fn judged(call: &BookCall<'_>, rows: &mut [Vec<ReadValue>], groups: &SharedGroups) {
    for value in rows.iter_mut().flatten() {
        if value.json.get("formula") != Some(&Value::Bool(true)) {
            continue;
        }
        let Some(sheet) = call
            .book
            .sheets()
            .iter()
            .find(|s| s.written() == value.place.0)
            .map(|s| s.name.clone())
        else {
            continue;
        };
        let shared_from = value.json.get("shared_from").and_then(Value::as_str).map(str::to_owned);
        let anchor = shared_from.clone().unwrap_or_else(|| value.a().to_owned());
        let (text, fill) = match groups.get(&anchor) {
            Some((text, fill)) => (Some(text.clone()), fill.as_deref().and_then(area_of)),
            None => (value.formula_text.clone(), None),
        };
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            continue;
        };
        let cell = value.place.1;
        let fill = fill.or_else(|| {
            // a group without its range: from its first cell to this one
            shared_from.as_ref()?;
            let first = area_of(anchor.rsplit_once('!').map_or(anchor.as_str(), |(_, c)| c))?.first;
            Some(Area {
                first,
                last: Cell {
                    row: first.row.max(cell.row),
                    column: first.column.max(cell.column),
                },
            })
        });
        let origin = fill.map_or(cell, |f| f.first);
        if call
            .regions
            .formula_withheld(call.book, call.sources, &text, &sheet, origin, fill)
        {
            value.formula_text = None;
            value.formula_withheld = true;
        }
    }
}
