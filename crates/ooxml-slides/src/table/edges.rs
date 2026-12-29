//! Owns: which cell's line PowerPoint draws on each edge of a table's grid ([`Lines`]).
//!
//! An edge between two cells is stated twice: by the cell before it (its bottom or right line)
//! and by the cell behind it (its top or left line). PowerPoint draws what the cell BEFORE says,
//! its style's line where it says nothing, never what the cell behind says. One exception: where
//! the cell before is merged along the edge, from its second column (row) on a cell behind it
//! that starts later than it does is the one asked, for as far as that one goes.
//!
//! A cell that a merge covers is never asked. (Measured on screen in PowerPoint 16.106 for Mac:
//! `powerpoint/observations/table-lines.json`, decision table-lines-2026-12-29.)
//!
//! Must not: resolve a style or a colour (the layout's), or write a line ([`super::format`]).

use super::format::Side;
use super::{Merged, Region};

/// The edges between rows (they run across), or those between columns (they run down).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Between rows: a bottom line and the top line behind it.
    Rows,
    /// Between columns: a right line and the left line behind it.
    Columns,
}

impl Axis {
    /// The side of a cell that is before an edge.
    #[must_use]
    pub fn far(self) -> Side {
        match self {
            Axis::Rows => Side::Bottom,
            Axis::Columns => Side::Right,
        }
    }

    /// The side of a cell that is behind an edge.
    #[must_use]
    pub fn near(self) -> Side {
        match self {
            Axis::Rows => Side::Top,
            Axis::Columns => Side::Left,
        }
    }

    /// The other axis.
    #[must_use]
    pub fn other(self) -> Axis {
        match self {
            Axis::Rows => Axis::Columns,
            Axis::Columns => Axis::Rows,
        }
    }

    /// The cell `(row, column)` that is the `main`th along the axis and the `cross`th across it.
    #[must_use]
    pub fn cell(self, main: usize, cross: usize) -> (usize, usize) {
        match self {
            Axis::Rows => (main, cross),
            Axis::Columns => (cross, main),
        }
    }

    /// `region`'s first and last places along the axis.
    fn along(self, region: Region) -> (usize, usize) {
        match self {
            Axis::Rows => (region.top, region.bottom),
            Axis::Columns => (region.left, region.right),
        }
    }
}

/// One cell's length of a grid line: line `line` (0 the table's first edge, as many as there are
/// rows its last) beside the column `at`; between columns, beside the row `at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// Between rows or between columns.
    pub axis: Axis,
    /// The grid line, from 0.
    pub line: usize,
    /// The column (row) it lies beside.
    pub at: usize,
}

/// A side of a cell, where a line is stated.
pub type Place = ((usize, usize), Side);

/// A table's grid and merges: who states the line of each segment.
#[derive(Debug, Clone)]
pub struct Lines {
    rows: usize,
    columns: usize,
    merged: Merged,
}

impl Lines {
    /// Of a grid of `rows` and `columns` with the merges `merged`.
    #[must_use]
    pub fn new(rows: usize, columns: usize, merged: Merged) -> Lines {
        Lines { rows, columns, merged }
    }

    /// How many rows (columns) there are along `axis`.
    #[must_use]
    pub fn count(&self, axis: Axis) -> usize {
        match axis {
            Axis::Rows => self.rows,
            Axis::Columns => self.columns,
        }
    }

    /// The merge that covers `cell`, or the cell alone, inside the grid.
    #[must_use]
    pub fn region(&self, (row, column): (usize, usize)) -> Region {
        let found = self.merged.at(row, column);
        Region {
            bottom: found.bottom.min(self.rows.saturating_sub(1)),
            right: found.right.min(self.columns.saturating_sub(1)),
            ..found
        }
    }

    /// The segments of `region`'s edge `side`.
    #[must_use]
    pub fn edge(&self, region: Region, side: Side) -> Vec<Segment> {
        let axis = side.axis();
        let (first, last) = axis.along(region);
        let line = if side == axis.far() { last + 1 } else { first };
        let (from, to) = axis.other().along(region);
        (from..=to).map(|at| Segment { axis, line, at }).collect()
    }

    /// The regions before and behind `segment`: none past the table's edge.
    fn beside(&self, Segment { axis, line, at }: Segment) -> (Option<Region>, Option<Region>) {
        let before = line.checked_sub(1).map(|main| self.region(axis.cell(main, at)));
        let behind = (line < self.count(axis)).then(|| self.region(axis.cell(line, at)));
        (before, behind)
    }

    /// The first cells of the regions before and behind `segment`, with the side they have there.
    pub fn neighbours(&self, segment: Segment) -> impl Iterator<Item = Place> {
        let (before, behind) = self.beside(segment);
        [(before, segment.axis.far()), (behind, segment.axis.near())]
            .into_iter()
            .filter_map(|(region, side)| region.map(|r| ((r.top, r.left), side)))
    }

    /// Where the line of `segment` is stated: the place PowerPoint asks, then the one it does
    /// not ask but writes too. A line stated on all of them is drawn whichever is asked. None
    /// inside a merge.
    #[must_use]
    pub fn stated_by(&self, segment: Segment) -> Vec<Place> {
        let (before, behind) = self.beside(segment);
        if before == behind {
            return Vec::new();
        }
        let start = |region| segment.axis.other().along(region).0;
        // of the two the one that starts last is asked, of two that start together the one before
        let speaks = behind.is_none_or(|behind| before.is_some_and(|before| start(before) >= start(behind)));
        self.neighbours(segment)
            .filter(|(_, side)| speaks || *side == segment.axis.near())
            .collect()
    }

    /// The place whose line PowerPoint draws on `segment`; none inside a merge.
    #[must_use]
    pub fn decides(&self, segment: Segment) -> Option<Place> {
        self.stated_by(segment).first().copied()
    }
}
