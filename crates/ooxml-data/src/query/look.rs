//! What a filter that finds nothing is told from: whether any row meets one condition
//! ([`holds`]), stopping at the first, and some values a column has ([`some_values`]), from
//! its chunks' statistics or its first chunk with values, never the whole column.

use super::distinct::Said;
use super::{columns, place, table, tests, Cell, ColumnType, Condition, QueryError, Scan};
use crate::Store;
use arrow_array::Array;

/// Whether a row of `store`'s table `name` meets `condition`.
///
/// # Errors
/// As [`super::select`].
pub fn holds(store: &Store, name: &str, condition: &Condition, scan: Scan<'_>) -> Result<bool, QueryError> {
    let table = table(store, name)?;
    for test in tests(table, &columns(table)?, std::slice::from_ref(condition))? {
        for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
            scan.check(table)?;
            if table
                .stats(test.column, chunk)
                .is_some_and(|s| test.rules_out(&s, rows))
            {
                continue;
            }
            let mut mask = vec![true; rows as usize];
            test.apply(&table.column_chunk(test.column, chunk, scan.cache)?, &mut mask);
            if mask.contains(&true) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Some values of a column.
#[derive(Debug, Clone)]
pub enum Values {
    /// The values of the first rows that have one, up to `rows` of them; `all`: every row
    /// of the column was read.
    First {
        /// The values, in the rows' order, repeats too.
        cells: Vec<Cell>,
        /// Every row of the column was read.
        all: bool,
    },
    /// The least and greatest, as the chunks' statistics say.
    Range(Cell, Cell),
}

/// The type of `column` of `store`'s table `name`, and some values it has: the least and
/// greatest of numbers, dates and times where the statistics say them; else those of the
/// first chunk with any.
///
/// # Errors
/// No such table or column; the store cannot be read; cancelled.
pub fn some_values(
    store: &Store,
    name: &str,
    column: &str,
    scan: Scan<'_>,
) -> Result<(ColumnType, Values), QueryError> {
    let table = table(store, name)?;
    let (at, column) = place(table, &columns(table)?, column)?;
    let kind = column.kind;
    if !matches!(kind, ColumnType::Text | ColumnType::Bool) {
        if let Some((least, greatest)) = Said::of(table, at, kind).bounds.filter(|(l, _)| !l.is_blank()) {
            return Ok((kind, Values::Range(least, greatest)));
        }
    }
    let chunks = table.chunk_rows();
    for (chunk, &rows) in chunks.iter().enumerate() {
        if table.stats(at, chunk).is_some_and(|s| s.blanks == Some(rows)) {
            continue;
        }
        scan.check(table)?;
        let array = table.column_chunk(at, chunk, scan.cache)?;
        let cells: Vec<Cell> = (0..array.len())
            .map(|i| Cell::at(&array, kind, i))
            .filter(|c| !c.is_blank())
            .collect();
        if !cells.is_empty() {
            let all = chunk + 1 == chunks.len();
            return Ok((kind, Values::First { cells, all }));
        }
    }
    Ok((
        kind,
        Values::First {
            cells: Vec::new(),
            all: true,
        },
    ))
}
