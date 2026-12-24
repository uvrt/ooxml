//! Owns: every table row of a workbook version with the keys its text names (xlsx-agent
//! 0.1.43's `trace.TraceIndex`): each Excel table's and declared table's data rows read as a
//! read gives them, each row named by key where its table's key column has every key unique,
//! else by position, the keys looked for in text ([`super::finder`]), which rows hold and
//! which name each key, and the one row of a table named by key holding a key; built once a version, kept with its sources ([`TraceIndex::of`]).
//!
//! Must not: trace a row.

use super::finder::{findable, Finder};
use crate::call::BookCall;
use crate::read::calculate::served;
use crate::read::found::table_value;
use crate::read::kept::Kept;
use crate::read::page::Shown;
use crate::read::read_error;
use ooxml_sheets::address::Row;
use ooxml_sheets::source::{is_dotted_key, read_region, Region, RowKeys, SourceErrorKind, Uncalculated};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The most keys looked for in text; past it, the first ones (in table order) only.
const MAX_KEYS: usize = 20_000;

/// A table row the index holds.
#[derive(Debug, Clone)]
pub(super) struct IndexRow {
    pub(super) address: String,
    /// Its key (`None`: none, or not one to look for).
    pub(super) key: Option<String>,
    /// Its values by column, blanks left out, every one in full.
    pub(super) values: Map<String, Value>,
    /// The keys its text names, each with its column.
    pub(super) names: Vec<(String, String)>,
}

/// Every table row, and the keys (see the module's notes).
#[derive(Debug, Default)]
pub(super) struct TraceIndex {
    /// The rows in the order read, and each by address.
    pub(super) rows: Vec<IndexRow>,
    by_address: HashMap<String, usize>,
    /// (table, position) -> row.
    at: HashMap<(String, usize), usize>,
    /// (table, key) -> row, for a key one row of a table named by key has.
    keyed: HashMap<(String, String), usize>,
    /// Each key (in the order first held) and the rows holding it.
    holding: Vec<(String, Vec<usize>)>,
    holding_at: HashMap<String, usize>,
    /// Each key and the rows (with the column) whose text names it.
    listing: HashMap<String, Vec<(usize, String)>>,
    /// The keys past [`MAX_KEYS`] that were not looked for.
    pub(super) keys_cut: usize,
    /// Why cells of the rows are not calculated.
    pub(super) uncalculated: Uncalculated,
    finder: Finder,
}

impl TraceIndex {
    /// The index of `call`'s workbook version: built once a version, and again at a moment it
    /// does not hold at, and kept with its sources (0.1 kept one per workbook state), so a
    /// repeat call reads it as it is.
    ///
    /// # Errors
    /// A part that cannot be read.
    pub(super) fn of(call: &BookCall<'_>) -> Result<Arc<TraceIndex>, ToolError> {
        let kept = call.sources.kept(|| Ok::<_, ToolError>(Kept::default()))?;
        if let Some(known) = kept.get("", call.settings.now) {
            return Ok(known);
        }
        let made = Arc::new(TraceIndex::build(call)?);
        kept.keep(String::new(), Arc::clone(&made), call.resting());
        Ok(made)
    }

    /// The index of `call`'s workbook, built now.
    fn build(call: &BookCall<'_>) -> Result<TraceIndex, ToolError> {
        let mut index = TraceIndex::default();
        let mut dotted: HashSet<String> = HashSet::new();
        let regions: Vec<&Region> = call.regions.tables().chain(call.regions.declared()).collect();
        for region in regions {
            index.read(call, region, &mut dotted)?;
        }
        let mut looked: Vec<String> = index
            .holding
            .iter()
            .map(|(k, _)| k)
            .filter(|k| findable(k) || dotted.contains(*k))
            .cloned()
            .collect();
        if looked.len() > MAX_KEYS {
            index.keys_cut = looked.len() - MAX_KEYS;
            looked.truncate(MAX_KEYS);
        }
        index.finder = Finder::new(&looked);
        let named: Vec<Vec<(String, String)>> = index
            .rows
            .iter()
            .map(|row| index.names_in(&row.values, row.key.as_deref()))
            .collect();
        for (at, names) in named.into_iter().enumerate() {
            for (column, key) in &names {
                index.listing.entry(key.clone()).or_default().push((at, column.clone()));
            }
            if let Some(row) = index.rows.get_mut(at) {
                row.names = names;
            }
        }
        Ok(index)
    }

    /// `region`'s rows read into the index; its dotted keys added to `dotted`.
    fn read(&mut self, call: &BookCall<'_>, region: &Region, dotted: &mut HashSet<String>) -> Result<(), ToolError> {
        let table = region.whole_text();
        let mut cells = read_region(call.tables(), region).map_err(|e| read_error(call, e))?;
        served(call, &mut cells, 0..region.columns.len())?;
        self.uncalculated.add(cells.uncalculated());
        // its rows named by key, its key column known; where several columns could be its
        // key, the first is looked for in text, its rows named by position
        let (keys, named) = match cells.row_keys(None) {
            Ok(keys) => (Some(keys), true),
            Err(e) if matches!(e.kind, SourceErrorKind::Unreadable | SourceErrorKind::Stopped) => {
                return Err(read_error(call, e))
            }
            Err(_) => match cells.key_candidates().map_err(|e| read_error(call, e))?.first() {
                Some(first) => (cells.row_keys(Some(first)).ok(), false),
                None => (None, true),
            },
        };
        if region.data().is_none() {
            return Ok(());
        }
        if named {
            if let Some(keys) = &keys {
                dotted.extend(dotted_keys(keys));
            }
        }
        let shown = Shown {
            formats: false,
            markdown: false,
        };
        let mut held: HashMap<&str, usize> = HashMap::new();
        for key in keys.iter().flat_map(|k| k.keys.iter().flatten()) {
            *held.entry(key.as_str()).or_default() += 1;
        }
        let once: HashSet<String> = held
            .into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(key, _)| key.to_owned())
            .collect();
        for position in 1..=region.rows() {
            let key = keys.as_ref().and_then(|k| k.keys.get(position - 1).cloned().flatten());
            let by_key = named && keys.as_ref().is_some_and(|k| k.unique) && key.is_some();
            let address = match (&key, by_key) {
                (Some(key), true) => region.at(Some(Row::Key(key.clone())), None),
                _ => region.at(Some(Row::Position(u32::try_from(position).unwrap_or(u32::MAX))), None),
            };
            let mut values = Map::new();
            for (offset, name) in region.columns.iter().enumerate() {
                let value = table_value(&cells, position, offset, shown, call)?;
                let blank = value.json.get("t").and_then(Value::as_str) == Some("blank");
                match value.json.get("v") {
                    Some(v) if !blank && !v.is_null() => {
                        values.insert(name.clone(), v.clone());
                    }
                    _ => {}
                }
            }
            let at = self.rows.len();
            self.by_address.insert(address.clone(), at);
            self.at.insert((table.clone(), position), at);
            if let Some(key) = &key {
                if named && once.contains(key) {
                    self.keyed.insert((table.clone(), key.clone()), at);
                }
                match self.holding_at.get(key) {
                    Some(&i) => {
                        if let Some((_, rows)) = self.holding.get_mut(i) {
                            rows.push(at);
                        }
                    }
                    None => {
                        self.holding_at.insert(key.clone(), self.holding.len());
                        self.holding.push((key.clone(), vec![at]));
                    }
                }
            }
            self.rows.push(IndexRow {
                address,
                key,
                values,
                names: Vec::new(),
            });
        }
        Ok(())
    }

    /// The keys the text of `values` names, each with its column, in column order and each
    /// once per column; `own` (the row's key) is never one.
    pub(super) fn names_in(&self, values: &Map<String, Value>, own: Option<&str>) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if !self.finder.any() {
            return out;
        }
        for (column, value) in values {
            let texts: Vec<&Value> = match value {
                Value::Array(items) => items.iter().collect(),
                other => vec![other],
            };
            for text in texts.into_iter().filter_map(Value::as_str) {
                for key in self.finder.keys_in(text) {
                    if Some(key.as_str()) != own && !out.iter().any(|(c, k)| c == column && *k == key) {
                        out.push((column.clone(), key));
                    }
                }
            }
        }
        out
    }

    /// The row at `address`.
    pub(super) fn row(&self, address: &str) -> Option<&IndexRow> {
        self.by_address.get(address).and_then(|&i| self.rows.get(i))
    }

    /// The row at `position` of the table whose address is `table`.
    pub(super) fn at(&self, table: &str, position: usize) -> Option<&IndexRow> {
        self.at
            .get(&(table.to_owned(), position))
            .and_then(|&i| self.rows.get(i))
    }

    /// The row of the table whose address is `table` that holds `key`, where it is the only
    /// one and the table's rows are named by key.
    pub(super) fn keyed(&self, table: &str, key: &str) -> Option<&IndexRow> {
        self.keyed
            .get(&(table.to_owned(), key.to_owned()))
            .and_then(|&i| self.rows.get(i))
    }

    /// The rows holding `key`.
    pub(super) fn holding(&self, key: &str) -> impl Iterator<Item = &IndexRow> {
        self.holding_at
            .get(key)
            .and_then(|&i| self.holding.get(i))
            .into_iter()
            .flat_map(|(_, rows)| rows.iter().filter_map(|&r| self.rows.get(r)))
    }

    /// The rows whose text names `key`, each with the column.
    pub(super) fn listing(&self, key: &str) -> impl Iterator<Item = (&IndexRow, &str)> {
        self.listing
            .get(key)
            .into_iter()
            .flatten()
            .filter_map(|(r, column)| self.rows.get(*r).map(|row| (row, column.as_str())))
    }

    /// How many keys the tables hold.
    pub(super) fn keys(&self) -> usize {
        self.holding.len()
    }
}

/// A key column's keys with a dot, when every key is a dotted number and one has a dot;
/// else none.
fn dotted_keys(keys: &RowKeys) -> Vec<String> {
    let held: Vec<&String> = keys.keys.iter().flatten().collect();
    if held.is_empty() || !held.iter().all(|k| is_dotted_key(k)) {
        return Vec::new();
    }
    held.into_iter().filter(|k| k.contains('.')).cloned().collect()
}
