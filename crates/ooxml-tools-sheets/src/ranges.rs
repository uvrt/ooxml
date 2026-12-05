//! Owns: cells listed as few ranges, as xlsx-agent 0.1.43's edit report lists them
//! (`edit.report.compress` and `capped`): each sheet's cells swept into rectangles
//! ([`compress`]), at most [`MAX_RANGES`] ranges over every sheet, the rest counted
//! ([`capped`]).
//!
//! Must not: give a cell's content.

use ooxml_sheets::column_letters;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most ranges a list of cells gives, over every sheet; the rest are counted.
pub(crate) const MAX_RANGES: usize = 50;

/// Cells (row, column) as few ranges as a simple sweep finds: each row's runs of adjacent
/// columns, then runs of equal column spans in adjacent rows merged into one rectangle. In
/// row order, then column order: `["A1:C3", "E5"]`.
pub(crate) fn compress(cells: &BTreeSet<(u32, u32)>) -> Vec<String> {
    // Each row's runs of adjacent columns, rows in order.
    let mut runs: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for &(row, column) in cells {
        let out = runs.entry(row).or_default();
        match out.last_mut() {
            Some(last) if column == last.1 + 1 => last.1 = column,
            _ => out.push((column, column)),
        }
    }
    // Rectangles (first row, last row, first column, last column), grown downwards; the open
    // ones in the order they were opened, as 0.1's dict keeps them.
    let mut open: Vec<((u32, u32), [u32; 2])> = Vec::new();
    let mut done: Vec<(u32, u32, u32, u32)> = Vec::new();
    for (&row, spans) in &runs {
        let mut fresh: Vec<(u32, u32)> = spans.clone();
        open.retain_mut(|(span, rect)| {
            if let Some(at) = fresh.iter().position(|s| s == span).filter(|_| rect[1] + 1 == row) {
                rect[1] = row;
                fresh.remove(at);
                true
            } else {
                done.push((rect[0], rect[1], span.0, span.1));
                false
            }
        });
        open.extend(fresh.into_iter().map(|span| (span, [row, row])));
    }
    done.extend(open.into_iter().map(|(span, rect)| (rect[0], rect[1], span.0, span.1)));
    done.sort_unstable();
    done.into_iter()
        .map(|(first, last, left, right)| {
            if (first, left) == (last, right) {
                cell(first, left)
            } else {
                format!("{}:{}", cell(first, left), cell(last, right))
            }
        })
        .collect()
}

fn cell(row: u32, column: u32) -> String {
    format!("{}{row}", column_letters(column).unwrap_or_default())
}

/// Each sheet's cells compressed ([`compress`]), at most [`MAX_RANGES`] ranges over every
/// sheet, sheets in the order given: the ranges kept by sheet, how many were cut, and how
/// many cells there were.
pub(crate) fn capped(cells: &[(String, BTreeSet<(u32, u32)>)]) -> (Vec<(String, Vec<String>)>, usize, usize) {
    let mut out = Vec::new();
    let (mut room, mut cut, mut count) = (MAX_RANGES, 0, 0);
    for (sheet, positions) in cells {
        count += positions.len();
        let ranges = compress(positions);
        if room == 0 {
            cut += ranges.len();
            continue;
        }
        let kept: Vec<String> = ranges.iter().take(room).cloned().collect();
        cut += ranges.len() - kept.len();
        room -= kept.len();
        out.push((sheet.clone(), kept));
    }
    (out, cut, count)
}

/// Cells grouped by sheet, sheets in the order first met.
pub(crate) fn by_sheet<'s>(
    cells: impl IntoIterator<Item = (&'s str, u32, u32)>,
) -> Vec<(String, BTreeSet<(u32, u32)>)> {
    let mut out: Vec<(String, BTreeSet<(u32, u32)>)> = Vec::new();
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (sheet, row, column) in cells {
        let index = *at.entry(sheet).or_insert_with(|| {
            out.push((sheet.to_owned(), BTreeSet::new()));
            out.len() - 1
        });
        if let Some((_, set)) = out.get_mut(index) {
            set.insert((row, column));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_become_rectangles_in_row_then_column_order() {
        let cells: BTreeSet<(u32, u32)> = [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3), (5, 5), (3, 1)].into();
        assert_eq!(compress(&cells), vec!["A1:C2", "A3", "E5"]);
        let ragged: BTreeSet<(u32, u32)> = [(1, 1), (2, 1), (2, 2), (4, 1)].into();
        assert_eq!(compress(&ragged), vec!["A1", "A2:B2", "A4"]);
    }

    #[test]
    fn capped_keeps_fifty_ranges_over_every_sheet() {
        let many: BTreeSet<(u32, u32)> = (1..=60).map(|r| (r * 2, 1)).collect();
        let (out, cut, count) = capped(&[("A".into(), many), ("B".into(), [(1, 1)].into())]);
        assert_eq!((out.len(), cut, count), (1, 11, 61));
        assert_eq!(out.first().map(|(_, r)| r.len()), Some(MAX_RANGES));
    }
}
