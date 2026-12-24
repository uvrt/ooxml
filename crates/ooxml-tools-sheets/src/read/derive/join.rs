//! Owns: a join (xlsx-agent 0.1.43's `join.joined_table`, `_keys`, `_item_key`, `_joined`
//! and `Joined`): another table's or dataset's columns added to each row of a table or
//! dataset, by key, each added value with the cells it came from.
//!
//! - **Rows.** The left side (the derive's `from`) keeps every row, in its order, once; the
//!   joined columns of a row no right row matches are blank. `on` is `[left column, right
//!   column]`.
//! - **Matching.** A right row joins a left row when its key cell equals the left row's, by
//!   type and value as `group_by` groups (`3` and `3.0` one number, `3` and `"3"` two keys, a
//!   date by its key); a blank key, an error and a formula without a cached value match
//!   nothing; a list key matches by any of its items, on either side.
//! - **One to many.** When any left row is joined by more than one right row, every joined
//!   cell is a list of the joined rows' values (their blanks left out, a list's items in
//!   place), so the column has one type; else each holds the one right value as it is.
//! - **Columns.** `columns` names the right side's columns to add (default: all but its
//!   key); a name the left side already has (case aside) is renamed `<name> (<right side>)`,
//!   then `<name> (<right side>) 2`...
//! - **Provenance.** A left value's sources are its own; a joined value's the sources of the
//!   right cells it came from, every one; a blank joined value has none, and is named by the
//!   left row's key cell.
//! - **Bounded.** At most [`MAX_HELD`] values held, both sides' (`too_many_cells`), refused
//!   before either side is read.
//!
//! The joined rows are a [`RowsTable`]: the pipeline (`where`, grouping, measures, sort,
//! `top`) reads them as it reads a dataset's.
//!
//! Must not: change either side; name a cell's value in an error.

use super::super::dataset::dataset_error;
use super::pass::{group_part, number_bits, Numeral, Part, Read};
use super::plan::{Columns, DeriveError, Stop};
use super::read_error;
use super::rows::{RowsTable, MAX_HELD};
use crate::args::DeriveJoin;
use crate::call::{Asked, BookCall};
use crate::dataset::DatasetTable;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::nearest;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{SourceError, TableCells};
use ooxml_tools::ToolError;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

/// One side of a join, before it is read: a table's, name's or region's cells, or a dataset.
pub(super) enum Side<'s, 'c> {
    Table {
        cells: &'s TableCells<'c>,
        call: &'s BookCall<'c>,
    },
    Dataset {
        table: &'s DatasetTable<'s>,
        asked: Asked<'s>,
    },
}

impl Side<'_, '_> {
    pub(super) fn columns(&self) -> &[String] {
        match self {
            Side::Table { cells, .. } => &cells.region.columns,
            Side::Dataset { table, .. } => table.columns(),
        }
    }

    pub(super) fn count(&self) -> usize {
        match self {
            Side::Table { cells, .. } => cells.region.rows(),
            Side::Dataset { table, .. } => table.rows(),
        }
    }

    /// A refusal about this side's columns, as a read of it gives it.
    fn refuse(&self, error: SourceError) -> ToolError {
        match self {
            Side::Table { call, .. } => read_error(call, error),
            Side::Dataset { table, asked } => dataset_error(*asked, table, error),
        }
    }

    /// The position (from 0) of its column `name`, case aside.
    pub(super) fn index(&self, name: &str) -> Result<usize, ToolError> {
        match self {
            Side::Table { cells, .. } => cells.region.column_index(name).map_err(|e| self.refuse(e)),
            Side::Dataset { table, .. } => table.column_index(name).map_err(|e| self.refuse(e)),
        }
    }

    /// What its clashing columns are renamed by: a dataset's id, a table's or name's name, a
    /// detected region's address.
    fn name(&self) -> String {
        match self {
            Side::Table { cells, .. } if !cells.region.name.is_empty() => cells.region.name.clone(),
            Side::Table { cells, .. } => cells.region.whole_text(),
            Side::Dataset { table, .. } => table.id.clone(),
        }
    }

    /// Its address (`t:Issues`, `d:owners`).
    fn address(&self) -> String {
        match self {
            Side::Table { cells, .. } => cells.region.whole_text(),
            Side::Dataset { table, .. } => format!("d:{}", table.id),
        }
    }

    /// How its text reads as numbers, where that is known: a table's as its workbook's.
    pub(super) fn settings(&self) -> Option<&ReadSettings> {
        match self {
            Side::Table { call, .. } => Some(call.settings),
            Side::Dataset { table, .. } => table.settings(),
        }
    }

    /// Every row and column, read.
    pub(super) fn read(&self) -> Result<RowsTable, ToolError> {
        match self {
            Side::Table { cells, call } => RowsTable::of_table(cells, call),
            Side::Dataset { table, .. } => Ok(RowsTable::of_dataset(table)),
        }
    }
}

/// What a join did (0.1's `Joined`): the right side's address, the two key columns, each
/// added column's name and the right column it holds, how many left rows a right row joined
/// and how many none, and whether the added columns are lists.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Joined {
    pub(super) from: String,
    pub(super) on: (String, String),
    pub(super) columns: Vec<(String, String)>,
    pub(super) matched: usize,
    pub(super) unmatched: usize,
    pub(super) lists: bool,
}

impl Joined {
    /// As the reply gives it (0.1's `Joined.as_dict`).
    pub(super) fn json(&self) -> Value {
        let columns: Map<String, Value> = self
            .columns
            .iter()
            .map(|(name, column)| (name.clone(), Value::from(column.as_str())))
            .collect();
        json!({"from": self.from, "on": [self.on.0, self.on.1], "columns": columns,
               "matched": self.matched, "unmatched": self.unmatched, "lists": self.lists})
    }
}

/// A joined table's columns: its refusals name the left side's address and the joined
/// columns, as the left side's read refuses (0.1's `JoinedTable.column_index`).
pub(super) struct JoinedColumns<'a, 's, 'c> {
    pub(super) table: &'a RowsTable,
    pub(super) left: &'a Side<'s, 'c>,
}

impl Columns for JoinedColumns<'_, '_, '_> {
    fn names(&self) -> &[String] {
        &self.table.columns
    }

    fn index(&self, name: &str) -> Result<usize, ToolError> {
        let folded = casefold(name);
        if let Some(index) = self.table.columns.iter().position(|c| casefold(c) == folded) {
            return Ok(index);
        }
        let listed: Vec<String> = self.table.columns.iter().map(|c| repr_str(c)).collect();
        let columns: Vec<&str> = self.table.columns.iter().map(String::as_str).collect();
        Err(self.left.refuse(SourceError::not_found(
            "column",
            format!(
                "{} has no column {}; its columns are [{}]",
                self.table.address,
                repr_str(name),
                listed.join(", ")
            ),
            nearest(name, &columns),
        )))
    }
}

fn bad_join(message: impl Into<String>) -> Stop {
    DeriveError::new("bad_join", message, "join").into()
}

/// `left`'s rows with `right`'s columns added by `join` (see the module's notes).
///
/// # Errors
/// `on` not two names; a column either side lacks; `columns` empty, or nothing to add;
/// more than [`MAX_HELD`] values; a part that cannot be read.
pub(super) fn joined(
    left: &Side<'_, '_>,
    right: &Side<'_, '_>,
    join: &DeriveJoin,
) -> Result<(RowsTable, Joined), Stop> {
    let [left_on, right_on] = join.on.as_slice() else {
        return Err(bad_join(
            "join's on is [this table's key column, the joined one's]: two column names",
        ));
    };
    let lk = left.index(left_on)?;
    let left_key = left.columns().get(lk).cloned().unwrap_or_default();
    let rk = right.index(right_on)?;
    let right_key = right.columns().get(rk).cloned().unwrap_or_default();
    let picked = picked(right, &right_key, join.columns.as_deref())?;
    let names = renamed(left.columns(), &picked, &right.name());
    let width = left.columns().len() + picked.len();
    let held = left
        .count()
        .saturating_mul(width)
        .saturating_add(right.count().saturating_mul(right.columns().len()));
    if held > MAX_HELD {
        return Err(DeriveError::new(
            "too_many_cells",
            format!("a join of {held} values, more than {MAX_HELD}: join smaller tables (a derived dataset)"),
            "join",
        )
        .into());
    }
    let mut table = left.read()?;
    let other = right.read()?;
    let offsets = picked
        .iter()
        .map(|c| right.index(c))
        .collect::<Result<Vec<usize>, ToolError>>()?;
    let matches = matches(&table, &other, (lk, rk));
    let lists = add(&mut table, &other, &matches, (lk, &offsets));
    let joined = Joined {
        from: right.address(),
        on: (left_key, right_key),
        columns: names.iter().cloned().zip(picked).collect(),
        matched: matches.iter().filter(|m| !m.is_empty()).count(),
        unmatched: matches.iter().filter(|m| m.is_empty()).count(),
        lists,
    };
    // a dataset's key columns are its own; joined, only a table's leading unique key stays one
    if matches!(left, Side::Dataset { .. }) {
        table.keys = 0;
    }
    table.columns.extend(names);
    table
        .formats
        .extend(offsets.iter().map(|o| other.formats.get(*o).cloned().flatten()));
    Ok((table, joined))
}

/// The right side's columns to add: those `wanted` names, once each, as the side spells them;
/// by default all but its key.
///
/// # Errors
/// `wanted` empty; a column the side lacks; nothing to add.
fn picked(right: &Side<'_, '_>, right_key: &str, wanted: Option<&[String]>) -> Result<Vec<String>, Stop> {
    let picked: Vec<String> = match wanted {
        None => right.columns().iter().filter(|c| *c != right_key).cloned().collect(),
        Some([]) => {
            return Err(bad_join(
                "join's columns is a list of the joined table's columns to add",
            ));
        }
        Some(wanted) => {
            let mut picked: Vec<String> = Vec::new();
            for name in wanted {
                let column = right.columns().get(right.index(name)?).cloned().unwrap_or_default();
                if !picked.contains(&column) {
                    picked.push(column);
                }
            }
            picked
        }
    };
    if picked.is_empty() {
        return Err(bad_join(
            "the joined table has no column to add but its key: name columns",
        ));
    }
    Ok(picked)
}

/// The rows of `other` (by index, in order) whose key cell (column `rk`) matches each row's
/// of `table` (column `lk`).
fn matches(table: &RowsTable, other: &RowsTable, (lk, rk): (usize, usize)) -> Vec<Vec<usize>> {
    let date1904 = table.date1904;
    let mut index: HashMap<(&'static str, Part), Vec<usize>> = HashMap::new();
    for (position, row) in other.rows.iter().enumerate() {
        for key in keys(row.get(rk), date1904) {
            let found = index.entry(key).or_default();
            if found.last() != Some(&position) {
                found.push(position);
            }
        }
    }
    table
        .rows
        .iter()
        .map(|row| {
            let mut found: BTreeSet<usize> = BTreeSet::new();
            for key in keys(row.get(lk), date1904) {
                found.extend(index.get(&key).into_iter().flatten().copied());
            }
            found.into_iter().collect()
        })
        .collect()
}

/// Adds to each row of `table` the values of `other`'s columns at `offsets` of the rows
/// `matches` lists for it, each named by its first source, or by the row's key cell (column
/// `lk`) when it has none; returns whether they are lists (a row matched by several).
fn add(table: &mut RowsTable, other: &RowsTable, matches: &[Vec<usize>], (lk, offsets): (usize, &[usize])) -> bool {
    let lists = matches.iter().any(|m| m.len() > 1);
    let added = (0..table.rows.len()).zip(matches);
    for ((row, sources), (i, hit)) in table.rows.iter_mut().zip(table.sources.iter_mut()).zip(added) {
        let position = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let key_cell = row.get(lk).map(|v| v.a().to_owned()).unwrap_or_default();
        for &offset in offsets {
            let cells: Vec<&Read> = hit
                .iter()
                .filter_map(|m| other.rows.get(*m).and_then(|r| r.get(offset)))
                .collect();
            let cited: Vec<String> = hit
                .iter()
                .filter_map(|m| other.sources.get(*m).and_then(|r| r.get(offset)))
                .flatten()
                .cloned()
                .collect();
            let at = cited.first().cloned().unwrap_or_else(|| key_cell.clone());
            row.push(joined_value(&cells, lists, position, &at));
            sources.push(cited);
        }
    }
    lists
}

/// The names the `picked` columns are added under: their own, or, where `taken` (or an added
/// one) has it already, case aside, `<name> (<side>)`, then `<name> (<side>) 2`...
fn renamed(taken: &[String], picked: &[String], side: &str) -> Vec<String> {
    let mut seen: HashSet<String> = taken.iter().map(|c| casefold(c)).collect();
    let mut names = Vec::with_capacity(picked.len());
    for column in picked {
        let mut name = column.clone();
        if seen.contains(&casefold(&name)) {
            let base = format!("{column} ({side})");
            name.clone_from(&base);
            let mut n = 2;
            while seen.contains(&casefold(&name)) {
                name = format!("{base} {n}");
                n += 1;
            }
        }
        seen.insert(casefold(&name));
        names.push(name);
    }
    names
}

/// What a key cell matches by (0.1's `_keys`): its type and value as `group_by` groups it, or
/// each item's of a list; nothing for a blank, an error or a formula without a cached value.
fn keys(value: Option<&Read>, date1904: bool) -> Vec<(&'static str, Part)> {
    let Some(value) = value else {
        return Vec::new();
    };
    if matches!(value.t(), "blank" | "error") || value.issue() == Some("no_cached_value") {
        return Vec::new();
    }
    if value.t() == "list" {
        return value.v().as_array().into_iter().flatten().map(item_key).collect();
    }
    vec![group_part(value, date1904)]
}

/// A list item as a key (0.1's `_item_key`): a bool, a number, else text.
fn item_key(item: &Value) -> (&'static str, Part) {
    match item {
        Value::Bool(b) => ("bool", Part::Bool(*b)),
        Value::Number(n) => ("number", Part::Number(number_bits(n.as_f64().unwrap_or(0.0)))),
        Value::String(s) => ("text", Part::Text(s.clone())),
        other => ("text", Part::Other(other.to_string())),
    }
}

/// The joined value of a left row's matched right `cells` (0.1's `_joined`), at row
/// `position`, named by `at`: a list of their values (blanks left out, a list's items in
/// place) when the columns are lists, else the one cell's value; blank for none.
fn joined_value(cells: &[&Read], lists: bool, position: u32, at: &str) -> Read {
    let blank = || {
        let mut json = Map::new();
        json.insert("a".into(), Value::from(at));
        json.insert("v".into(), Value::Null);
        json.insert("t".into(), Value::from("blank"));
        Read {
            json,
            row: position,
            cleaned: false,
            unmatched: false,
            number: Numeral::Pass,
        }
    };
    if !lists {
        let Some(value) = cells.first() else {
            return blank();
        };
        let mut json = value.json.clone();
        json.insert("a".into(), Value::from(at));
        return Read {
            json,
            row: position,
            cleaned: value.cleaned,
            unmatched: value.unmatched,
            number: value.number,
        };
    }
    let mut items: Vec<Value> = Vec::new();
    for value in cells {
        match value.t() {
            "list" => items.extend(value.v().as_array().into_iter().flatten().cloned()),
            "blank" => {}
            _ => items.push(value.v().clone()),
        }
    }
    if items.is_empty() {
        return blank();
    }
    let mut json = Map::new();
    json.insert("a".into(), Value::from(at));
    json.insert("v".into(), Value::Array(items));
    json.insert("t".into(), Value::from("list"));
    if cells.iter().any(|v| v.flag("hidden")) {
        json.insert("hidden".into(), Value::Bool(true));
    }
    Read {
        json,
        row: position,
        cleaned: false,
        unmatched: false,
        number: Numeral::Pass,
    }
}

#[cfg(test)]
mod tests {
    // Tests may unwrap and index (docs/architecture/README.md, section 2.5).
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{add, matches, renamed, Read, RowsTable};
    use serde_json::{json, Map, Value};

    /// A value as a read gives it, at `a`.
    fn read(a: &str, t: &str, v: Value, more: &[(&str, Value)]) -> Read {
        let mut json = Map::new();
        json.insert("a".into(), Value::from(a));
        json.insert("v".into(), v);
        json.insert("t".into(), Value::from(t));
        for (k, x) in more {
            json.insert((*k).into(), x.clone());
        }
        Read {
            json,
            row: 0,
            cleaned: false,
            unmatched: false,
            number: super::Numeral::Pass,
        }
    }

    /// A one-column table of `keys` and a second column of `values`, each value its own
    /// source, on sheet `sheet`.
    fn table(sheet: &str, cells: Vec<(Read, Read)>) -> RowsTable {
        let mut rows = Vec::new();
        let mut sources = Vec::new();
        for (key, value) in cells {
            sources.push(vec![vec![key.a().to_owned()], vec![value.a().to_owned()]]);
            rows.push(vec![key, value]);
        }
        RowsTable {
            columns: vec!["Key".into(), "Value".into()],
            rows,
            sources,
            address: format!("t:{sheet}"),
            keys: 0,
            date1904: false,
            formats: vec![None, None],
            marks: std::collections::HashMap::new(),
        }
    }

    #[test]
    fn keys_match_by_type_and_value_a_list_by_any_item() {
        let left = table(
            "L",
            vec![
                (
                    read("L!A2", "number", json!(3), &[]),
                    read("L!B2", "blank", Value::Null, &[]),
                ),
                (
                    read("L!A3", "text", json!("3"), &[]),
                    read("L!B3", "blank", Value::Null, &[]),
                ),
                (
                    read("L!A4", "blank", Value::Null, &[]),
                    read("L!B4", "blank", Value::Null, &[]),
                ),
                (
                    read("L!A5", "list", json!(["x", 3.0]), &[]),
                    read("L!B5", "blank", Value::Null, &[]),
                ),
                (
                    read("L!A6", "number", json!(4), &[("issue", json!("no_cached_value"))]),
                    read("L!B6", "blank", Value::Null, &[]),
                ),
            ],
        );
        let right = table(
            "R",
            vec![
                (
                    read("R!A2", "number", json!(3.0), &[]),
                    read("R!B2", "text", json!("a"), &[]),
                ),
                (
                    read("R!A3", "text", json!("x"), &[]),
                    read("R!B3", "text", json!("b"), &[]),
                ),
                (
                    read("R!A4", "blank", Value::Null, &[]),
                    read("R!B4", "text", json!("c"), &[]),
                ),
                (
                    read("R!A5", "number", json!(4), &[]),
                    read("R!B5", "text", json!("d"), &[]),
                ),
            ],
        );
        let found = matches(&left, &right, (0, 0));
        assert_eq!(found, [vec![0], vec![], vec![], vec![0, 1], vec![]]);
    }

    #[test]
    fn several_matches_make_every_joined_cell_a_list_with_all_its_sources() {
        let mut left = table(
            "L",
            vec![
                (
                    read("L!A2", "text", json!("k"), &[]),
                    read("L!B2", "number", json!(1), &[]),
                ),
                (
                    read("L!A3", "text", json!("z"), &[]),
                    read("L!B3", "number", json!(2), &[]),
                ),
            ],
        );
        let right = table(
            "R",
            vec![
                (
                    read("R!A2", "text", json!("k"), &[]),
                    read("R!B2", "text", json!("a"), &[]),
                ),
                (
                    read("R!A3", "text", json!("k"), &[]),
                    read("R!B3", "blank", Value::Null, &[]),
                ),
                (
                    read("R!A4", "text", json!("k"), &[]),
                    read("R!B4", "list", json!(["b", "c"]), &[("hidden", json!(true))]),
                ),
            ],
        );
        let found = matches(&left, &right, (0, 0));
        assert!(add(&mut left, &right, &found, (0, &[1])));
        let joined = &left.rows[0][2];
        assert_eq!(
            (joined.t(), joined.v(), joined.a()),
            ("list", &json!(["a", "b", "c"]), "R!B2")
        );
        assert!(joined.flag("hidden"));
        assert_eq!(left.sources[0][2], ["R!B2", "R!B3", "R!B4"]);
        // a row no right row matches: blank, named by its key cell, with no sources
        let unmatched = &left.rows[1][2];
        assert_eq!((unmatched.t(), unmatched.a()), ("blank", "L!A3"));
        assert!(left.sources[1][2].is_empty());
    }

    #[test]
    fn clashing_columns_take_the_side_then_a_number() {
        let taken = ["Ref".to_owned(), "name".to_owned(), "Name (Items)".to_owned()];
        let picked = ["Name".to_owned(), "Weight".to_owned()];
        assert_eq!(renamed(&taken, &picked, "Items"), ["Name (Items) 2", "Weight"]);
    }
}
