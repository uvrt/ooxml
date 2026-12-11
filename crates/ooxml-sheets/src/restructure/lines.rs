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
//! A move ([`Move`]: Excel's Cut, then Insert Cut Cells, of whole lines) renumbers lines as a
//! permutation; a run wholly inside the moved block goes with it, and any other run is what
//! Excel's three steps make of it: as many lines inserted before the destination, the cut
//! lines pasted there (an end of the run on a cut line going with it, where the run stays the
//! right way round), and the cut lines deleted (measured: structure-excel.json, the move_*
//! and plan_move_* cases).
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

/// A block of lines moved to before another line (Excel's Cut, then Insert Cut Cells).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    /// The block's first line.
    pub first: u32,
    /// The block's last line.
    pub last: u32,
    /// The line the block goes before (as numbered before the move); one past the grid's
    /// last line for the end.
    pub before: u32,
}

impl Move {
    fn len(self) -> u32 {
        self.last - self.first + 1
    }

    /// Where the block's first line lands.
    fn landing(self) -> u32 {
        if self.before > self.last {
            self.before - self.len()
        } else {
            self.before
        }
    }

    /// Whether lines go anywhere (the block goes before itself or the line after it: no).
    #[must_use]
    pub fn moves(self) -> bool {
        self.before < self.first || self.before > self.last + 1
    }
}

/// Lines inserted before `blocks[0].0` (one block, its length the count), deleted (one or
/// more blocks, each both ends included, in order and apart), or a block moved
/// (`moved`; `blocks` empty then).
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
    /// The block moved, for a move.
    pub moved: Option<Move>,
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
            moved: None,
        }
    }

    /// Lines `first..=last` along `axis` moved to before line `before`.
    #[must_use]
    pub fn moving(axis: Line, first: u32, last: u32, before: u32) -> Lines {
        Lines {
            axis,
            insert: false,
            blocks: Vec::new(),
            bodies: Vec::new(),
            moved: Some(Move { first, last, before }),
        }
    }

    /// A move's two steps as Excel's references follow them: as many lines inserted before
    /// the destination (the tables' bodies kept), then the moved block, where the insert left
    /// it, deleted.
    #[must_use]
    pub fn steps(&self) -> Option<(Lines, Lines)> {
        let m = self.moved?;
        let n = m.len();
        let mut insert = Lines::new(self.axis, true, vec![(m.before, m.before + n - 1)]);
        insert.bodies.clone_from(&self.bodies);
        let shift = if m.first >= m.before { n } else { 0 };
        let delete = Lines::new(self.axis, false, vec![(m.first + shift, m.last + shift)]);
        Some((insert, delete))
    }

    /// The paste of a move's second step on a run's ends, numbered after its insert: an end
    /// on a cut line goes with it into the inserted lines where that widens the run
    /// (measured: `C2:E2` with column C moved before A is `A2:E2`; `C2:E2` with C moved
    /// before E stays `C2:E2`, `B2:D4` with rows 3:4 moved before 2 is `B4:D4`, and
    /// `A1:F20` with row 20 moved before 12 stays `A1:F20`).
    fn pasted(&self, a: u32, b: u32) -> (u32, u32) {
        let Some(m) = self.moved else { return (a, b) };
        let shift = if m.first >= m.before { m.len() } else { 0 };
        let (cut_first, cut_last) = (m.first + shift, m.last + shift);
        let paste = |n: u32| {
            if (cut_first..=cut_last).contains(&n) {
                m.before + (n - cut_first)
            } else {
                n
            }
        };
        let (x, y) = (paste(a), paste(b));
        (x.min(a), y.max(b))
    }

    /// Whether the run `a..=b` lies wholly inside a moved block (it goes with it).
    #[must_use]
    pub fn carried(&self, a: u32, b: u32) -> bool {
        self.moved.is_some_and(|m| m.first <= a && b <= m.last)
    }

    /// For a move: the run `a..=b`'s lines where the move puts them, one run for each part
    /// that stays together (the permutation is straight between the block's ends and the
    /// destination), in the run's order; `None` for an insert or delete.
    #[must_use]
    pub fn parts(&self, a: u32, b: u32) -> Option<Vec<(u32, u32)>> {
        let m = self.moved?;
        let mut cuts: Vec<u32> = [m.first, m.last + 1, m.before]
            .into_iter()
            .filter(|n| *n > a && *n <= b)
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut out = Vec::new();
        let mut start = a;
        for end in cuts.into_iter().map(|c| c - 1).chain([b]) {
            if let (Some(x), Some(y)) = (self.line(start), self.line(end)) {
                out.push((x, y));
            }
            start = end + 1;
        }
        Some(out)
    }

    /// The line that becomes line `n` (a move's permutation undone; `n` itself otherwise).
    #[must_use]
    pub fn origin(&self, n: u32) -> u32 {
        let Some(m) = self.moved else { return n };
        let land = m.landing();
        if (land..land + m.len()).contains(&n) {
            return m.first + (n - land);
        }
        if m.before > m.last && n >= m.first && n < land {
            return n + m.len();
        }
        if m.before < m.first && n > m.before + m.len() - 1 && n <= m.last {
            return n - m.len();
        }
        n
    }

    /// The run `a..=b`'s new ends for a range across `cross` (its extent on the other axis,
    /// `None` for whole lines): [`Lines::span`], a table's data body growing.
    #[must_use]
    pub fn span_across(&self, a: u32, b: u32, cross: Option<(u32, u32)>) -> Option<(u32, u32)> {
        if self.moved.is_some() {
            if a == 1 && b == self.axis.limit() {
                return Some((a, b));
            }
            if self.carried(a, b) {
                return Some((self.line(a)?, self.line(b)?));
            }
            let (insert, delete) = self.steps()?;
            let (a, b) = insert.span_across(a, b, cross)?;
            let (a, b) = self.pasted(a, b);
            return delete.span(a, b);
        }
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
        if let Some(m) = self.moved {
            let len = m.len();
            return Some(if (m.first..=m.last).contains(&n) {
                m.landing() + (n - m.first)
            } else if m.before > m.last && n > m.last && n < m.before {
                n - len
            } else if m.before < m.first && n >= m.before && n < m.first {
                n + len
            } else {
                n
            });
        }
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
        if self.moved.is_some() {
            return self.span_across(a, b, None);
        }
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

    #[test]
    fn a_move_permutes_lines_and_follows_insert_then_delete_for_runs() {
        // move_row_2_before_6 (structure-excel.json)
        let down = Lines::moving(Line::Row, 2, 2, 6);
        assert_eq!(
            (2..=6).map(|n| down.line(n)).collect::<Vec<_>>(),
            [5, 2, 3, 4, 6].map(Some)
        );
        assert!((1..=8).all(|n| down.line(down.origin(n)) == Some(n)));
        assert_eq!(down.body("B2").as_deref(), Some("B5"));
        assert_eq!(down.body("B2:D4").as_deref(), Some("B2:D3"));
        assert_eq!(down.body("2:4").as_deref(), Some("2:3"));
        assert_eq!(down.body("2:2").as_deref(), Some("5:5"));
        assert_eq!(down.body("B2:B1048576").as_deref(), Some("B2:B1048576"));
        // move_rows_3_4_before_2
        let up = Lines::moving(Line::Row, 3, 4, 2);
        assert_eq!(
            (1..=5).map(|n| up.line(n)).collect::<Vec<_>>(),
            [1, 4, 2, 3, 5].map(Some)
        );
        assert!((1..=8).all(|n| up.line(up.origin(n)) == Some(n)));
        assert_eq!(up.body("B2:D4").as_deref(), Some("B4:D4"));
        assert_eq!(up.body("C2:C4").as_deref(), Some("C4:C4"));
        assert_eq!(up.body("B2:B1048576").as_deref(), Some("B4:B1048576"));
        assert_eq!(up.parts(2, 4), Some(vec![(4, 4), (2, 3)]));
        assert_eq!(down.parts(2, 4), Some(vec![(5, 5), (2, 3)]));
        // move_column_E_before_B, move_column_A_before_G
        let left = Lines::moving(Line::Column, 5, 5, 2);
        assert_eq!(left.body("$A$1:$F$20").as_deref(), Some("$A$1:$F$20"));
        assert_eq!(left.body("E1:E20").as_deref(), Some("B1:B20"));
        let right = Lines::moving(Line::Column, 1, 1, 7);
        assert_eq!(right.body("A1:F1").as_deref(), Some("A1:E1"));
        assert_eq!(right.body("A7:A9").as_deref(), Some("F7:F9"));
        // move_row_12_before_11: a table's data body keeps its rows
        let mut swap = Lines::moving(Line::Row, 12, 12, 11);
        swap.bodies
            .push(Area::parse("B11:D14").unwrap_or_else(|_| unreachable!()));
        assert_eq!(swap.body("B11:B14").as_deref(), Some("B11:B14"));
        assert!(!Move {
            first: 3,
            last: 4,
            before: 5
        }
        .moves());
        assert!(!Move {
            first: 3,
            last: 4,
            before: 3
        }
        .moves());
    }
}
