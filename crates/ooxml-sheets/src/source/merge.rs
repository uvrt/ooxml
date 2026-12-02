//! Owns: source addresses written compactly ([`merge_sources`]), as xlsx-agent 0.1's
//! `dataset.merge_sources` wrote them: how a deck's or document's result names the cells a
//! workbook table's values came from.
//!
//! Must not: read a workbook: it rewrites addresses only.

use crate::address::{parse_address, Address, Column, RangeAddress, Row, Selection, SheetRef, Span, TableAddress};
use crate::Area;
use crate::Cell;
use std::collections::HashSet;

/// A sheet's column, by number.
type ColumnOf = (SheetRef, u32);

/// What an address names, as merging takes it.
enum Part {
    /// Cells of one column: its sheet, column and first and last rows.
    Cells(SheetRef, u32, u32, u32),
    /// Values of one table column by key: the column's address and the keys.
    Keyed(TableAddress, Vec<String>),
}

fn part(text: &str) -> Option<Part> {
    match parse_address(text).ok()? {
        Address::Range(range)
            if range.span() == Span::Cells && range.area().first.column == range.area().last.column =>
        {
            let area = range.area();
            Some(Part::Cells(
                range.sheet().clone(),
                area.first.column,
                area.first.row,
                area.last.row,
            ))
        }
        Address::Table(table) => {
            let selection = table.selection();
            let column @ Some(Column::Name(_)) = selection.column().cloned() else {
                return None;
            };
            let keys = match selection.row()? {
                Row::Key(key) => vec![key.clone()],
                Row::Keys(keys) => keys.clone(),
                _ => return None,
            };
            let whole = TableAddress::new(table.base().clone(), Selection::new(None, column).ok()?).ok()?;
            Some(Part::Keyed(whole, keys))
        }
        _ => None,
    }
}

/// `column` (a table's column) as the values of `keys`: one key, or a key set.
fn by_keys(column: &TableAddress, keys: Vec<String>) -> String {
    let named = column.selection().column().cloned();
    let row = if keys.len() == 1 {
        keys.into_iter().next().map(Row::Key)
    } else {
        Some(Row::Keys(keys))
    };
    Selection::new(row, named)
        .ok()
        .and_then(|s| TableAddress::new(column.base().clone(), s).ok())
        .map_or_else(|| column.to_string(), |a| a.to_string())
}

/// Source addresses written compactly, each once: a column's cells as ranges, a run of rows
/// one range (`Sales!C2`, `Sales!C3` -> `Sales!C2:C3`), and the keys of one table's column
/// as one key set (`t:Sales/S-01/Amount`, `t:Sales/S-02/Amount` ->
/// `t:Sales/{S-01,S-02}/Amount`), each in the order first met; any other address as it is.
#[must_use]
pub fn merge_sources(sources: Vec<String>) -> Vec<String> {
    let mut spans: Vec<(ColumnOf, Vec<(u32, u32)>)> = Vec::new();
    let mut keyed: Vec<(TableAddress, Vec<String>)> = Vec::new();
    let mut other: Vec<String> = Vec::new();
    let mut seen_other: HashSet<String> = HashSet::new();
    for text in sources {
        match part(&text) {
            Some(Part::Cells(sheet, column, first, last)) => {
                let key = (sheet, column);
                match spans.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, pairs)) => pairs.push((first, last)),
                    None => spans.push((key, vec![(first, last)])),
                }
            }
            Some(Part::Keyed(column, keys)) => {
                let at = keyed.iter().position(|(c, _)| *c == column).unwrap_or_else(|| {
                    keyed.push((column, Vec::new()));
                    keyed.len() - 1
                });
                if let Some((_, group)) = keyed.get_mut(at) {
                    for key in keys {
                        if !group.contains(&key) {
                            group.push(key);
                        }
                    }
                }
            }
            None => {
                if seen_other.insert(text.clone()) {
                    other.push(text);
                }
            }
        }
    }
    let mut out = Vec::new();
    for ((sheet, column), mut pairs) in spans {
        pairs.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::new();
        for (first, last) in pairs {
            match merged.last_mut() {
                Some(run) if first <= run.1 + 1 => run.1 = run.1.max(last),
                _ => merged.push((first, last)),
            }
        }
        for (a, b) in merged {
            let area = Area {
                first: Cell { row: a, column },
                last: Cell { row: b, column },
            };
            if let Ok(range) = RangeAddress::new(sheet.clone(), area, Span::Cells) {
                out.push(range.to_string());
            }
        }
    }
    out.extend(keyed.into_iter().map(|(column, keys)| by_keys(&column, keys)));
    out.extend(other);
    out
}
