//! The rows of a table that meet a filter, sorted and paged ([`select`]).

use super::rank::Leaders;
use super::{chosen, columns, matches, place, source, table, tests, Cell, Column, Condition, QueryError, Scan, Source};
use crate::Store;
use arrow_array::ArrayRef;
use std::cmp::Ordering;
use std::collections::HashMap;

/// One sort key: a column, ascending unless `desc`. Blanks come last either way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortKey {
    /// The column.
    pub column: String,
    /// Greatest first.
    pub desc: bool,
}

/// A query of one table: its rows that meet every condition, sorted, from `offset`, at
/// most `limit`. With no filter and no sort it reads rows by position.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// The columns to give, in this order; every column when empty.
    pub columns: Vec<String>,
    /// The conditions, all met.
    pub filter: Vec<Condition>,
    /// The sort keys, the first deciding first; the export's order when empty (and
    /// between rows the keys tie).
    pub sort: Vec<SortKey>,
    /// The matching rows to pass over first.
    pub offset: u64,
    /// The most rows to give.
    pub limit: usize,
}

/// A query's page of rows.
#[derive(Debug, Clone)]
pub struct Selection {
    /// Where it comes from.
    pub source: Source,
    /// Its columns.
    pub columns: Vec<Column>,
    /// Each row's place in its table (from 0: the export's order).
    pub rows: Vec<u64>,
    /// Each row's values, one per column.
    pub cells: Vec<Vec<Cell>>,
    /// The rows that meet the filter, before the offset and the limit.
    pub total: u64,
    /// Chunks the statistics ruled out, never read.
    pub skipped_chunks: u64,
}

/// The rows of `store`'s table `name` that `query` asks for.
///
/// # Errors
/// No such table or column; an operator or value that does not fit its column; the store
/// cannot be read; cancelled.
pub fn select(store: &Store, name: &str, query: &Query, scan: Scan<'_>) -> Result<Selection, QueryError> {
    let table = table(store, name)?;
    let all = columns(table)?;
    let tests = tests(table, &all, &query.filter)?;
    let shown = chosen(table, &all, &query.columns)?;
    let keys: Vec<((usize, Column), bool)> = query
        .sort
        .iter()
        .map(|k| Ok((place(table, &all, &k.column)?, k.desc)))
        .collect::<Result<_, QueryError>>()?;
    let wanted = usize::try_from(query.offset)
        .unwrap_or(usize::MAX)
        .saturating_add(query.limit);
    let (total, skipped, picked) = if tests.is_empty() && keys.is_empty() {
        let rows = table.rows();
        (
            rows,
            0,
            (query.offset..rows.min(query.offset.saturating_add(query.limit as u64))).collect(),
        )
    } else if keys.is_empty() {
        let mut first: Vec<u64> = Vec::new();
        let (total, skipped) = matches(table, &tests, scan, |_, start, mask| {
            let room = wanted.saturating_sub(first.len());
            first.extend(
                mask.iter()
                    .enumerate()
                    .filter(|(_, &m)| m)
                    .take(room)
                    .map(|(i, _)| start + i as u64),
            );
            Ok(())
        })?;
        let from = usize::try_from(query.offset).unwrap_or(usize::MAX).min(first.len());
        (total, skipped, first.split_off(from))
    } else {
        let (total, skipped, rows) = sorted(table, &tests, &keys, wanted, scan)?;
        let from = usize::try_from(query.offset).unwrap_or(usize::MAX).min(rows.len());
        (total, skipped, rows.get(from..).unwrap_or_default().to_vec())
    };
    let cells = read_rows(table, &shown, &picked, scan)?;
    let names: Vec<&str> = shown.iter().map(|(_, c)| c.name.as_str()).collect();
    Ok(Selection {
        source: source(store, table, &names),
        columns: shown.into_iter().map(|(_, c)| c).collect(),
        rows: picked,
        cells,
        total,
        skipped_chunks: skipped,
    })
}

/// The best `wanted` rows of `table` meeting `tests` by the sort `keys` (each a column with
/// its place, and descending), best first; the matches, and the chunks skipped unread.
fn sorted(
    table: &crate::Table,
    tests: &[super::filter::Test],
    keys: &[((usize, Column), bool)],
    wanted: usize,
    scan: Scan<'_>,
) -> Result<(u64, u64, Vec<u64>), QueryError> {
    let mut best = TopK::new(wanted, keys.iter().map(|&(_, desc)| desc).collect());
    let ((first, first_column), desc) = keys
        .first()
        .cloned()
        .ok_or_else(|| QueryError::Data(crate::DataError::Invalid("a sort with no key".to_owned())))?;
    let leaders = Leaders {
        kind: first_column.kind,
        desc,
        more_keys: keys.len() > 1,
    };
    let (total, skipped) = matches(table, tests, scan, |chunk, start, mask| {
        // A chunk whose first keys are all worse than the worst kept is not read.
        let rows = u32::try_from(mask.len()).unwrap_or(u32::MAX);
        if let (Some(bar), Some(stats)) = (best.bar(), table.stats(first, chunk)) {
            if leaders.rules_out(&stats, rows, bar) {
                return Ok(());
            }
        }
        let lead = table.column_chunk(first, chunk, scan.cache)?;
        let kept = leaders.keep(&lead, mask, wanted, best.bar());
        if kept.is_empty() {
            return Ok(());
        }
        let arrays: Vec<ArrayRef> = std::iter::once(Ok(lead))
            .chain(
                keys.iter()
                    .skip(1)
                    .map(|((column, _), _)| table.column_chunk(*column, chunk, scan.cache)),
            )
            .collect::<Result<_, _>>()?;
        for i in kept {
            let cells = keys.iter().zip(&arrays).map(|(((_, c), _), a)| Cell::at(a, c.kind, i));
            best.push(cells.collect(), start + i as u64);
        }
        best.settle();
        Ok(())
    })?;
    Ok((total, skipped, best.finish()))
}

/// The values of `columns` of each of `rows` of `table`, reading each chunk once.
pub(super) fn read_rows(
    table: &crate::Table,
    columns: &[(usize, Column)],
    rows: &[u64],
    scan: Scan<'_>,
) -> Result<Vec<Vec<Cell>>, QueryError> {
    let mut starts = Vec::with_capacity(table.chunk_rows().len());
    let mut at = 0u64;
    for &n in table.chunk_rows() {
        starts.push(at);
        at += u64::from(n);
    }
    let mut read: HashMap<(usize, usize), ArrayRef> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for &row in rows {
        let chunk = starts.partition_point(|&s| s <= row).saturating_sub(1);
        let i = usize::try_from(row - starts.get(chunk).copied().unwrap_or(0)).unwrap_or(0);
        let mut cells = Vec::with_capacity(columns.len());
        for (c, column) in columns {
            let c = *c;
            let array = match read.get(&(c, chunk)) {
                Some(a) => a.clone(),
                None => {
                    let a = table.column_chunk(c, chunk, scan.cache)?;
                    read.insert((c, chunk), a.clone());
                    a
                }
            };
            cells.push(Cell::at(&array, column.kind, i));
        }
        out.push(cells);
    }
    Ok(out)
}

/// The best `k` rows by their keys, kept as they come: a buffer of at most `2k` rows,
/// sorted and cut back to `k` when full.
pub(super) struct TopK {
    k: usize,
    desc: Vec<bool>,
    rows: Vec<(Vec<Cell>, u64)>,
    /// The first key of the worst row kept at the last cut: a row whose first key is
    /// worse cannot be among the best.
    bar: Option<Cell>,
}

impl TopK {
    pub(super) fn new(k: usize, desc: Vec<bool>) -> Self {
        Self {
            k,
            desc,
            rows: Vec::new(),
            bar: None,
        }
    }

    /// The first key of the worst row kept at the last cut, once `k` rows are kept.
    pub(super) fn bar(&self) -> Option<&Cell> {
        self.bar.as_ref()
    }

    /// Cuts the rows kept back to the best `k` (a chunk's rows pushed).
    pub(super) fn settle(&mut self) {
        self.cut();
    }

    /// Whether a row whose keys begin with `first` is worse than every row kept.
    pub(super) fn hopeless(&self, first: &Cell) -> bool {
        match (&self.bar, self.desc.first()) {
            (Some(bar), Some(&desc)) => Self::compare(first, bar, desc) == Ordering::Greater,
            _ => false,
        }
    }

    /// One key of two rows in the sort's order: blanks last.
    pub(super) fn compare(x: &Cell, y: &Cell, desc: bool) -> Ordering {
        match (x.is_blank(), y.is_blank()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            _ if desc => y.order(x),
            _ => x.order(y),
        }
    }

    fn order(desc: &[bool], a: &(Vec<Cell>, u64), b: &(Vec<Cell>, u64)) -> Ordering {
        for ((x, y), &desc) in a.0.iter().zip(&b.0).zip(desc) {
            let o = Self::compare(x, y, desc);
            if o != Ordering::Equal {
                return o;
            }
        }
        a.1.cmp(&b.1)
    }

    pub(super) fn push(&mut self, key: Vec<Cell>, row: u64) {
        if self.k == 0 {
            return;
        }
        self.rows.push((key, row));
        if self.rows.len() >= self.k.saturating_mul(2).max(1024) {
            self.cut();
        }
    }

    fn cut(&mut self) {
        let desc = &self.desc;
        if self.rows.len() > self.k {
            self.rows
                .select_nth_unstable_by(self.k - 1, |a, b| Self::order(desc, a, b));
            self.rows.truncate(self.k);
        }
        if self.k > 0 && self.rows.len() == self.k {
            self.bar = self
                .rows
                .iter()
                .max_by(|a, b| Self::order(desc, a, b))
                .and_then(|(key, _)| key.first().cloned());
        }
    }

    pub(super) fn finish(mut self) -> Vec<u64> {
        self.cut();
        let desc = &self.desc;
        self.rows.sort_by(|a, b| Self::order(desc, a, b));
        self.rows.into_iter().map(|(_, row)| row).collect()
    }
}
