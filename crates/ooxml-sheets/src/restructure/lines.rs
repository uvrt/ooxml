//! Owns: where a sheet's rows or columns go when some are inserted or deleted ([`Lines`]):
//! a line's new number, or none when it is deleted or pushed off the grid; a run of lines
//! (a range's two ends along the axis) grown, moved, cut at the grid's edge or shrunk as
//! Excel adjusts it; and a reference's body (`B2`, `$B$2:D4`, `B:D`, `2:4`) rewritten
//! through it ([`Lines::body`]).
//!
//! Measured (crates/ooxml-oracle/excel/observations/structure-excel.json): a range grows
//! when lines go in after its first line and up to its last, moves when they go in at or
//! before its first line; it shrinks to what survives a delete and is gone when nothing
//! does; an end pushed past the grid stays at the grid's edge, a cell pushed past it is
//! gone; whole columns do not change when rows do, nor whole rows when columns do.
//!
//! Must not: read a part.

use crate::address::names::column_number;
use crate::address::{column_letters, Area, MAX_COLUMN, MAX_ROW};

/// The axis lines run along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// Rows.
    Row,
    /// Columns.
    Column,
}

impl Line {
    /// The last line the grid has.
    #[must_use]
    pub fn limit(self) -> u32 {
        match self {
            Line::Row => MAX_ROW,
            Line::Column => MAX_COLUMN,
        }
    }
}

/// Lines inserted before `blocks[0].0` (one block, its length the count), or deleted (one
/// or more blocks, each both ends included, in order and apart).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    /// Rows or columns.
    pub axis: Line,
    /// Inserted (true) or deleted.
    pub insert: bool,
    /// The lines, as runs of `(first, last)`.
    pub blocks: Vec<(u32, u32)>,
    /// The tables' data bodies (rows inserted only): a range that is exactly one's rows, in
    /// its columns, grows when rows go in at its first row.
    pub bodies: Vec<Area>,
}

impl Lines {
    /// Lines inserted (`insert`) before `first`, or deleted, along `axis`: `blocks` as given.
    #[must_use]
    pub fn new(axis: Line, insert: bool, blocks: Vec<(u32, u32)>) -> Lines {
        Lines {
            axis,
            insert,
            blocks,
            bodies: Vec::new(),
        }
    }

    /// The run `a..=b`'s new ends for a range across `cross` (its extent on the other axis,
    /// `None` for whole lines): [`Lines::span`], a table's data body growing.
    #[must_use]
    pub fn span_across(&self, a: u32, b: u32, cross: Option<(u32, u32)>) -> Option<(u32, u32)> {
        if let (true, Line::Row, Some((c, d))) = (self.insert, self.axis, cross) {
            let at = self.first();
            let body = self
                .bodies
                .iter()
                .any(|t| t.first.row == a && t.last.row == b && a == at && t.first.column <= c && d <= t.last.column);
            if body {
                return Some((a, (b + self.count()).min(self.axis.limit())));
            }
        }
        self.span(a, b)
    }

    /// The first line inserted or deleted.
    #[must_use]
    pub fn first(&self) -> u32 {
        self.blocks.first().map_or(1, |b| b.0)
    }

    /// How many lines go in or out.
    #[must_use]
    pub fn count(&self) -> u32 {
        self.blocks.iter().map(|(a, b)| b - a + 1).sum()
    }

    /// Line `n`'s new number; `None` when it is deleted or pushed off the grid.
    #[must_use]
    pub fn line(&self, n: u32) -> Option<u32> {
        if self.insert {
            let first = self.first();
            if n < first {
                return Some(n);
            }
            let moved = n + self.count();
            return (moved <= self.axis.limit()).then_some(moved);
        }
        let mut below = 0;
        for &(a, b) in &self.blocks {
            if (a..=b).contains(&n) {
                return None;
            }
            if b < n {
                below += b - a + 1;
            }
        }
        Some(n - below)
    }

    /// Whether line `n` is deleted.
    #[must_use]
    pub fn deleted(&self, n: u32) -> bool {
        !self.insert && self.blocks.iter().any(|&(a, b)| (a..=b).contains(&n))
    }

    /// The run `a..=b`'s new ends; `None` when every line of it is deleted or it is pushed
    /// off the grid whole. A run to the grid's last line keeps that end (measured: Excel's
    /// `B2:B1048576` stays so after a delete), and one over the whole axis stays as it is
    /// (`A2:XFD2`, row 2, after a column inserted at A).
    #[must_use]
    pub fn span(&self, a: u32, b: u32) -> Option<(u32, u32)> {
        let limit = self.axis.limit();
        if a == 1 && b == limit {
            return Some((a, b));
        }
        let (start, end) = self.moved(a, b)?;
        Some((start, if b == limit { limit } else { end }))
    }

    fn moved(&self, a: u32, b: u32) -> Option<(u32, u32)> {
        if self.insert {
            let first = self.first();
            let count = self.count();
            let limit = self.axis.limit();
            let start = if a >= first { a + count } else { a };
            let end = if b >= first { b + count } else { b };
            return (start <= limit).then(|| (start, end.min(limit)));
        }
        let start = (a..=b).find(|n| !self.deleted(*n))?;
        let end = (a..=b).rev().find(|n| !self.deleted(*n))?;
        Some((self.line(start)?, self.line(end)?))
    }

    /// The run `a..=b` the inserted lines widen: those inserted after its first line and up
    /// to its last line.
    #[must_use]
    pub fn inside(&self, a: u32, b: u32) -> bool {
        self.insert && self.first() > a && self.first() <= b
    }

    /// A reference's body after its sheet prefix (`B2`, `$B$2:D4`, `B:D`, `2:4`) moved;
    /// `None` when what it names is gone (it reads `#REF!`), the body itself when it is no
    /// reference this module reads.
    #[must_use]
    pub fn body(&self, body: &str) -> Option<String> {
        let parts: Vec<Part> = match body.split(':').map(Part::read).collect::<Option<Vec<_>>>() {
            Some(parts) if (1..=2).contains(&parts.len()) => parts,
            _ => return Some(body.to_owned()),
        };
        let (Some(&first), Some(&last)) = (parts.first(), parts.last()) else {
            return Some(body.to_owned());
        };
        let along = |p: Part| match self.axis {
            Line::Row => p.row,
            Line::Column => p.column,
        };
        let (Some(a), Some(b)) = (along(first), along(last)) else {
            return Some(body.to_owned());
        };
        let across = |p: Part| match self.axis {
            Line::Row => p.column,
            Line::Column => p.row,
        };
        let cross = match (across(first), across(last)) {
            (Some(c), Some(d)) => Some((c.min(d), c.max(d))),
            _ => None,
        };
        let (a2, b2) = if parts.len() == 1 {
            let n = self.line(a)?;
            (n, n)
        } else {
            self.span_across(a.min(b), a.max(b), cross)?
        };
        let (a2, b2) = if a <= b { (a2, b2) } else { (b2, a2) };
        let out: Vec<String> = parts
            .iter()
            .zip([a2, b2])
            .map(|(p, n)| p.with(self.axis, n).text())
            .collect();
        Some(out.join(":"))
    }
}

/// One side of a reference: a cell, a column or a row, its anchors kept.
#[derive(Debug, Clone, Copy)]
struct Part {
    column: Option<u32>,
    column_anchor: bool,
    row: Option<u32>,
    row_anchor: bool,
}

impl Part {
    fn read(text: &str) -> Option<Part> {
        let (column_anchor, rest) = anchor(text);
        let letters = rest.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (letters, rest) = rest.split_at(letters);
        let (row_anchor, digits) = anchor(rest);
        if letters.is_empty() {
            let row = digits.parse::<u32>().ok().filter(|r| (1..=MAX_ROW).contains(r))?;
            return Some(Part {
                column: None,
                column_anchor: false,
                row: Some(row),
                row_anchor: column_anchor,
            });
        }
        if letters.len() > 3 {
            return None;
        }
        let column = Some(column_number(letters)).filter(|c| (1..=MAX_COLUMN).contains(c))?;
        let row = if digits.is_empty() && !row_anchor {
            None
        } else {
            Some(digits.parse::<u32>().ok().filter(|r| (1..=MAX_ROW).contains(r))?)
        };
        Some(Part {
            column: Some(column),
            column_anchor,
            row,
            row_anchor,
        })
    }

    fn with(mut self, axis: Line, n: u32) -> Part {
        match axis {
            Line::Row => self.row = Some(n),
            Line::Column => self.column = Some(n),
        }
        self
    }

    fn text(self) -> String {
        let mut out = String::new();
        if let Some(column) = self.column {
            if self.column_anchor {
                out.push('$');
            }
            out.push_str(&column_letters(column).unwrap_or_default());
        }
        if let Some(row) = self.row {
            if self.row_anchor {
                out.push('$');
            }
            out.push_str(&row.to_string());
        }
        out
    }
}

fn anchor(text: &str) -> (bool, &str) {
    match text.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(insert: bool, blocks: &[(u32, u32)]) -> Lines {
        Lines::new(Line::Row, insert, blocks.to_vec())
    }

    #[test]
    fn an_insert_moves_and_grows() {
        let at3 = rows(true, &[(3, 3)]);
        assert_eq!(at3.body("B2:D4").as_deref(), Some("B2:D5"));
        assert_eq!(at3.body("$B$3").as_deref(), Some("$B$4"));
        assert_eq!(at3.body("B:D").as_deref(), Some("B:D"));
        assert_eq!(at3.body("2:4").as_deref(), Some("2:5"));
        assert_eq!(rows(true, &[(2, 2)]).body("B2:D4").as_deref(), Some("B3:D5"));
        assert_eq!(rows(true, &[(5, 5)]).body("B2:D4").as_deref(), Some("B2:D4"));
        assert_eq!(at3.body("B2:B1048576").as_deref(), Some("B2:B1048576"));
        assert_eq!(rows(true, &[(1, 1)]).body("B1048576"), None);
    }

    #[test]
    fn a_delete_shrinks_and_breaks() {
        let at3 = rows(false, &[(3, 3)]);
        assert_eq!(at3.body("B2:D4").as_deref(), Some("B2:D3"));
        assert_eq!(at3.body("B3"), None);
        assert_eq!(rows(false, &[(2, 4)]).body("B2:D4"), None);
        assert_eq!(rows(false, &[(1, 5)]).body("B6").as_deref(), Some("B1"));
        let mut body = rows(true, &[(11, 11)]);
        body.bodies
            .push(Area::parse("B11:D14").unwrap_or_else(|_| unreachable!()));
        assert_eq!(body.body("$C$11:$C$14").as_deref(), Some("$C$11:$C$15"));
        assert_eq!(body.body("B10:D14").as_deref(), Some("B10:D15"));
        assert_eq!(body.body("A11:A14").as_deref(), Some("A12:A15"));
        assert_eq!(
            rows(false, &[(3, 3), (12, 12)]).body("B10:B14").as_deref(),
            Some("B9:B12")
        );
        let column = Lines::new(Line::Column, false, vec![(2, 2)]);
        assert_eq!(
            column
                .body("Controls!C2:C3".split('!').nth(1).unwrap_or_default())
                .as_deref(),
            Some("B2:B3")
        );
        assert_eq!(column.body("2:4").as_deref(), Some("2:4"));
        assert_eq!(column.body("B:B"), None);
    }
}
