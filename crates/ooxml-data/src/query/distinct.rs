//! A column's distinct values with their counts ([`distinct`]), and each column's profile
//! ([`profile`]).

use super::tally::{largest, Tally};
use super::{
    chosen, columns, matches, place, source, table, tests, Cell, Column, ColumnType, Condition, QueryError, Scan,
    Source,
};
use crate::{ColumnReading, Store};
use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Float64Type, Int32Type, Int64Type, Time64MicrosecondType, TimestampMicrosecondType,
    TimestampMillisecondType, TimestampNanosecondType, TimestampSecondType,
};
use arrow_array::{Array, ArrayRef, ArrowPrimitiveType, PrimitiveArray};
use arrow_schema::{DataType, TimeUnit};
use foldhash::fast::RandomState;
use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// A column's distinct values among the rows that meet a filter.
#[derive(Debug, Clone)]
pub struct Distinct {
    /// Where it comes from.
    pub source: Source,
    /// The column.
    pub column: Column,
    /// The most frequent values first (then by value), at most the limit asked for, each
    /// with its exact count; blanks are counted apart ([`Distinct::blanks`]). Past the cap
    /// ([`Distinct::at_least`]), every value in more than [`Distinct::listed_above`] rows is
    /// here; rarer ones may not be.
    pub values: Vec<(Cell, u64)>,
    /// The distinct values, blanks aside: all of them; past the cap, a lower bound.
    pub distinct: u64,
    /// More distinct values than the cap: `distinct` is a lower bound.
    pub at_least: bool,
    /// Past the cap: every value in more rows than this is listed (0 when exact).
    pub listed_above: u64,
    /// The rows that meet the filter.
    pub rows: u64,
    /// Those rows blank in the column.
    pub blanks: u64,
}

/// The distinct values of `column` of `store`'s table `name` among its rows meeting
/// `filter`, the `limit` most frequent given.
///
/// Up to `cap` distinct values they are counted exactly. Past it the most frequent are found
/// with bounded memory (a summary of `cap` counters: every value in more than
/// `rows / (cap + 1)` rows is kept) and counted exactly in a second pass; the distinct count
/// is then a lower bound ([`Distinct::at_least`]).
///
/// # Errors
/// As [`super::select`].
pub fn distinct(
    store: &Store,
    name: &str,
    column: &str,
    filter: &[Condition],
    (limit, cap): (usize, usize),
    scan: Scan<'_>,
) -> Result<Distinct, QueryError> {
    let table = table(store, name)?;
    let all = columns(table)?;
    let tests = tests(table, &all, filter)?;
    let (at, the_column) = place(table, &all, column)?;
    let kind = the_column.kind;
    let mut counts: Tally<Cell> = Tally::new(cap, cap);
    let mut blanks = 0u64;
    let (rows, _) = matches(table, &tests, scan, |chunk, _, mask| {
        let array = table.column_chunk(at, chunk, scan.cache)?;
        tally(&array, kind, mask, |cell, n| match cell {
            Cell::Blank => blanks += n,
            cell => counts.add(&cell, n),
        });
        Ok(())
    })?;
    let (at_least, seen) = (counts.over(), counts.len());
    let mut found = counts.into_counts();
    if at_least {
        // The summary's values, counted exactly.
        found.values_mut().for_each(|n| *n = 0);
        matches(table, &tests, scan, |chunk, _, mask| {
            let array = table.column_chunk(at, chunk, scan.cache)?;
            tally(&array, kind, mask, |cell, n| {
                if let Some(count) = found.get_mut(&cell) {
                    *count += n;
                }
            });
            Ok(())
        })?;
    }
    let total = if at_least {
        (cap as u64 + 1).max(seen as u64)
    } else {
        found.len() as u64
    };
    let values = largest(found, limit, Cell::order);
    Ok(Distinct {
        source: source(store, table, &[column]),
        column: the_column,
        values,
        distinct: total,
        at_least,
        listed_above: if at_least {
            (rows - blanks) / (cap as u64 + 1)
        } else {
            0
        },
        rows,
        blanks,
    })
}

/// Calls `each` with each value of `array`'s rows in `mask` and how many times it comes:
/// a dictionary's values once each.
fn tally(array: &ArrayRef, kind: ColumnType, mask: &[bool], mut each: impl FnMut(Cell, u64)) {
    if let Some(dict) = array.as_dictionary_opt::<Int32Type>() {
        let strings = dict.values().as_string::<i32>();
        let mut counts = vec![0u64; strings.len()];
        let mut blanks = 0;
        let keys = dict.keys();
        for (i, _) in mask.iter().enumerate().filter(|(_, &m)| m) {
            match keys.is_valid(i).then(|| usize::try_from(keys.value(i)).ok()).flatten() {
                Some(k) => match counts.get_mut(k) {
                    Some(n) => *n += 1,
                    None => blanks += 1,
                },
                None => blanks += 1,
            }
        }
        for (k, &n) in counts.iter().enumerate().filter(|(_, &n)| n > 0) {
            each(Cell::Text(strings.value(k).into()), n);
        }
        if blanks > 0 {
            each(Cell::Blank, blanks);
        }
    } else {
        for (i, _) in mask.iter().enumerate().filter(|(_, &m)| m) {
            each(Cell::at(array, kind, i), 1);
        }
    }
}

/// A count that stopped at its cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    /// Exactly this many.
    Exact(u64),
    /// More than this many (the cap): never a guessed number.
    Over(u64),
}

/// One column's profile.
#[derive(Debug, Clone)]
pub struct ColumnProfile {
    /// The column.
    pub column: Column,
    /// Its blank rows.
    pub blanks: u64,
    /// Its distinct values, blanks aside.
    pub distinct: Count,
    /// Its least value (blank if every row is).
    pub min: Cell,
    /// Its greatest value.
    pub max: Cell,
    /// Its most frequent values, at most [`TOP_VALUES`], most first (then by value), each
    /// with its exact count. Past the cap of distinct values, only values in more than
    /// [`ColumnProfile::top_above`] rows.
    pub top: Vec<(Cell, u64)>,
    /// Past the cap: the rows a value is in more than to be listed in `top` (the column's
    /// values over [`TOP_SHARE`]); 0 when `top` is exact.
    pub top_above: u64,
    /// How it was read, where a reading applied.
    pub reading: Option<ColumnReading>,
}

/// A table's profile.
#[derive(Debug, Clone)]
pub struct Profile {
    /// Where it comes from.
    pub source: Source,
    /// Each column's, in the order asked for.
    pub columns: Vec<ColumnProfile>,
}

/// The most frequent values a profile gives per column.
pub const TOP_VALUES: usize = 5;

/// Past the cap of distinct values, a profile lists a value as frequent when it is in more
/// than one in this many of the column's values (5%).
pub const TOP_SHARE: u64 = 20;

/// The profile of `columns` (every column when empty) of `store`'s table `name`: each
/// column's type, blanks, distinct values (exact up to `cap`), least and greatest values,
/// most frequent values, and how it was read.
///
/// A chunk's statistics give its blanks and its least and greatest values unread. Past
/// `cap` distinct values a column is read on only while one of its values could be in more
/// than 5% of its rows (which the chunks' distinct counts can rule out), and then its
/// frequent values are counted exactly in a second pass.
///
/// # Errors
/// No such table or column; the store cannot be read; cancelled.
pub fn profile(
    store: &Store,
    name: &str,
    columns_asked: &[String],
    cap: usize,
    scan: Scan<'_>,
) -> Result<Profile, QueryError> {
    let table = table(store, name)?;
    let all = columns(table)?;
    let asked = chosen(table, &all, columns_asked)?;
    let names: Vec<&str> = asked.iter().map(|(_, c)| c.name.as_str()).collect();
    let source = source(store, table, &names);
    let mut out = Vec::with_capacity(asked.len());
    for (c, column) in asked {
        let (blanks, distinct, (min, max), (top, top_above)) = profile_column(table, c, column.kind, cap, scan)?;
        out.push(ColumnProfile {
            reading: source.readings.iter().find(|r| r.column == column.name).cloned(),
            column,
            blanks,
            distinct,
            min,
            max,
            top,
            top_above,
        });
    }
    Ok(Profile { source, columns: out })
}

/// What the chunks' statistics say of a column: its blanks, its least and greatest values
/// (each `None` where a chunk does not say), and the most rows one value can be in (`None`
/// where a chunk has no distinct count).
pub(super) struct Said {
    blanks: Option<u64>,
    pub(super) bounds: Option<(Cell, Cell)>,
    most_of_one: Option<u64>,
}

impl Said {
    pub(super) fn of(table: &crate::Table, c: usize, kind: ColumnType) -> Self {
        let (mut blanks, mut most, mut least, mut greatest) =
            (Some(0u64), Some(0u64), Some(Cell::Blank), Some(Cell::Blank));
        let mut bounded = true;
        for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
            let stats = table.stats(c, chunk).unwrap_or_default();
            let chunk_blanks = stats.blanks.map(u64::from);
            blanks = blanks.zip(chunk_blanks).map(|(a, b)| a + b);
            let filled = chunk_blanks.map(|b| u64::from(rows).saturating_sub(b));
            // Of `filled` values `distinct` differ: one is in at most `filled - distinct + 1`
            // (a float's 0 and -0 differ in bits, and count as one value: one more).
            let slack = u64::from(kind == ColumnType::Float);
            most = most
                .zip(filled.zip(stats.distinct))
                .map(|(m, (f, d))| m + (f + 1 + slack).saturating_sub(u64::from(d)).min(f));
            if filled == Some(0) {
                continue;
            }
            match (&stats.min, &stats.max) {
                (Some(lo), Some(hi)) => {
                    let (lo, hi) = (Cell::at(lo, kind, 0), Cell::at(hi, kind, 0));
                    if let (Some(l), Some(g)) = (&mut least, &mut greatest) {
                        if l.is_blank() || lo.order(l).is_lt() {
                            *l = lo;
                        }
                        if g.is_blank() || hi.order(g).is_gt() {
                            *g = hi;
                        }
                    }
                }
                _ => bounded = false,
            }
        }
        Self {
            blanks,
            bounds: bounded.then(|| least.zip(greatest)).flatten(),
            most_of_one: most,
        }
    }
}

/// One column's blanks, distinct values, least and greatest, and most frequent values.
#[allow(clippy::type_complexity)] // one column's answer, named by `profile`
fn profile_column(
    table: &crate::Table,
    c: usize,
    kind: ColumnType,
    cap: usize,
    scan: Scan<'_>,
) -> Result<(u64, Count, (Cell, Cell), (Vec<(Cell, u64)>, u64)), QueryError> {
    let said = Said::of(table, c, kind);
    if kind == ColumnType::Text {
        let cell = |t: &String| Cell::Text(t.as_str().into());
        let counted = |array: &ArrayRef, rows: u32, each: &mut dyn FnMut(&str, u64)| texts_counted(array, rows, each);
        profile_values::<String, str>(table, c, &said, (cap, scan), (counted, cell))
    } else {
        let cell = move |k: &u64| from_order_key(*k, kind);
        let counted = |array: &ArrayRef, _: u32, each: &mut dyn FnMut(&u64, u64)| numbers_counted(array, each);
        profile_values::<u64, u64>(table, c, &said, (cap, scan), (counted, cell))
    }
}

/// [`profile_column`] for values kept as `K` and read as `Q` (`String` and `str`, or the
/// numbers' keys, [`order_keys`]): `counted` gives each value of a chunk once with its rows,
/// and returns its blanks; `cell` gives a value as a cell.
#[allow(clippy::type_complexity)] // as profile_column
fn profile_values<K, Q>(
    table: &crate::Table,
    c: usize,
    said: &Said,
    (cap, scan): (usize, Scan<'_>),
    (counted, cell): (
        impl Fn(&ArrayRef, u32, &mut dyn FnMut(&Q, u64)) -> u64,
        impl Fn(&K) -> Cell,
    ),
) -> Result<(u64, Count, (Cell, Cell), (Vec<(Cell, u64)>, u64)), QueryError>
where
    K: Hash + Eq + Ord + Borrow<Q>,
    Q: Hash + Eq + Ord + ToOwned<Owned = K> + ?Sized,
{
    let read_all = said.bounds.is_none() || said.blanks.is_none();
    let filled = said.blanks.map(|b| table.rows().saturating_sub(b));
    // No value in more than 5% of the rows, by the chunks' own distinct counts.
    let none_frequent = said.most_of_one.zip(filled).is_some_and(|(m, f)| m * TOP_SHARE <= f);
    let mut seen: Seen<K> = Seen::new(cap, said.bounds.is_none());
    for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
        if seen.exact.is_none() && none_frequent && !read_all {
            break;
        }
        scan.check(table)?;
        let array = table.column_chunk(c, chunk, scan.cache)?;
        let filled = u64::from(rows).saturating_sub(array.logical_null_count() as u64);
        seen.blanks += counted(&array, rows, &mut |q, n| seen.add(q, n, filled));
    }
    let blanks = said.blanks.unwrap_or(seen.blanks);
    let bounds = said.bounds.clone().unwrap_or_else(|| {
        let at = |k: &Option<K>| k.as_ref().map_or(Cell::Blank, &cell);
        (at(&seen.least), at(&seen.greatest))
    });
    let Some(exact) = seen.exact else {
        let above = table.rows().saturating_sub(blanks) / TOP_SHARE;
        let mut counts: HashMap<K, u64, RandomState> = HashMap::default();
        if !none_frequent && !seen.candidates.is_empty() {
            // The candidates counted exactly, in a second pass.
            counts = seen.candidates.into_iter().map(|k| (k, 0)).collect();
            for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
                scan.check(table)?;
                let array = table.column_chunk(c, chunk, scan.cache)?;
                counted(&array, rows, &mut |q, n| {
                    if let Some(count) = counts.get_mut(q) {
                        *count += n;
                    }
                });
            }
        }
        let found = counts.iter().filter(|(_, &n)| n > above).map(|(k, &n)| (cell(k), n));
        let top = largest(found, TOP_VALUES, Cell::order);
        return Ok((blanks, Count::Over(cap as u64), bounds, (top, above)));
    };
    let distinct = Count::Exact(exact.len() as u64);
    let top = largest(exact.iter().map(|(k, &n)| (cell(k), n)), TOP_VALUES, Cell::order);
    Ok((blanks, distinct, bounds, (top, 0)))
}

/// What a profile has seen of one column: its values counted exactly while at most `cap`
/// differ (then `None`); the values frequent in some chunk, in more than a 20th of its
/// values (a value in more than a 20th of the column's is, in one chunk at least); its
/// blanks, and its least and greatest.
struct Seen<K> {
    cap: usize,
    /// Its least and greatest are wanted (the chunks' statistics do not say them).
    bounds: bool,
    exact: Option<HashMap<K, u64, RandomState>>,
    candidates: HashSet<K, RandomState>,
    blanks: u64,
    least: Option<K>,
    greatest: Option<K>,
}

impl<K: Hash + Eq + Ord> Seen<K> {
    fn new(cap: usize, bounds: bool) -> Self {
        Self {
            cap,
            bounds,
            exact: Some(HashMap::with_capacity_and_hasher(cap.min(1024), RandomState::default())),
            candidates: HashSet::default(),
            blanks: 0,
            least: None,
            greatest: None,
        }
    }

    /// `n` rows of the value `q`, of a chunk of `filled` values.
    fn add<Q>(&mut self, q: &Q, n: u64, filled: u64)
    where
        K: Borrow<Q>,
        Q: Hash + Eq + Ord + ToOwned<Owned = K> + ?Sized,
    {
        if self.bounds {
            if self.least.as_ref().is_none_or(|l| q < l.borrow()) {
                self.least = Some(q.to_owned());
            }
            if self.greatest.as_ref().is_none_or(|g| q > g.borrow()) {
                self.greatest = Some(q.to_owned());
            }
        }
        if n * TOP_SHARE > filled {
            self.candidates.insert(q.to_owned());
        }
        if let Some(exact) = &mut self.exact {
            let full = exact.len() >= self.cap;
            if let Some(count) = exact.get_mut(q) {
                *count += n;
            } else if full {
                // One more than the cap: past it, no longer exact.
                self.exact = None;
            } else {
                exact.insert(q.to_owned(), n);
            }
        }
    }
}

/// Calls `each` with each value of `array` (one chunk of a column that is not text) as its
/// key ([`order_keys`]) and how many rows have it, each once: keys close together (flags,
/// small integers, days) counted in place, others in a map of the chunk's own; its blanks.
fn numbers_counted(array: &ArrayRef, each: &mut dyn FnMut(&u64, u64)) -> u64 {
    let blanks = array.null_count() as u64;
    let keys = order_keys(array);
    let (Some(&lo), Some(&hi)) = (keys.iter().min(), keys.iter().max()) else {
        return blanks;
    };
    let span = hi - lo;
    if span < (keys.len() as u64).saturating_mul(4).min(1 << 20) {
        let mut counts = vec![0u64; usize::try_from(span + 1).unwrap_or(0)];
        for key in &keys {
            if let Some(n) = counts.get_mut(usize::try_from(key - lo).unwrap_or(usize::MAX)) {
                *n += 1;
            }
        }
        for (offset, &n) in counts.iter().enumerate().filter(|(_, &n)| n > 0) {
            each(&(lo + offset as u64), n);
        }
    } else {
        let mut counts: HashMap<u64, u64, RandomState> =
            HashMap::with_capacity_and_hasher(keys.len(), RandomState::default());
        for key in keys {
            *counts.entry(key).or_default() += 1;
        }
        for (key, n) in &counts {
            each(key, *n);
        }
    }
    blanks
}

/// Calls `each` with each text value of `array` (one chunk of `rows` rows of a text column)
/// and how many rows have it, each value once; its blanks.
fn texts_counted(array: &ArrayRef, rows: u32, each: &mut dyn FnMut(&str, u64)) -> u64 {
    let mut blanks = 0;
    if let Some(dict) = array.as_dictionary_opt::<Int32Type>() {
        let strings = dict.values().as_string::<i32>();
        let mut counts = vec![0u64; strings.len()];
        for key in dict.keys().iter() {
            match key
                .and_then(|k| usize::try_from(k).ok())
                .and_then(|k| counts.get_mut(k))
            {
                Some(n) => *n += 1,
                None => blanks += 1,
            }
        }
        for (k, &n) in counts.iter().enumerate().filter(|(_, &n)| n > 0) {
            if strings.is_valid(k) {
                each(strings.value(k), n);
            } else {
                blanks += n;
            }
        }
    } else {
        let mut counts: HashMap<&str, u64, RandomState> = HashMap::default();
        for text in array.as_string::<i32>().iter().take(rows as usize) {
            match text {
                Some(t) => *counts.entry(t).or_default() += 1,
                None => blanks += 1,
            }
        }
        for (t, n) in counts {
            each(t, n);
        }
    }
    blanks
}

const SIGN: u64 = 1 << 63;

/// The values of `array` (not text) that are not blank, each as a key that sorts as the
/// value does: an integer's bits with the sign flipped; a double's, negatives inverted (-0
/// as 0).
fn order_keys(array: &ArrayRef) -> Vec<u64> {
    fn keyed<T: ArrowPrimitiveType>(a: &PrimitiveArray<T>, key: impl Fn(T::Native) -> u64) -> Vec<u64> {
        a.iter().flatten().map(key).collect()
    }
    let int = |n: i64| (n as u64) ^ SIGN;
    match array.data_type() {
        DataType::Float64 => keyed(array.as_primitive::<Float64Type>(), |x| {
            let bits = (if x == 0.0 { 0.0f64 } else { x }).to_bits();
            if bits & SIGN == 0 {
                bits ^ SIGN
            } else {
                !bits
            }
        }),
        DataType::Int64 => keyed(array.as_primitive::<Int64Type>(), int),
        DataType::Date32 => keyed(array.as_primitive::<Date32Type>(), |d| int(i64::from(d))),
        DataType::Boolean => array.as_boolean().iter().flatten().map(u64::from).collect(),
        DataType::Time64(_) => keyed(array.as_primitive::<Time64MicrosecondType>(), int),
        DataType::Timestamp(TimeUnit::Second, _) => keyed(array.as_primitive::<TimestampSecondType>(), int),
        DataType::Timestamp(TimeUnit::Millisecond, _) => keyed(array.as_primitive::<TimestampMillisecondType>(), int),
        DataType::Timestamp(TimeUnit::Nanosecond, _) => keyed(array.as_primitive::<TimestampNanosecondType>(), int),
        _ => keyed(array.as_primitive::<TimestampMicrosecondType>(), int),
    }
}

/// The value of `key` ([`order_keys`]) in a column of `kind`.
fn from_order_key(key: u64, kind: ColumnType) -> Cell {
    let int = (key ^ SIGN) as i64;
    match kind {
        ColumnType::Float => Cell::Float(f64::from_bits(if key & SIGN != 0 { key ^ SIGN } else { !key })),
        ColumnType::Int => Cell::Int(int),
        ColumnType::Date => Cell::Date(i32::try_from(int).unwrap_or_default()),
        ColumnType::Timestamp { per_second, zoned } => Cell::Stamp {
            ticks: int,
            per_second,
            zoned,
        },
        ColumnType::Time => Cell::Time(int),
        ColumnType::Bool => Cell::Bool(key != 0),
        ColumnType::Text => Cell::Blank,
    }
}
