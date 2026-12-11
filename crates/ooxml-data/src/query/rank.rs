//! A sort's first key, a chunk at a time ([`Leaders`]): of one chunk's rows, only those that
//! can be among the best `k`. A chunk whose statistics say none can is never read; the
//! rest are ranked by a typed key (numbers, dates and times as integers that sort as they
//! do; text by its dictionary's values, each compared once), with no value made per row.
//! The sort itself ([`super::select::TopK`]) sees only the rows kept.

use super::cell::{text_at, Cell, ColumnType};
use crate::ColumnStats;
use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Float64Type, Int32Type, Int64Type, Time64MicrosecondType, TimestampMicrosecondType,
    TimestampMillisecondType, TimestampNanosecondType, TimestampSecondType,
};
use arrow_array::{Array, ArrayRef, ArrowPrimitiveType, PrimitiveArray};
use arrow_schema::{DataType, TimeUnit};
use std::cmp::Ordering;

const SIGN: u64 = 1 << 63;

/// A blank's key: past every value's, in either direction.
const BLANK: u128 = 1 << 64;

/// The first key of a sort: its column's type, its direction, and whether rows that tie on
/// it are decided by more keys (then every row tying with the last kept is kept too).
#[derive(Debug, Clone, Copy)]
pub(super) struct Leaders {
    pub kind: ColumnType,
    pub desc: bool,
    pub more_keys: bool,
}

impl Leaders {
    /// Whether `stats` (of a chunk) say each of its values is worse than `bar`, the worst
    /// first key kept: then no row of the chunk can be among the best. Blanks come last.
    pub fn rules_out(&self, stats: &ColumnStats, rows: u32, bar: &Cell) -> bool {
        if bar.is_blank() {
            return false;
        }
        let best = if self.desc { &stats.max } else { &stats.min };
        let Some(best) = best.as_ref().map(|a| Cell::at(a, self.kind, 0)) else {
            // No bound: only a chunk of blanks is out.
            return stats.blanks == Some(rows);
        };
        if best.is_blank() {
            return false;
        }
        let o = best.order(bar);
        if self.desc {
            o == Ordering::Less
        } else {
            o == Ordering::Greater
        }
    }

    /// The rows of `array` (one chunk of the key column) in `mask` that can be among the
    /// best `k` by this key, `bar` the worst first key kept so far: the chunk's own best `k`
    /// (and, with more keys, every row tying with its last).
    pub fn keep(&self, array: &ArrayRef, mask: &[bool], k: usize, bar: Option<&Cell>) -> Vec<usize> {
        if k == 0 {
            return Vec::new();
        }
        match sort_keys(array, self.desc) {
            Some(keys) => {
                let bar = bar.and_then(|b| self.key_of(b));
                let entries = mask
                    .iter()
                    .enumerate()
                    .filter(|&(i, &m)| m && bar.is_none_or(|b| keys.get(i).is_some_and(|&x| x <= b)))
                    .map(|(i, _)| (keys.get(i).copied().unwrap_or(BLANK), i));
                self.best(entries.collect(), k, |a, b| a.cmp(b))
            }
            None => self.keep_text(array, mask, k, bar),
        }
    }

    /// As [`Leaders::keep`], for text: a dictionary's values ranked once each.
    fn keep_text(&self, array: &ArrayRef, mask: &[bool], k: usize, bar: Option<&Cell>) -> Vec<usize> {
        let desc = self.desc;
        // Text compared in the sort's order; a blank (None) last.
        let cmp = move |a: &Option<&str>, b: &Option<&str>| match (a, b) {
            (Some(a), Some(b)) if desc => b.cmp(a),
            (Some(a), Some(b)) => a.cmp(b),
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
        };
        let bar: Option<Option<&str>> = bar.map(|b| match b {
            Cell::Text(t) => Some(&**t),
            _ => None,
        });
        let fits = |t: &Option<&str>| bar.as_ref().is_none_or(|b| cmp(t, b) != Ordering::Greater);
        if let Some(dict) = array.as_dictionary_opt::<Int32Type>() {
            // Each value used by a row in `mask`, tested and ranked once.
            let strings = dict.values().as_string::<i32>();
            let keys = dict.keys();
            let entry = |i: usize| {
                keys.is_valid(i)
                    .then(|| usize::try_from(keys.value(i)).ok())
                    .flatten()
                    .filter(|&e| e < strings.len() && strings.is_valid(e))
            };
            let mut used = vec![false; strings.len()];
            let mut blank = false;
            for (i, _) in mask.iter().enumerate().filter(|(_, &m)| m) {
                match entry(i) {
                    Some(e) => {
                        if let Some(u) = used.get_mut(e) {
                            *u = true;
                        }
                    }
                    None => blank = true,
                }
            }
            let text = |e: Option<usize>| e.map(|e| strings.value(e));
            let mut entries: Vec<(Option<&str>, Option<usize>)> = used
                .iter()
                .enumerate()
                .filter(|(_, &u)| u)
                .map(|(e, _)| (text(Some(e)), Some(e)))
                .chain(blank.then_some((None, None)))
                .filter(|(t, _)| fits(t))
                .collect();
            // The best `k` values; their rows are at least `k` (each value has one).
            let worst = if entries.len() > k {
                entries.select_nth_unstable_by(k - 1, |a, b| cmp(&a.0, &b.0));
                entries.get(k - 1).map(|e| e.0)
            } else {
                None
            };
            let mut kept = vec![false; strings.len()];
            let mut kept_blank = false;
            for (t, e) in &entries {
                if worst.is_none_or(|w| cmp(t, &w) != Ordering::Greater) {
                    match e {
                        Some(e) => {
                            if let Some(k) = kept.get_mut(*e) {
                                *k = true;
                            }
                        }
                        None => kept_blank = true,
                    }
                }
            }
            let rows = mask.iter().enumerate().filter(|(_, &m)| m).filter_map(|(i, _)| {
                let e = entry(i);
                let keep = e.map_or(kept_blank, |e| kept.get(e).copied().unwrap_or(false));
                keep.then_some((text(e), i))
            });
            return self.best(rows.collect(), k, cmp);
        }
        let entries = mask
            .iter()
            .enumerate()
            .filter(|(_, &m)| m)
            .map(|(i, _)| ((!array.is_null(i)).then(|| text_at(array, i)), i))
            .filter(|(t, _)| fits(t));
        self.best(entries.collect(), k, cmp)
    }

    /// The rows of `entries` (each a key and its row, in row order) that can be among the
    /// best `k`: by their key and then their row, or with more keys every row tying with
    /// the `k`th best key.
    fn best<K: Copy>(&self, mut entries: Vec<(K, usize)>, k: usize, cmp: impl Fn(&K, &K) -> Ordering) -> Vec<usize> {
        if entries.len() > k {
            if self.more_keys {
                entries.select_nth_unstable_by(k - 1, |a, b| cmp(&a.0, &b.0));
                if let Some(&(worst, _)) = entries.get(k - 1) {
                    entries.retain(|e| cmp(&e.0, &worst) != Ordering::Greater);
                }
            } else {
                entries.select_nth_unstable_by(k - 1, |a, b| cmp(&a.0, &b.0).then(a.1.cmp(&b.1)));
                entries.truncate(k);
            }
        }
        let mut rows: Vec<usize> = entries.into_iter().map(|(_, i)| i).collect();
        rows.sort_unstable();
        rows
    }

    /// The key [`sort_keys`] gives `cell`, a value of this key's column.
    fn key_of(&self, cell: &Cell) -> Option<u128> {
        let key = match *cell {
            Cell::Blank => return Some(BLANK),
            Cell::Bool(b) => u64::from(b),
            Cell::Int(n) | Cell::Time(n) | Cell::Stamp { ticks: n, .. } => int_key(n),
            Cell::Date(d) => int_key(i64::from(d)),
            Cell::Float(x) => float_key(x),
            Cell::Text(_) => return None,
        };
        Some(u128::from(if self.desc { !key } else { key }))
    }
}

fn int_key(n: i64) -> u64 {
    (n as u64) ^ SIGN
}

/// A double's key in `f64::total_cmp`'s order (the order [`Cell::order`] sorts by).
fn float_key(x: f64) -> u64 {
    let bits = x.to_bits();
    if bits & SIGN == 0 {
        bits ^ SIGN
    } else {
        !bits
    }
}

/// Each row's key of a column that is not text, in the sort's order (`desc`: the greatest
/// least), a blank's [`BLANK`], last either way; `None` for text.
fn sort_keys(array: &ArrayRef, desc: bool) -> Option<Vec<u128>> {
    fn keyed<T: ArrowPrimitiveType>(a: &PrimitiveArray<T>, desc: bool, key: impl Fn(T::Native) -> u64) -> Vec<u128> {
        let flip = if desc { u64::MAX } else { 0 };
        a.iter()
            .map(|v| v.map_or(BLANK, |v| u128::from(key(v) ^ flip)))
            .collect()
    }
    let int = |n: i64| int_key(n);
    Some(match array.data_type() {
        DataType::Float64 => keyed(array.as_primitive::<Float64Type>(), desc, float_key),
        DataType::Int64 => keyed(array.as_primitive::<Int64Type>(), desc, int),
        DataType::Date32 => keyed(array.as_primitive::<Date32Type>(), desc, |d| int(i64::from(d))),
        DataType::Time64(_) => keyed(array.as_primitive::<Time64MicrosecondType>(), desc, int),
        DataType::Timestamp(TimeUnit::Second, _) => keyed(array.as_primitive::<TimestampSecondType>(), desc, int),
        DataType::Timestamp(TimeUnit::Millisecond, _) => {
            keyed(array.as_primitive::<TimestampMillisecondType>(), desc, int)
        }
        DataType::Timestamp(TimeUnit::Microsecond, _) => {
            keyed(array.as_primitive::<TimestampMicrosecondType>(), desc, int)
        }
        DataType::Timestamp(TimeUnit::Nanosecond, _) => {
            keyed(array.as_primitive::<TimestampNanosecondType>(), desc, int)
        }
        DataType::Boolean => {
            let flip = if desc { u64::MAX } else { 0 };
            array
                .as_boolean()
                .iter()
                .map(|v| v.map_or(BLANK, |b| u128::from(u64::from(b) ^ flip)))
                .collect()
        }
        _ => return None,
    })
}
