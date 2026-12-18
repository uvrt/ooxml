//! Owns: which positions of a protected sheet being written are locked, as xlsx-agent 0.1.43's
//! `edit/protection.py` reads them (`Locks`): a position's format ([`SheetEdit::style`],
//! inherited) locks it unless that format's `protection` says `locked="0"`
//! ([`Locked::of`]); and the sheet's unlocked cells as ranges a refusal lists
//! ([`SheetEdit::unlocked`]: whole columns, then whole rows, then blocks of unlocked cells).
//!
//! Measured (Excel for Mac 16.106, 2026-12-06, `excel/observations/protection-excel.json`):
//! a value went into a cell unlocked by its own format, its row's or its column's, and not
//! into one whose format says nothing (its cell style unlocked or not) or `locked="1"`.
//!
//! Must not: change the sheet or its protection.

use super::super::nodes::places;
use super::SheetEdit;
use crate::address::{column_letters, format_cell, format_range, Span};
use crate::items::is;
use crate::{Area, Cell, SheetsError};
use ooxml_xml::Element;
use std::collections::BTreeMap;

/// Whether each cell format (`cellXfs`, by index) locks its cells; past the end, locked.
#[derive(Debug, Clone, Default)]
pub struct Locked(Vec<bool>);

impl Locked {
    /// The formats of `xfs` (`cellXfs`' `xf`s, in order): each locked unless its
    /// `protection` says `locked` false (`0` or `false`).
    pub(crate) fn of<'a>(xfs: impl Iterator<Item = &'a Element>) -> Locked {
        Locked(
            xfs.map(|xf| {
                places(xf, "protection")
                    .next()
                    .and_then(|(_, p)| p.attribute(None, "locked"))
                    .is_none_or(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true"))
            })
            .collect(),
        )
    }

    /// Whether format `style` locks its cells.
    #[must_use]
    pub fn style(&self, style: u32) -> bool {
        self.0.get(style as usize).copied().unwrap_or(true)
    }
}

fn digits(value: Option<&str>) -> Option<u32> {
    value
        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|v| v.parse().ok())
}

fn on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true"))
}

impl SheetEdit {
    /// The sheet's unlocked cells (0.1's `Locks.unlocked`), each as `label`'s range: whole
    /// columns a format unlocks, whole rows one does (`customFormat`), then blocks of
    /// unlocked cells of the other rows, at most `limit`, and whether there are more.
    ///
    /// # Errors
    /// As [`SheetEdit::flush`]: every row is scanned, the staged ones put in first.
    pub(crate) fn unlocked(
        &mut self,
        locked: &Locked,
        label: &str,
        limit: usize,
    ) -> Result<(Vec<String>, bool), SheetsError> {
        self.materialize(crate::store::rows::TreeReason::Unlocked)?;
        self.flush()?;
        let (mut found, open_columns) = self.unlocked_columns(locked, label);
        // runs of unlocked cells by row; runs alike in rows one below the other merged
        let mut open: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
        let mut areas: Vec<(u32, u32, u32, u32)> = Vec::new();
        for (_, row) in places(self.sheet_data(), "row") {
            let Some(r) = digits(row.attribute(None, "r")) else {
                continue;
            };
            if on(row.attribute(None, "customFormat")) {
                if let Some(style) = digits(row.attribute(None, "s")) {
                    if !locked.style(style) {
                        found.push(format!("{label}!{r}:{r}"));
                        continue;
                    }
                }
            }
            let runs = unlocked_runs(row, locked, &open_columns);
            let ended: Vec<(u32, u32)> = open
                .iter()
                .filter(|(run, (_, last))| !runs.contains(run) || *last + 1 != r)
                .map(|(run, _)| *run)
                .collect();
            for run in ended {
                if let Some((first, last)) = open.remove(&run) {
                    areas.push((first, run.0, last, run.1));
                }
            }
            for run in runs {
                open.entry(run).and_modify(|(_, last)| *last = r).or_insert((r, r));
            }
            if found.len() + areas.len() > limit {
                break;
            }
        }
        areas.extend(open.into_iter().map(|(run, (first, last))| (first, run.0, last, run.1)));
        areas.sort_unstable();
        for (top, left, bottom, right) in areas {
            found.push(if (top, left) == (bottom, right) {
                format_cell(label, top, left)
            } else {
                let area = Area {
                    first: Cell { row: top, column: left },
                    last: Cell {
                        row: bottom,
                        column: right,
                    },
                };
                format_range(label, Some(area), Span::Cells)
            });
        }
        let more = found.len() > limit;
        found.truncate(limit);
        Ok((found, more))
    }

    /// The column ranges a format unlocks (`cols`), as `label`'s ranges and as numbers.
    fn unlocked_columns(&self, locked: &Locked, label: &str) -> (Vec<String>, Vec<(u32, u32)>) {
        let mut found = Vec::new();
        let mut open = Vec::new();
        for col in self
            .root
            .child_elements()
            .filter(|c| is(c, "cols"))
            .flat_map(|cols| cols.child_elements().filter(|c| is(c, "col")))
        {
            let at = |name| digits(col.attribute(None, name));
            if let (Some(low), Some(high), Some(style)) = (at("min"), at("max"), at("style")) {
                if !locked.style(style) {
                    open.push((low, high));
                    let letters = |n| column_letters(n).unwrap_or_default();
                    found.push(format!("{label}!{}:{}", letters(low), letters(high)));
                }
            }
        }
        (found, open)
    }
}

/// The runs (first and last column) of `row`'s cells unlocked by their own format, outside
/// the columns `open_columns` unlocks already.
fn unlocked_runs(row: &Element, locked: &Locked, open_columns: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut column = 0u32;
    for (_, node) in places(row, "c") {
        column = match node.attribute(None, "r").filter(|v| !v.is_empty()) {
            None => column.saturating_add(1),
            Some(given) => match Cell::parse(given) {
                Ok(cell) => cell.column,
                Err(_) => continue,
            },
        };
        let style = digits(node.attribute(None, "s")).unwrap_or(0);
        if open_columns.iter().any(|(low, high)| (*low..=*high).contains(&column)) || locked.style(style) {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.1 + 1 == column => last.1 = column,
            _ => runs.push((column, column)),
        }
    }
    runs
}
