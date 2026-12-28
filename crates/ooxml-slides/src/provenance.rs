//! Owns: the records a deck keeps of where its values came from, as pptx-agent 0.1 keeps
//! them (`edit/provenance.py`), in its shapes' tags parts ([`tags`]): a shape's or a table's
//! text facts -- values written by reference, each an `ooxml_provenance` fact with its place
//! (`p`, `at`) in the shape's or table cell's text (and the cell, `cell`), in one
//! `{"v":1,"facts":[...],"labels":[...]}` record -- and how they follow a write of that text
//! ([`facts_written`], [`FactsFollowed`] for the cells of a table one after another) and a table's rows and columns put in or taken out
//! ([`cells_moved`]); and how a table's source record follows a write of its cells without
//! a source ([`after_cells`]) and a row or column put in or taken out ([`after_rows`],
//! [`after_column_insert`], [`after_column_delete`]).
//!
//! Must not: read a shape's text (the edit gives the texts), or write a package but through
//! [`tags`].

pub mod tags;

use ooxml_provenance::facts::{facts_after_edit, facts_found, labels_after_edit, labels_found};
use ooxml_provenance::VERSION;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};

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
    let mut followed = FactsFollowed::of(kept);
    followed.written(cell, before, after, new).then(|| followed.record())
}

/// A shape's facts record as it follows the writes of its text, one after another: a table's
/// cells' each as [`facts_written`] would, the record's other cells not read again.
#[derive(Debug, Clone)]
pub struct FactsFollowed {
    facts: ByCell,
    labels: ByCell,
}

impl FactsFollowed {
    /// The record `kept`, as its tag holds it.
    #[must_use]
    pub fn of(kept: Option<&Map<String, Value>>) -> FactsFollowed {
        FactsFollowed {
            facts: ByCell::of(listed(kept, "facts")),
            labels: ByCell::of(listed(kept, "labels")),
        }
    }

    /// The text of the shape, or of its `cell`, went from `before` to `after`, `new` written
    /// in it, as [`facts_written`] says; whether the record is to be stored (or dropped).
    pub fn written(&mut self, cell: Option<Cell>, before: &str, after: &str, new: &[Value]) -> bool {
        let labels = self.labels.take(cell);
        let labelled = !labels.is_empty();
        if labelled {
            // (0.1's `_labels_written`: a label is the whole text, and stays it; as it read
            // before: edited elsewhere)
            let labels = labels_found(&labels, before, true);
            self.labels.add(cell, labels_after_edit(&labels, before, after));
        }
        let mine = self.facts.take(cell);
        if mine.is_empty() && new.is_empty() {
            return labelled;
        }
        let added = facts_found(new, after);
        let places: BTreeSet<(u64, u64)> = added.iter().map(place_of).collect();
        let mut merged: Vec<Value> = facts_after_edit(&mine, before, after)
            .into_iter()
            .filter(|f| !places.contains(&place_of(f)))
            .chain(added)
            .collect();
        merged.sort_by_key(place_of);
        self.facts.add(cell, merged);
        true
    }

    /// The record as it is now; `None`, nothing in it: the tag goes.
    #[must_use]
    pub fn record(&self) -> Option<Map<String, Value>> {
        facts_record(self.facts.values(), self.labels.values())
    }

    /// Whether nothing is in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.facts.is_empty() && self.labels.is_empty()
    }
}

/// A record's facts (or labels) in their order, those of each cell found by it.
#[derive(Debug, Clone)]
struct ByCell {
    /// Each in its place; `None` where it was taken out.
    items: Vec<Option<Value>>,
    /// The places of each cell's (`None`: those that name none).
    places: HashMap<Option<Cell>, Vec<usize>>,
}

impl ByCell {
    fn of(items: Vec<Value>) -> ByCell {
        let mut places: HashMap<Option<Cell>, Vec<usize>> = HashMap::new();
        for (at, item) in items.iter().enumerate() {
            places.entry(cell_key(item)).or_default().push(at);
        }
        ByCell {
            items: items.into_iter().map(Some).collect(),
            places,
        }
    }

    /// `cell`'s taken out, each without its `cell`.
    fn take(&mut self, cell: Option<Cell>) -> Vec<Value> {
        let places = self.places.remove(&cell).unwrap_or_default();
        let taken = places.into_iter().filter_map(|at| self.items.get_mut(at)?.take());
        taken.map(|item| without_cell(&item)).collect()
    }

    /// `items` of `cell` put last.
    fn add(&mut self, cell: Option<Cell>, items: Vec<Value>) {
        for item in items {
            self.places.entry(cell).or_default().push(self.items.len());
            self.items.push(Some(match cell {
                Some(cell) => with_cell(&item, cell),
                None => item,
            }));
        }
    }

    fn values(&self) -> Vec<Value> {
        self.items.iter().flatten().cloned().collect()
    }

    fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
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
    with_columns(found, entries)
}

/// A table's source record after a row was put in at `index` (`step` 1) or row `index`
/// taken out (`step` -1) (0.1's `after_row_insert`, `after_row_delete`): before the block (or,
/// put in, at its top) the block moves with it; inside it the record is dropped (its rows are
/// no longer one run); after it nothing changes.
#[must_use]
pub fn after_rows(found: Option<&Map<String, Value>>, index: usize, step: i64) -> Option<Map<String, Value>> {
    let found = found?;
    let (top, last) = block_rows(found)?;
    let index = i64::try_from(index).ok()?;
    if index > last {
        return Some(found.clone());
    }
    if index < top || (step > 0 && index == top) {
        let mut out = found.clone();
        for key in ["header_row", "first_row"] {
            if let Some(row) = out.get(key).and_then(Value::as_i64) {
                out.insert(key.into(), Value::from(row + step));
            }
        }
        return Some(out);
    }
    None
}

/// A table's source record after a column was put in at `index` (0.1's
/// `after_column_insert`): the entries at or right of it move right one.
#[must_use]
pub fn after_column_insert(found: Option<&Map<String, Value>>, index: usize) -> Option<Map<String, Value>> {
    let found = found?;
    let index = i64::try_from(index).ok()?;
    let entries = columns(found)
        .into_iter()
        .map(|entry| match entry.get("col").and_then(Value::as_i64) {
            Some(col) if col >= index => with_key(&entry, "col", col + 1),
            _ => entry,
        })
        .collect();
    with_columns(found, entries)
}

/// A table's source record after column `index` was taken out (0.1's
/// `after_column_delete`): its entry goes, the ones right of it move left one; no entry left,
/// no record.
#[must_use]
pub fn after_column_delete(found: Option<&Map<String, Value>>, index: usize) -> Option<Map<String, Value>> {
    let found = found?;
    let index = i64::try_from(index).ok()?;
    let entries = columns(found)
        .into_iter()
        .filter(|entry| entry.get("col").and_then(Value::as_i64) != Some(index))
        .map(|entry| match entry.get("col").and_then(Value::as_i64) {
            Some(col) if col > index => with_key(&entry, "col", col - 1),
            _ => entry,
        })
        .collect();
    with_columns(found, entries)
}

/// How a table's cells moved: a row or column put in at an index, or taken out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// A row put in at the index: the rows at or after it move down one.
    RowIn(usize),
    /// The row at the index taken out: its cells go, the rows after it move up one.
    RowOut(usize),
    /// A column put in at the index.
    ColumnIn(usize),
    /// The column at the index taken out.
    ColumnOut(usize),
    /// Nothing moved.
    None,
}

/// A table's facts record (`kept`) after its cells moved (`moved`) and the cells `gone` were
/// written some other way (0.1's `cell_facts_after`): each fact and label of a cell moved
/// with it, gone with it. `None` where nothing is to be stored; `Some(None)` drops the
/// record.
#[must_use]
pub fn cells_moved(
    kept: Option<&Map<String, Value>>,
    moved: Moved,
    gone: &[Cell],
) -> Option<Option<Map<String, Value>>> {
    let facts = listed(kept, "facts");
    let labels = listed(kept, "labels");
    if facts.is_empty() && labels.is_empty() {
        return None;
    }
    let gone: BTreeSet<Cell> = gone.iter().copied().collect();
    let follow = |items: &[Value]| -> Vec<Value> { items.iter().filter_map(|f| cell_moved(f, moved, &gone)).collect() };
    let (out, out_labels) = (follow(&facts), follow(&labels));
    if out == facts && out_labels == labels {
        return None;
    }
    Some(facts_record(out, out_labels))
}

/// A fact or label after [`cells_moved`]: moved, as it was, or `None` -- gone with its cell
/// (0.1's `_cell_moved`).
fn cell_moved(fact: &Value, moved: Moved, gone: &BTreeSet<Cell>) -> Option<Value> {
    let Some((mut row, mut column)) = cell_key(fact) else {
        return Some(fact.clone());
    };
    if gone.contains(&(row, column)) {
        return None;
    }
    match moved {
        Moved::RowIn(index) if row >= index => row += 1,
        Moved::RowOut(index) if row == index => return None,
        Moved::RowOut(index) if row > index => row -= 1,
        Moved::ColumnIn(index) if column >= index => column += 1,
        Moved::ColumnOut(index) if column == index => return None,
        Moved::ColumnOut(index) if column > index => column -= 1,
        _ => {}
    }
    Some(with_cell(fact, (row, column)))
}

/// `entry` with its `key` set to `value`, in its place.
fn with_key(entry: &Value, key: &str, value: i64) -> Value {
    let mut out = entry.clone();
    if let Some(object) = out.as_object_mut() {
        object.insert(key.into(), Value::from(value));
    }
    out
}

/// `found` with its column entries `entries`; none left, no record (0.1's `_with_columns`).
fn with_columns(found: &Map<String, Value>, entries: Vec<Value>) -> Option<Map<String, Value>> {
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
