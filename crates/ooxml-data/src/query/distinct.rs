//! A column's distinct values with their counts ([`distinct`]), and each column's profile
//! ([`profile`]).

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
use std::collections::{HashMap, HashSet};

/// A column's distinct values among the rows that meet a filter.
#[derive(Debug, Clone)]
pub struct Distinct {
    /// Where it comes from.
    pub source: Source,
    /// The column.
    pub column: Column,
    /// The most frequent values first (then by value), at most the limit asked for; blanks
    /// are counted apart ([`Distinct::blanks`]).
    pub values: Vec<(Cell, u64)>,
    /// The distinct values, blanks aside: all of them, however many were given.
    pub distinct: u64,
    /// The rows that meet the filter.
    pub rows: u64,
    /// Those rows blank in the column.
    pub blanks: u64,
}

/// The distinct values of `column` of `store`'s table `name` among its rows meeting
/// `filter`, the `limit` most frequent given.
///
/// # Errors
/// As [`super::select`]; more than `cap` distinct values (`max_distinct`): the refusal
/// names the cap, and a narrower filter answers.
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
    let mut counts: HashMap<Cell, u64> = HashMap::new();
    let mut blanks = 0u64;
    let (rows, _) = matches(table, &tests, scan, |chunk, _, mask| {
        let array = table.column_chunk(at, chunk, scan.cache)?;
        tally(&array, kind, mask, |cell, n| match cell {
            Cell::Blank => blanks += n,
            cell => *counts.entry(cell).or_default() += n,
        });
        if counts.len() > cap {
            return Err(QueryError::Limit {
                limit: "max_distinct",
                max: cap as u64,
                found: None,
                way_out: "a narrower filter",
            });
        }
        Ok(())
    })?;
    let mut values: Vec<(Cell, u64)> = counts.into_iter().collect();
    let total = values.len() as u64;
    values.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.order(&b.0)));
    values.truncate(limit);
    Ok(Distinct {
        source: source(store, table, &[column]),
        column: the_column,
        values,
        distinct: total,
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

/// The profile of `columns` (every column when empty) of `store`'s table `name`: each
/// column's type, blanks, distinct values (exact up to `cap`) and least and greatest
/// values, and how it was read.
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
        let kind = column.kind;
        let mut seen = if kind == ColumnType::Text {
            Seen::text()
        } else {
            Seen::numbers()
        };
        for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
            scan.check(table)?;
            let array = table.column_chunk(c, chunk, scan.cache)?;
            seen.add(&array, kind, rows, cap);
        }
        let (blanks, distinct, min, max) = seen.finish(kind, cap);
        out.push(ColumnProfile {
            reading: source.readings.iter().find(|r| r.column == column.name).cloned(),
            column,
            blanks,
            distinct,
            min,
            max,
        });
    }
    Ok(Profile { source, columns: out })
}

/// What a profile has seen of one column: its blanks, its distinct values (until past the
/// cap) and its least and greatest values.
enum Seen {
    /// Text: the values.
    Text {
        blanks: u64,
        values: HashSet<Cell>,
        over: bool,
        min: Cell,
        max: Cell,
    },
    /// Anything else: each value as a key that sorts as the value does ([`order_keys`]),
    /// kept sorted and distinct.
    Numbers {
        blanks: u64,
        keys: Vec<u64>,
        over: bool,
        min: Option<u64>,
        max: Option<u64>,
    },
}

impl Seen {
    fn text() -> Self {
        Self::Text {
            blanks: 0,
            values: HashSet::new(),
            over: false,
            min: Cell::Blank,
            max: Cell::Blank,
        }
    }

    fn numbers() -> Self {
        Self::Numbers {
            blanks: 0,
            keys: Vec::new(),
            over: false,
            min: None,
            max: None,
        }
    }

    /// One chunk of `rows` rows of the column.
    fn add(&mut self, array: &ArrayRef, kind: ColumnType, rows: u32, cap: usize) {
        match self {
            Self::Text {
                blanks,
                values,
                over,
                min,
                max,
            } => {
                tally(array, kind, &vec![true; rows as usize], |cell, n| {
                    if cell.is_blank() {
                        *blanks += n;
                        return;
                    }
                    if min.is_blank() || cell.order(min).is_lt() {
                        *min = cell.clone();
                    }
                    if max.is_blank() || cell.order(max).is_gt() {
                        *max = cell.clone();
                    }
                    if !*over {
                        values.insert(cell);
                        *over = values.len() > cap;
                    }
                });
                if *over {
                    values.clear();
                }
            }
            Self::Numbers {
                blanks,
                keys,
                over,
                min,
                max,
            } => {
                *blanks += array.null_count() as u64;
                let mut chunk = order_keys(array);
                chunk.sort_unstable();
                chunk.dedup();
                *min = (*min).into_iter().chain(chunk.first().copied()).min();
                *max = (*max).into_iter().chain(chunk.last().copied()).max();
                if !*over {
                    *keys = merged(keys, &chunk);
                    if keys.len() > cap {
                        *over = true;
                        *keys = Vec::new();
                    }
                }
            }
        }
    }

    /// The blanks, the distinct values, the least and the greatest.
    fn finish(self, kind: ColumnType, cap: usize) -> (u64, Count, Cell, Cell) {
        let count = |over: bool, n: usize| {
            if over {
                Count::Over(cap as u64)
            } else {
                Count::Exact(n as u64)
            }
        };
        match self {
            Self::Text {
                blanks,
                values,
                over,
                min,
                max,
            } => (blanks, count(over, values.len()), min, max),
            Self::Numbers {
                blanks,
                keys,
                over,
                min,
                max,
            } => {
                let cell = |key: Option<u64>| key.map_or(Cell::Blank, |k| from_order_key(k, kind));
                (blanks, count(over, keys.len()), cell(min), cell(max))
            }
        }
    }
}

const SIGN: u64 = 1 << 63;

/// Two sorted runs of distinct keys as one.
fn merged(a: &[u64], b: &[u64]) -> Vec<u64> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut a, mut b) = (a.iter().peekable(), b.iter().peekable());
    loop {
        let next = match (a.peek(), b.peek()) {
            (Some(&&x), Some(&&y)) if x < y => a.next(),
            (Some(&&x), Some(&&y)) if x > y => b.next(),
            (Some(_), Some(_)) => {
                b.next();
                a.next()
            }
            (Some(_), None) => a.next(),
            (None, _) => b.next(),
        };
        match next {
            Some(&k) => out.push(k),
            None => return out,
        }
    }
}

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
