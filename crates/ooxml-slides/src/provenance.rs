//! Owns: the records a deck keeps of where its values came from, as pptx-agent 0.1 keeps
//! them (`edit/provenance.py`), in its shapes' tags parts ([`tags`]): a shape's or a table's
//! text facts -- values written by reference, each an `ooxml_provenance` fact with its place
//! (`p`, `at`) in the shape's or table cell's text (and the cell, `cell`), in one
//! `{"v":1,"facts":[...],"labels":[...]}` record -- and how they follow a write of that text
//! ([`facts_written`]); and how a table's source record follows a write of its cells without
//! a source ([`after_cells`]).
//!
//! Must not: read a shape's text (the edit gives the texts), or write a package but through
//! [`tags`].

pub mod tags;

use ooxml_provenance::facts::{facts_after_edit, facts_found, labels_after_edit, labels_found};
use ooxml_provenance::VERSION;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// A table cell: `(row, column)`.
pub type Cell = (usize, usize);

/// The entries of `record`'s `key` (`facts` or `labels`) that are objects, as kept.
#[must_use]
pub fn listed(record: Option<&Map<String, Value>>, key: &str) -> Vec<Value> {
    record
        .and_then(|r| r.get(key))
        .and_then(Value::as_array)
        .map(|items| items.iter().filter(|i| i.is_object()).cloned().collect())
        .unwrap_or_default()
}

/// A fact's (or label's) cell, where it names one.
fn cell_key(fact: &Value) -> Option<Cell> {
    let cell = fact.get("cell")?.as_array()?;
    match cell.as_slice() {
        [row, column] if row.is_i64() && column.is_i64() => Some((
            usize::try_from(row.as_i64()?).ok()?,
            usize::try_from(column.as_i64()?).ok()?,
        )),
        _ => None,
    }
}

/// `fact` without its `cell`.
fn without_cell(fact: &Value) -> Value {
    let mut out = fact.clone();
    if let Some(object) = out.as_object_mut() {
        object.remove("cell");
    }
    out
}

/// `fact` with its `cell` (last).
fn with_cell(fact: &Value, cell: Cell) -> Value {
    let mut out = fact.clone();
    if let Some(object) = out.as_object_mut() {
        object.insert("cell".into(), Value::from(vec![cell.0, cell.1]));
    }
    out
}

/// A fact's place, for its order.
fn place_of(fact: &Value) -> (u64, u64) {
    let at = |key: &str| fact.get(key).and_then(Value::as_u64).unwrap_or(0);
    (at("p"), at("at"))
}

/// The record that keeps `facts` and `labels` (0.1's `store_facts`); `None`, none of either:
/// the tag goes.
#[must_use]
pub fn facts_record(facts: Vec<Value>, labels: Vec<Value>) -> Option<Map<String, Value>> {
    if facts.is_empty() && labels.is_empty() {
        return None;
    }
    let mut record = Map::new();
    record.insert("v".into(), Value::from(VERSION));
    record.insert("facts".into(), Value::Array(facts));
    if !labels.is_empty() {
        record.insert("labels".into(), Value::Array(labels));
    }
    Some(record)
}

/// The facts record of a shape (`kept`, as its tag holds it) after the text of the shape, or
/// of its `cell`, went from `before` to `after` (0.1's `facts_written`): its facts the edit
/// did not touch stay, moved; `new` (facts with their `p` and `at` in `after`) are added where
/// their text is, in place of a kept one at the same place; its labels follow as labels do.
/// `None` where nothing is to be stored; `Some(None)` drops the record.
#[must_use]
pub fn facts_written(
    kept: Option<&Map<String, Value>>,
    cell: Option<Cell>,
    before: &str,
    after: &str,
    new: &[Value],
) -> Option<Option<Map<String, Value>>> {
    let facts = listed(kept, "facts");
    let (mine, others): (Vec<Value>, Vec<Value>) = facts.iter().cloned().partition(|f| cell_key(f) == cell);
    let mine: Vec<Value> = mine.iter().map(without_cell).collect();
    let labelled = labels_written(kept, cell, before, after);
    if mine.is_empty() && new.is_empty() {
        return labelled.map(|labels| facts_record(facts, labels));
    }
    let survivors = facts_after_edit(&mine, before, after);
    let added = facts_found(new, after);
    let places: BTreeSet<(u64, u64)> = added.iter().map(place_of).collect();
    let mut merged: Vec<Value> = survivors
        .into_iter()
        .filter(|f| !places.contains(&place_of(f)))
        .chain(added)
        .collect();
    merged.sort_by_key(place_of);
    if let Some(cell) = cell {
        merged = merged.iter().map(|f| with_cell(f, cell)).collect();
    }
    let labels = labelled.unwrap_or_else(|| listed(kept, "labels"));
    Some(facts_record(others.into_iter().chain(merged).collect(), labels))
}

/// The labels after the text of the shape (or its `cell`) went from `before` to `after`
/// (0.1's `_labels_written`: a label is the whole text, and stays it); `None` where it has
/// none there.
fn labels_written(
    kept: Option<&Map<String, Value>>,
    cell: Option<Cell>,
    before: &str,
    after: &str,
) -> Option<Vec<Value>> {
    let labels = listed(kept, "labels");
    let mine: Vec<Value> = labels
        .iter()
        .filter(|l| cell_key(l) == cell)
        .map(without_cell)
        .collect();
    if mine.is_empty() {
        return None;
    }
    let others = labels.iter().filter(|l| cell_key(l) != cell).cloned();
    // as it read before: edited elsewhere
    let mine = labels_found(&mine, before, true);
    let followed = labels_after_edit(&mine, before, after);
    let followed = followed.iter().map(|l| match cell {
        Some(cell) => with_cell(l, cell),
        None => l.clone(),
    });
    Some(others.chain(followed).collect())
}

/// A table's source record after the text of `cells` was written without a source (0.1's
/// `after_cells`): a written cell in the record's block takes its column's entry away; no
/// entry left, no record. A record the rules cannot read is dropped.
#[must_use]
pub fn after_cells(found: Option<&Map<String, Value>>, cells: &[Cell]) -> Option<Map<String, Value>> {
    let found = found?;
    let (top, last) = block_rows(found)?;
    let touched: BTreeSet<i64> = cells
        .iter()
        .filter(|(row, _)| i64::try_from(*row).is_ok_and(|r| top <= r && r <= last))
        .filter_map(|(_, column)| i64::try_from(*column).ok())
        .collect();
    if touched.is_empty() {
        return Some(found.clone());
    }
    let entries: Vec<Value> = columns(found)
        .into_iter()
        .filter(|e| {
            !e.get("col")
                .and_then(Value::as_i64)
                .is_some_and(|c| touched.contains(&c))
        })
        .collect();
    if entries.is_empty() {
        return None;
    }
    let mut out = found.clone();
    out.insert("columns".into(), Value::Array(entries));
    Some(out)
}

/// The record's column entries.
fn columns(found: &Map<String, Value>) -> Vec<Value> {
    found
        .get("columns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The block's first and last table row (0.1's `_block_rows`); `None` where the record
/// does not say.
fn block_rows(found: &Map<String, Value>) -> Option<(i64, i64)> {
    let first = found.get("first_row").and_then(Value::as_i64)?;
    let top = found.get("header_row").and_then(Value::as_i64).unwrap_or(first);
    let mut last = first - 1;
    for entry in columns(found) {
        let rows = i64::try_from(numbers(entry.get("rows")).len()).unwrap_or(i64::MAX);
        last = last.max(first + rows - 1);
    }
    Some((top.min(first), last.max(top)))
}

/// The rows a column entry's `rows` names (`"1-3,5"`; 0.1's `_numbers`).
fn numbers(runs: Option<&Value>) -> Vec<u64> {
    let text = match runs {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if n.as_u64() != Some(0) => n.to_string(),
        _ => String::new(),
    };
    let mut out = Vec::new();
    for part in text.split(',') {
        let mut ends = part.splitn(2, '-').map(str::trim);
        let start = ends.next().and_then(digits);
        let end = match ends.next() {
            Some(end) => digits(end),
            None => start,
        };
        if let (Some(start), Some(end)) = (start, end) {
            out.extend(start..=end);
        }
    }
    out
}

/// `text` as a whole number of ASCII digits.
fn digits(text: &str) -> Option<u64> {
    (!text.is_empty() && text.chars().all(|c| c.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests;
