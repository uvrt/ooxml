//! Text found in every column of every table of a store ([`search`]).

use super::filter::texts;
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

/// The characters a value of `kind` is written with, or `None` for any.
fn alphabet(kind: ColumnType) -> Option<&'static str> {
    match kind {
        ColumnType::Int => Some("-0123456789"),
        ColumnType::Float => Some("-.0123456789einf"),
        ColumnType::Date => Some("-0123456789"),
        ColumnType::Timestamp { .. } => Some("-.:0123456789tz"),
        ColumnType::Bool => Some("truefals"),
        ColumnType::Text => None,
    }
}

/// The values of every column of every table of `store` that `matcher` matches (numbers,
/// dates and timestamps as a filter writes them: `12.5`, `2026-01-05`), the first `limit`
/// given and all counted. A child table's key columns and a parent's count columns are not
/// searched: they hold the importer's numbers, not the export's.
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
        // A column of numbers can only hold a substring of its own characters.
        let searched: Vec<(usize, &super::Column)> = all
            .iter()
            .enumerate()
            .filter(|(_, c)| c.role.is_none())
            .filter(|(_, c)| match alphabet(c.kind) {
                Some(chars) if !matcher.folded().is_empty() => {
                    matcher.folded().iter().any(|f| f.chars().all(|ch| chars.contains(ch)))
                }
                _ => true,
            })
            .collect();
        let mut in_table = 0u64;
        let mut start = 0u64;
        for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
            scan.check(table)?;
            let mut chunk_hits: Vec<(usize, usize, Cell)> = Vec::new();
            for &(c, column) in &searched {
                let array = table.column_chunk(c, chunk, scan.cache)?;
                let mut mask = vec![true; rows as usize];
                if column.kind == ColumnType::Text {
                    texts(&array, &mut mask, |t| matcher.is_match(t));
                } else {
                    let mut text = String::new();
                    for (i, m) in mask.iter_mut().enumerate() {
                        let cell = Cell::at(&array, column.kind, i);
                        text.clear();
                        cell.write(&mut text);
                        *m = !cell.is_blank() && matcher.is_match(&text);
                    }
                }
                let room = limit.saturating_sub(found.hits.len());
                let shown = mask.iter().enumerate().filter(|(_, &m)| m).take(room);
                let shown: Vec<(usize, usize, Cell)> =
                    shown.map(|(i, _)| (i, c, Cell::at(&array, column.kind, i))).collect();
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
