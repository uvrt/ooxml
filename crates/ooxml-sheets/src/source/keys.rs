//! Owns: a table's keys, as xlsx-agent 0.1's `read/regions.py` finds and looks them up: a
//! cell as a key ([`key_text`]: its text, or a whole number's digits), the columns that can
//! be a table's key ([`KeyFinder`]: every data cell a key, none twice; of several, a column
//! of dotted numbers alone where the others hold words), and one key column read once
//! ([`KeyIndex`]: each row's key, the keys rows share, a key looked up with the rows like it
//! when it is missing).
//!
//! Must not: read the cells: a caller hands each data row in.

use super::error::SourceError;
use super::region::{shape, NamesRows};
use crate::address::Row;
use crate::cells::{CellData, TypedCell, ValueType};
use ooxml_base::difflib::close::close_matches;
use ooxml_base::keys::{near, without_prefix, without_zeros};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::py_space;
use ooxml_base::pystr::{casefold, is_decimal};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The most keys [`KeyIndex::near`] compares a missing key with, beyond case and spaces.
const NEAR_KEYS: usize = 50_000;
/// The most rows a refusal lists by position.
const LISTED: usize = 50;

/// A cell as a key: its text, exactly, or a whole number's digits (`42` for 42 and 42.0);
/// `None` for anything else (a blank, empty text, a fraction, a date, a time, a logical
/// value, an error).
#[must_use]
pub fn key_text(cell: Option<&TypedCell>) -> Option<String> {
    let cell = cell?;
    match (cell.t, &cell.v) {
        (ValueType::Text, CellData::Text(text)) if !text.is_empty() => Some(text.clone()),
        (ValueType::Number, CellData::Integer(n)) => Some(n.to_string()),
        (ValueType::Number, CellData::Float(f)) if f.is_finite() && f.fract() == 0.0 => Some(format!("{f:.0}")),
        _ => None,
    }
}

/// Up to nine decimal digits from `at`: where they end.
fn digits(chars: &[char], at: usize) -> Option<usize> {
    let run = chars.iter().skip(at).take_while(|c| is_decimal(**c)).count();
    (1..=9).contains(&run).then_some(at + run)
}

/// Whether `key` is a dotted number -- digits in parts joined by dots, after at most a
/// letter or two and a dot (`4.1`, `4.1.2`, `A.5.1`) -- or whole digits (`4`).
#[must_use]
pub fn is_dotted_key(key: &str) -> bool {
    let chars: Vec<char> = key.chars().collect();
    let letters = chars.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let mut at = if (1..=2).contains(&letters) && chars.get(letters) == Some(&'.') {
        letters + 1
    } else {
        0
    };
    let Some(end) = digits(&chars, at) else {
        return false;
    };
    at = end;
    while at < chars.len() {
        if chars.get(at) != Some(&'.') {
            return false;
        }
        match digits(&chars, at + 1) {
            Some(end) => at = end,
            None => return false,
        }
    }
    true
}

/// The columns of a region that can be its key, from its data rows each given whole and in
/// order to [`KeyFinder::add`]: a column is dropped at its first cell that is not a key, or
/// a key met before.
pub(crate) struct KeyFinder {
    seen: Vec<Option<HashSet<String>>>,
    dotted: Vec<bool>,
    dot: Vec<bool>,
    wordy: Vec<usize>,
}

impl KeyFinder {
    pub(crate) fn new(width: usize) -> KeyFinder {
        KeyFinder {
            seen: (0..width).map(|_| Some(HashSet::new())).collect(),
            dotted: vec![true; width],
            dot: vec![false; width],
            wordy: vec![0; width],
        }
    }

    /// Whether the column `index` can still be the key.
    pub(crate) fn open(&self, index: usize) -> bool {
        matches!(self.seen.get(index), Some(Some(_)))
    }

    /// One row's keys, a key (or `None`) per column.
    pub(crate) fn add(&mut self, row: impl IntoIterator<Item = Option<String>>) {
        for (index, text) in row.into_iter().enumerate() {
            let Some(Some(keys)) = self.seen.get_mut(index) else {
                continue;
            };
            let Some(text) = text.filter(|t| !keys.contains(t)) else {
                if let Some(slot) = self.seen.get_mut(index) {
                    *slot = None;
                }
                continue;
            };
            if self.dotted.get(index).copied().unwrap_or(false) {
                if is_dotted_key(&text) {
                    if let Some(dot) = self.dot.get_mut(index) {
                        *dot = *dot || text.contains('.');
                    }
                } else if let Some(dotted) = self.dotted.get_mut(index) {
                    *dotted = false;
                }
            }
            if !text.chars().any(is_decimal) || text.chars().any(py_space) {
                if let Some(wordy) = self.wordy.get_mut(index) {
                    *wordy += 1;
                }
            }
            keys.insert(text);
        }
    }

    /// The candidate columns' positions.
    pub(crate) fn keys(&self) -> Vec<usize> {
        let found: Vec<usize> = (0..self.seen.len())
            .filter(|i| matches!(self.seen.get(*i), Some(Some(_))))
            .collect();
        if found.len() > 1 {
            let dotted: Vec<usize> = found
                .iter()
                .copied()
                .filter(|i| self.dotted.get(*i) == Some(&true) && self.dot.get(*i) == Some(&true))
                .collect();
            if let [only] = dotted.as_slice() {
                let count = |i: usize| self.seen.get(i).and_then(Option::as_ref).map_or(0, HashSet::len);
                let words = |i: usize| self.wordy.get(i).copied().unwrap_or(0);
                if found.iter().filter(|i| *i != only).all(|i| 2 * words(*i) >= count(*i)) {
                    return vec![*only];
                }
            }
        }
        found
    }
}

/// A region's (or a dataset's) key column, read once: each data row's key by position
/// (`None` for a cell that is no key), and the keys rows share, with their positions.
pub struct KeyIndex {
    /// The key column's name.
    pub column: String,
    /// Each data row's key, row 1 first.
    pub keys: Vec<Option<String>>,
    first: HashMap<String, usize>,
    order: Vec<String>,
    duplicates: HashMap<String, Vec<usize>>,
    /// The rows by what keys near theirs share with them, read at the first key no row has.
    apart: OnceLock<Apart>,
}

/// The positions of a column's rows by their key without its leading zeros, and without its
/// letter prefix.
#[derive(Default)]
struct Apart {
    zeros: HashMap<String, Vec<usize>>,
    bare: HashMap<String, Vec<usize>>,
}

/// A key no row has as given, read as the one near it ([`ooxml_base::keys::near`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearKey {
    /// The key asked for.
    pub asked: String,
    /// The key the row has.
    pub used: String,
    /// The row, from 1.
    pub position: usize,
}

/// The rows keys name ([`KeyIndex::rows`]).
pub struct KeyRows {
    /// Each row's position, from 1, in the keys' order.
    pub positions: Vec<usize>,
    /// Each row's key as the row has it.
    pub keys: Vec<String>,
    /// Those not as asked for.
    pub near: Vec<NearKey>,
}

impl KeyIndex {
    /// The index of `column`'s `keys`, row 1 first.
    #[must_use]
    pub fn new(column: String, keys: Vec<Option<String>>) -> KeyIndex {
        let mut first: HashMap<String, usize> = HashMap::new();
        let mut order = Vec::new();
        let mut duplicates: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, key) in keys.iter().enumerate() {
            let Some(key) = key else { continue };
            let position = index + 1;
            match first.get(key) {
                Some(&at) => duplicates.entry(key.clone()).or_insert_with(|| vec![at]).push(position),
                None => {
                    first.insert(key.clone(), position);
                    order.push(key.clone());
                }
            }
        }
        KeyIndex {
            column,
            keys,
            first,
            order,
            duplicates,
            apart: OnceLock::new(),
        }
    }

    /// The rows whose key is [`near`] `wanted`, a key no row has, in order.
    fn apart(&self, wanted: &str) -> Vec<usize> {
        let apart = self.apart.get_or_init(|| {
            let mut out = Apart::default();
            for (position, key) in (1..).zip(&self.keys) {
                let Some(key) = key else { continue };
                if let Some(zeros) = without_zeros(key) {
                    out.zeros.entry(zeros).or_default().push(position);
                }
                if let Some(bare) = without_prefix(key) {
                    out.bare.entry(bare.to_owned()).or_default().push(position);
                }
            }
            out
        });
        let bare = without_prefix(wanted);
        let mut found: Vec<usize> = without_zeros(wanted)
            .and_then(|zeros| apart.zeros.get(&zeros))
            .into_iter()
            .chain(apart.bare.get(wanted))
            .chain(bare.and_then(|bare| self.duplicates.get(bare)))
            .flatten()
            .chain(bare.and_then(|bare| self.first.get(bare)))
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        let key = |position: usize| self.keys.get(position.checked_sub(1)?)?.as_deref();
        found.retain(|position| key(*position).is_some_and(|k| near(k, wanted)));
        found
    }

    /// Every data row has a key, and no two share one.
    pub(crate) fn unique(&self) -> bool {
        self.duplicates.is_empty() && self.keys.iter().all(Option::is_some)
    }

    /// The rows `wanted` name (`set`: as a key set, whose refusal says which key), a key no
    /// row has read as the one row's near it.
    ///
    /// # Errors
    /// As [`Self::find`]; `duplicate_key` for a near key's row the set names already.
    pub fn rows(&self, region: &dyn NamesRows, wanted: &[String], set: bool) -> Result<KeyRows, SourceError> {
        let mut out = KeyRows {
            positions: Vec::with_capacity(wanted.len()),
            keys: Vec::with_capacity(wanted.len()),
            near: Vec::new(),
        };
        for (n, asked) in wanted.iter().enumerate() {
            let position = self.find(region, asked, set.then_some(n + 1))?;
            let used = position
                .checked_sub(1)
                .and_then(|p| self.keys.get(p).cloned().flatten());
            let used = used.unwrap_or_else(|| asked.clone());
            if used != *asked {
                out.near.push(NearKey {
                    asked: asked.clone(),
                    used: used.clone(),
                    position,
                });
            }
            out.positions.push(position);
            out.keys.push(used);
        }
        let mut named: HashMap<usize, usize> = HashMap::new();
        if !out.near.is_empty() {
            out.positions.iter().for_each(|p| *named.entry(*p).or_default() += 1);
        }
        if let Some(twice) = out.near.iter().find(|k| named.get(&k.position) > Some(&1)) {
            let row = region.row_text(Row::Position(as_row(twice.position)));
            return Err(SourceError::region(
                "duplicate_key",
                format!(
                    "two keys of the set name one row of {}, {row}, but for leading zeros or a prefix; name it once",
                    region.whole_text()
                ),
                vec![row],
            ));
        }
        Ok(out)
    }

    /// The position of the row whose key is `wanted`, else of the one row whose key is near
    /// it; `k_th` its place in a key set, for the
    /// message.
    ///
    /// # Errors
    /// `duplicate_key` (the rows by position) when two rows have it; `not_found` with the
    /// rows whose key is like it when none does; `duplicate_key` too when several are
    /// near it.
    fn find(&self, region: &dyn NamesRows, wanted: &str, k_th: Option<usize>) -> Result<usize, SourceError> {
        let whole = region.whole_text();
        let which = k_th.map_or_else(|| "that key".to_owned(), |n| format!("key {n} of the set"));
        if let Some(found) = self.duplicates.get(wanted) {
            let options = found
                .iter()
                .take(LISTED)
                .map(|p| region.row_text(Row::Position(as_row(*p))))
                .collect();
            return Err(SourceError::region(
                "duplicate_key",
                format!(
                    "{} rows of {whole} have {which} in column {}; name the row by its position",
                    found.len(),
                    repr_str(&self.column)
                ),
                options,
            ));
        }
        if let Some(&position) = self.first.get(wanted) {
            return Ok(position);
        }
        let apart = self.apart(wanted);
        if let [only] = apart.as_slice() {
            return Ok(*only);
        }
        if !apart.is_empty() {
            return Err(SourceError::region(
                "duplicate_key",
                format!(
                    "no row of {whole} has {which} in column {}, and {} have it but for leading zeros or a prefix; name the row by its position",
                    repr_str(&self.column),
                    apart.len()
                ),
                apart
                    .iter()
                    .take(LISTED)
                    .map(|p| region.row_text(Row::Position(as_row(*p))))
                    .collect(),
            ));
        }
        let near = self.near(wanted, 5);
        let like = if near.len() == 1 {
            "1 row has".to_owned()
        } else {
            format!("{} rows have", near.len())
        };
        let hint = if near.is_empty() {
            String::new()
        } else {
            format!("; {like} a key like it (case, spaces or a character apart): valid_options, by position")
        };
        Err(SourceError::not_found(
            "key",
            format!(
                "no row of {whole} has {which} in column {}{hint}{}",
                repr_str(&self.column),
                shape(region, self.keys.len())
            ),
            near.iter()
                .map(|p| region.row_text(Row::Position(as_row(*p))))
                .collect(),
        ))
    }

    /// The positions of the rows (at most `limit`) whose key is like `wanted` but not it:
    /// the same but for case and outer spaces first, then the closest by
    /// `difflib.get_close_matches` (in a column of at most [`NEAR_KEYS`] keys).
    fn near(&self, wanted: &str, limit: usize) -> Vec<usize> {
        let folded = casefold(wanted.trim_matches(py_space));
        let mut out: Vec<usize> = self
            .order
            .iter()
            .filter(|k| k.as_str() != wanted && casefold(k.trim_matches(py_space)) == folded)
            .filter_map(|k| self.first.get(k).copied())
            .collect();
        if out.len() < limit && self.order.len() <= NEAR_KEYS {
            let options: Vec<&str> = self.order.iter().map(String::as_str).collect();
            for key in close_matches(wanted, &options, limit, 0.8) {
                if let Some(&position) = self.first.get(&key) {
                    if key != wanted && !out.contains(&position) {
                        out.push(position);
                    }
                }
            }
        }
        out.truncate(limit);
        out.sort_unstable();
        out
    }
}

/// A position as a row number of an address.
pub(crate) fn as_row(position: usize) -> u32 {
    u32::try_from(position).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::{is_dotted_key, KeyIndex};
    use ooxml_base::keys::near;

    /// The rows looked up for a key are those a walk over all the keys finds near it.
    #[test]
    fn near_keys_looked_up_are_those_a_walk_finds() {
        let mut keys = vec![None, Some("R-north".to_owned())];
        for prefix in ["", "R", "R-", "S-", "REQ ", "é_", "R--", "3-"] {
            for number in 0..60 {
                for (zeros, rest) in [
                    ("", ""),
                    ("0", ""),
                    ("00", ""),
                    ("", ".05"),
                    ("", ".5"),
                    ("0", "-4"),
                    ("", "-04"),
                ] {
                    keys.push(Some(format!("{prefix}{zeros}{number}{rest}")));
                }
            }
        }
        keys.extend(keys.clone().into_iter().step_by(7));
        let index = KeyIndex::new("Id".to_owned(), keys.clone());
        let mut found = 0;
        for wanted in keys
            .iter()
            .flatten()
            .step_by(5)
            .map(String::as_str)
            .chain(["", "T-7", "R-0007"])
        {
            let walk: Vec<usize> = (1..)
                .zip(&keys)
                .filter(|(_, k)| k.as_deref().is_some_and(|k| near(k, wanted)))
                .map(|(position, _)| position)
                .collect();
            assert_eq!(index.apart(wanted), walk, "{wanted}");
            found += walk.len();
        }
        assert!(found > 1000, "{found}");
    }

    #[test]
    fn dotted_keys_are_numbers_in_parts() {
        for key in ["4", "4.1", "4.1.2", "A.5.1", "AB.12"] {
            assert!(is_dotted_key(key), "{key}");
        }
        for key in ["", "A5", "4.", ".4", "ABC.1", "1234567890", "4..1", "x"] {
            assert!(!is_dotted_key(key), "{key}");
        }
    }
}
