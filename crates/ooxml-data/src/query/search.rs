//! Text found in every column of every table of a store ([`search`]).

use super::filter::{texts, Test};
use super::{columns, Cell, ColumnType, Matcher, QueryError, Scan};
use crate::Store;

/// One value found: its table, its row (from 0), its column and the value.
#[derive(Debug, Clone)]
pub struct Hit {
    /// The table.
    pub table: String,
    /// The row's place in its table, from 0.
    pub row: u64,
    /// The column.
    pub column: String,
    /// The value.
    pub cell: Cell,
}

/// What a search found.
#[derive(Debug, Clone)]
pub struct Search {
    /// The export's content key, in hex.
    pub key: Option<String>,
    /// The values found, in all.
    pub total: u64,
    /// The values found in each table that has any, in the store's order.
    pub by_table: Vec<(String, u64)>,
    /// The first values found, at most the limit asked for: by table, then row, then
    /// column.
    pub hits: Vec<Hit>,
}

/// The values of every column of every table of `store` that `matcher` matches, the first
/// `limit` given and all counted. Text columns are matched as text. A number, date,
/// timestamp, time-of-day or bool column is compared by value with each searched text that reads as
/// its type, read once (`443` finds 443 and 443.0, not 1443; `2026-01-05` finds that day,
/// and any time that day in a timestamp column; `10:30` finds 10:30:00 in a time column); its values are never written out as
/// text, and its chunks whose min and max rule the values out are not read. A regular
/// expression searches text columns only. A child table's key columns and a parent's
/// count columns are not searched: they hold the importer's numbers, not the export's.
///
/// # Errors
/// The store cannot be read; cancelled.
pub fn search(store: &Store, matcher: &Matcher, limit: usize, scan: Scan<'_>) -> Result<Search, QueryError> {
    let mut found = Search {
        key: store.key_hex().map(str::to_owned),
        total: 0,
        by_table: Vec::new(),
        hits: Vec::new(),
    };
    for table in store.tables() {
        let all = columns(table)?;
        let searched: Vec<(usize, Option<Test>)> = all
            .iter()
            .enumerate()
            .filter(|(_, c)| c.role.is_none())
            .filter_map(|(at, c)| match c.kind {
                ColumnType::Text => Some((at, None)),
                _ => Test::any_of(matcher.texts(), c, at).map(|t| (at, Some(t))),
            })
            .collect();
        let mut in_table = 0u64;
        let mut start = 0u64;
        for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
            scan.check(table)?;
            let mut chunk_hits: Vec<(usize, usize, Cell)> = Vec::new();
            for (c, test) in &searched {
                let c = *c;
                let stats = table.stats(c, chunk);
                let ruled_out = match test {
                    Some(test) => stats.is_some_and(|s| test.rules_out(&s, rows)),
                    None => stats.is_some_and(|s| s.blanks == Some(rows)),
                };
                if ruled_out {
                    continue;
                }
                let array = table.column_chunk(c, chunk, scan.cache)?;
                let mut mask = vec![true; rows as usize];
                match test {
                    Some(test) => test.apply(&array, &mut mask),
                    None => texts(&array, &mut mask, |t| matcher.is_match(t)),
                }
                let kind = all.get(c).map_or(ColumnType::Text, |col| col.kind);
                let room = limit.saturating_sub(found.hits.len());
                let shown = mask.iter().enumerate().filter(|(_, &m)| m).take(room);
                let shown: Vec<(usize, usize, Cell)> = shown.map(|(i, _)| (i, c, Cell::at(&array, kind, i))).collect();
                let passed = mask.iter().filter(|&&m| m).count();
                in_table += passed as u64;
                chunk_hits.extend(shown);
            }
            chunk_hits.sort_unstable_by_key(|&(i, c, _)| (i, c));
            let room = limit.saturating_sub(found.hits.len());
            for (i, c, cell) in chunk_hits.into_iter().take(room) {
                found.hits.push(Hit {
                    table: table.name().to_owned(),
                    row: start + i as u64,
                    column: all.get(c).map(|c| c.name.clone()).unwrap_or_default(),
                    cell,
                });
            }
            start += u64::from(rows);
        }
        if in_table > 0 {
            found.total += in_table;
            found.by_table.push((table.name().to_owned(), in_table));
        }
    }
    Ok(found)
}
