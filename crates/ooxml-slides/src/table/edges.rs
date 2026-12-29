//! Owns: which cell's line PowerPoint draws on each edge of a table's grid ([`Lines`]), what the
//! cells state of their own there ([`OwnLines`]), and the lines no edge shows ([`hidden_lines`]).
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
//! Must not: resolve a style or a colour (the layout's), or write a line ([`super::format`],
//! [`super::structure`]).

use super::format::Side;
use super::{cells, grid_columns, rows, Merged, Region};
use ooxml_drawingml::shape_props::line_fill;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;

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

    /// `table`'s.
    #[must_use]
    pub fn of(table: &Element) -> Lines {
        Lines::new(rows(table).count(), grid_columns(table).count(), Merged::of(table))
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

    /// Every segment of the grid, those between rows first.
    pub fn segments(&self) -> impl Iterator<Item = Segment> + '_ {
        [Axis::Rows, Axis::Columns].into_iter().flat_map(move |axis| {
            (0..=self.count(axis))
                .flat_map(move |line| (0..self.count(axis.other())).map(move |at| Segment { axis, line, at }))
        })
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

/// The lines a table's cells state of their own (`a:lnL`, `a:lnR`, `a:lnT`, `a:lnB`).
#[derive(Debug)]
pub struct OwnLines<'t> {
    lines: Lines,
    properties: Vec<Vec<Option<&'t Element>>>,
}

impl<'t> OwnLines<'t> {
    /// `table`'s.
    #[must_use]
    pub fn of(table: &'t Element) -> OwnLines<'t> {
        let properties = rows(table)
            .map(|row| cells(row).map(|tc| child(tc, "tcPr")).collect())
            .collect();
        OwnLines {
            lines: Lines::of(table),
            properties,
        }
    }

    /// The table's grid.
    #[must_use]
    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// Whether any cell states a line.
    #[must_use]
    pub fn any(&self) -> bool {
        let states = |p: &&Element| {
            p.child_elements()
                .any(|c| Side::ALL.iter().any(|s| s.tag() == local(c)))
        };
        self.properties.iter().flatten().flatten().any(states)
    }

    /// The line stated at `place`, a line of no fill among them.
    #[must_use]
    pub fn at(&self, ((row, column), side): Place) -> Option<&'t Element> {
        let properties = self.properties.get(row)?.get(column).copied().flatten()?;
        child(properties, side.tag())
    }

    /// What PowerPoint is told to draw on `segment`: the line stated where it asks; none where
    /// that cell leaves it to the style.
    #[must_use]
    pub fn told(&self, segment: Segment) -> Option<&'t Element> {
        self.at(self.lines.decides(segment)?)
    }
}

/// Whether `line` draws anything: it states a fill that is not none, and a width that is not 0.
#[must_use]
pub fn draws(line: &Element) -> bool {
    line_fill(line).is_some_and(|fill| local(fill) != "noFill") && attr(line, "w") != Some("0")
}

/// Whether two lines look alike: width and fill.
fn alike(a: &Element, b: &Element) -> bool {
    let look = |line: &Element| (attr(line, "w").map(str::to_owned), line_fill(line).map(|f| f.write()));
    look(a) == look(b)
}

/// Why a line a cell states is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unseen {
    /// A merge covers the cell: its first cell is asked.
    Covered,
    /// The cell is behind the edge: the cell before it is asked.
    Behind,
}

/// A line a cell states that no edge shows.
#[derive(Debug, Clone, PartialEq)]
pub struct HiddenLine {
    /// The cell that states it.
    pub cell: (usize, usize),
    /// The side it is stated on.
    pub side: Side,
    /// Why it is not drawn.
    pub why: Unseen,
    /// The line.
    pub line: Element,
}

/// The lines `table`'s cells state on an edge that is drawn otherwise, where the difference
/// shows; once for each side of a merged cell. A line that the edge has anyway is missed by
/// nobody and is not listed, nor is one inside a merge.
#[must_use]
pub fn hidden_lines(table: &Element) -> Vec<HiddenLine> {
    let own = OwnLines::of(table);
    let lines = own.lines();
    let mut out: Vec<HiddenLine> = Vec::new();
    for segment in lines.segments() {
        let Segment { axis, line, at } = segment;
        let Some(asked) = lines.decides(segment) else { continue };
        let before = line.checked_sub(1).map(|main| (axis.cell(main, at), axis.far()));
        let behind = (line < lines.count(axis)).then(|| (axis.cell(line, at), axis.near()));
        for place in before.into_iter().chain(behind) {
            let (cell, side) = place;
            let Some(stated) = own.at(place).filter(|stated| draws(stated)) else {
                continue;
            };
            if place == asked || own.at(asked).is_some_and(|told| alike(told, stated)) {
                continue;
            }
            let region = lines.region(cell);
            let why = if (region.top, region.left) == cell {
                Unseen::Behind
            } else {
                Unseen::Covered
            };
            if !out.iter().any(|h| h.side == side && lines.region(h.cell) == region) {
                out.push(HiddenLine {
                    cell,
                    side,
                    why,
                    line: stated.clone(),
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
