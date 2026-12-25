//! Owns: the extension point tables are laid out through ([`TableLayout`], [`TableFlow`]):
//! what the paginator asks of a top-level table -- its rows, which of them keep with the
//! next, its header rows, its edges against the items around it, and one page's part of
//! it placed from a row ([`TableFlow::place`], docx2svg's `table.place_table`) -- and what
//! the pages ask of it afterwards: the lines each placed row draws ([`TableFlow::lines`])
//! and the paragraphs each row's cells stack ([`TableFlow::stacks`]).
//!
//! Must not: lay a table out. [`crate::tables::WordTables`] implements [`TableLayout`];
//! [`NoTables`] refuses every table, and a layout through it stops at the first one.

use crate::faces::Faces;
use crate::paragraph::MeasuredParagraph;
use crate::px::Px;
use crate::sections::SectionGeometry;
use ooxml_base::{Locale, Q};
use ooxml_text::Measurer;
use ooxml_word_model::model::SectionProps;
use ooxml_word_model::model::{Paragraph, Table};
use ooxml_word_model::{Model, WordDocument};
use std::fmt::Debug;
use std::sync::Arc;

/// Where a cell's part of a split row starts or ends: a stacked line of the cell, and, where
/// that line is a table nested in the cell split across the page, where in the nested table.
/// As a start: from line `line` (from `inner` in it); as an end: the lines before `line`
/// (and line `line` up to `inner`). Ordered as the cell goes on: line `k` whole, then
/// inside it, then line `k + 1`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CellAt {
    /// The stacked line.
    pub line: u32,
    /// Where it is more than the line: inside a nested table, or in a layout of the cell
    /// after a floating table in it was split.
    pub inner: Option<Box<CellInner>>,
}

/// What a cell's place says beyond its line ([`CellAt::inner`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CellInner {
    /// Where in the nested table that line is, where it is split there.
    pub nested: Option<NestedAt>,
    /// The layout of the cell its line is counted in, where it is not the whole cell's: the
    /// one laid out again from this place, a floating table the page before split or left
    /// to go on whole, its rest at the cell's top and the lines after it beside it.
    pub again: Option<CellAt>,
}

impl CellAt {
    /// Stacked line `line`, whole.
    pub fn at(line: usize) -> CellAt {
        CellAt {
            line: u32::try_from(line).unwrap_or(u32::MAX),
            inner: None,
        }
    }

    /// Stacked line `line` of the layout `again`, inside its nested table at `nested`.
    pub fn within(line: usize, nested: Option<NestedAt>, again: Option<CellAt>) -> CellAt {
        let inner = (nested.is_some() || again.is_some()).then(|| Box::new(CellInner { nested, again }));
        CellAt {
            inner,
            ..CellAt::at(line)
        }
    }

    /// Where in the nested table its line is, where it is split there.
    pub fn nested(&self) -> Option<&NestedAt> {
        self.inner.as_ref()?.nested.as_ref()
    }

    /// The place the cell is laid out again from for its line, where it is.
    pub fn again(&self) -> Option<&CellAt> {
        self.inner.as_ref()?.again.as_ref()
    }

    /// Its stacked line, as an index.
    pub fn index(&self) -> usize {
        usize::try_from(self.line).unwrap_or(usize::MAX)
    }
}

/// Where a nested table split across a page goes on: its row, and that row's part.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct NestedAt {
    /// The nested table's row.
    pub row: usize,
    /// The row's part, where it is split.
    pub part: RowPart,
}

/// A split row's part: each cell's place ([`CellAt`]); empty for a row not split.
pub type RowPart = Vec<CellAt>;

/// Whether `part` is counted in a layout of its cells, or of tables nested in them, made
/// again after a floating table in one was split ([`CellInner::again`]).
pub fn laid_again(part: &[CellAt]) -> bool {
    part.iter()
        .any(|at| at.again().is_some() || at.nested().is_some_and(|n| laid_again(&n.part)))
}

/// What the layout `part` is counted in is made from: each cell's place without where in
/// that layout the part starts, so a row's later pages share the layout. `None` where it is
/// the table's own ([`laid_again`]).
pub fn origins(part: &[CellAt]) -> Option<RowPart> {
    let origin = |at: &CellAt| {
        let again = at.again().cloned();
        match at.nested().and_then(|n| Some((n.row, origins(&n.part)?))) {
            Some((row, part)) => CellAt::within(at.index(), Some(NestedAt { row, part }), again),
            None => CellAt::within(0, None, again),
        }
    };
    laid_again(part).then(|| part.iter().map(origin).collect())
}

/// Where one page's part of a table is placed from, and against what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRequest {
    /// Where its first row's top border starts.
    pub y: Px,
    /// Where the page's (or column's) text ends.
    pub bottom: Px,
    /// The first row to place.
    pub row: usize,
    /// A row split across the page before: each cell's place on this page.
    pub part: RowPart,
    /// Nothing is on the page above it.
    pub first_on_page: bool,
    /// The document is in compatibility mode 15 or later.
    pub mode15: bool,
    /// A row that keeps with the next is split where it does not fit (below mode 15, when
    /// keeping it whole would leave the page empty).
    pub split_kept: bool,
    /// Only up to this row: the page's part of the rows before it, and of the row up to
    /// the part given (none of it where the part is empty); the rest next.
    pub stop: Option<(usize, RowPart)>,
}

/// A cell merged down whose merge goes across a page: its lines on this page, drawn from
/// the top of the row they are carried on, in the merge's column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// The merge's first row.
    pub row: usize,
    /// Its cell in that row.
    pub cell: usize,
    /// Its first stacked line here.
    pub start: u32,
    /// One past its last stacked line here.
    pub end: u32,
}

/// One row (or a split row's part) placed on the page (docx2svg's `RowPiece`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedRow {
    /// The row.
    pub row: usize,
    /// A header row repeated at the page's top.
    pub header: bool,
    /// Where its top border starts.
    pub top: Px,
    /// Its top border's height.
    pub top_border: Px,
    /// Its height below its top border, down to the edge below it.
    pub height: Px,
    /// Each cell's place it starts at on this page.
    pub start: RowPart,
    /// Each cell's place after its last on this page.
    pub end: RowPart,
    /// The row began on an earlier page.
    pub continued: bool,
    /// The row goes on to the next page.
    pub split: bool,
    /// Merges down going across the page, drawn from this row's top.
    pub carry: Vec<Carried>,
    /// Not one line of it fits on an empty page: placed whole, past the page's foot.
    pub overflowed: bool,
}

impl PlacedRow {
    /// Where on the page it starts, as a [`crate::paginate::Position`]'s part: each cell's
    /// first stacked line where the row began on an earlier page, else none.
    pub fn part(&self) -> RowPart {
        if self.continued {
            self.start.clone()
        } else {
            Vec::new()
        }
    }

    /// Where the stack goes on below it.
    pub fn bottom(&self) -> Px {
        self.top + self.top_border + self.height
    }
}

/// One page's part of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TablePage {
    /// Where the stack goes on below it.
    pub end: Px,
    /// The row (and a split row's part) the next page starts with; `None`: the table
    /// ended on this page.
    pub next: Option<(usize, RowPart)>,
    /// The rows placed, in order.
    pub rows: Vec<PlacedRow>,
}

impl TablePage {
    /// Whether a row that is not a repeated header is on the page.
    pub fn any_body(&self) -> bool {
        self.rows.iter().any(|r| !r.header)
    }
}

/// One line a placed row draws: a cell paragraph's line (a nested table's included), at
/// its top and pitch, exact px from the page's top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellLine {
    /// Its paragraph: its index among the table's paragraphs in document order (nested
    /// tables' included), from the table's first.
    pub block: usize,
    /// Its line in the paragraph.
    pub line: usize,
    /// The top of its pitch.
    pub top: Px,
    /// Its pitch.
    pub pitch: Px,
    /// Whether it draws anything (a line of nothing but spaces before the last does not).
    pub drawn: bool,
    /// What of its paragraph's space before and top border is in its line box (first
    /// line only).
    pub space_before: Px,
    /// What of its paragraph's space after and bottom border is in its line box (last
    /// line only).
    pub space_after: Px,
    /// Its cell's text start, px from the page's left edge.
    pub left: Px,
    /// Its cell's fill is dark enough that Word draws automatic text white
    /// (`automatic_text_on_cell`).
    pub white_text: bool,
}

/// One stacked line of a cell, by its paragraph (as [`CellLine::block`]); `None` for one
/// that draws nothing or is not a paragraph's (a nested table's).
pub type StackedBlock = Option<usize>;

/// Where a stacked line of a placed row ends -- with its cell's bottom margin and the edge
/// below the row -- and what it is: what a footnote referenced on it is fitted against
/// (`_table_notes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackedEnd {
    /// Where it ends.
    pub end: Px,
    /// Its cell in the row.
    pub cell: usize,
    /// Its place in the cell's stack.
    pub line: usize,
    /// Its paragraph (as [`CellLine::block`]) and its line in it, where it is a
    /// paragraph's.
    pub paragraph: Option<(usize, usize)>,
}

/// Why a table cannot be laid out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("table not laid out: {0}")]
pub struct Unsupported(pub String);

/// Twips text keeps off a floating table at least, whatever `*FromText` says
/// (`MIN_FROM_TEXT`, `make_float_table_probe.py`, `edge`, every mode).
pub const MIN_FROM_TEXT: i64 = 10;

/// Where a floating table is positioned (docx2svg's `table.Floating`): what it is
/// positioned against vertically (`text`, `margin` or `page`), by `y` twips or aligned
/// (`y_spec`), and how far text keeps off each side, twips. Across, it is laid out in its
/// frame (the column, or the page) as a table indented `x` twips, or aligned `x_spec`, is
/// in the column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Floating {
    /// `vertAnchor`: `text`, `margin` or `page`.
    pub vertical: String,
    /// `tblpY`.
    pub y: i64,
    /// `tblpYSpec`.
    pub y_spec: Option<String>,
    /// `leftFromText`.
    pub left: i64,
    /// `rightFromText`.
    pub right: i64,
    /// `topFromText`.
    pub top: i64,
    /// `bottomFromText`.
    pub bottom: i64,
    /// `horzAnchor="page"`: laid out across the page, not the column.
    pub page: bool,
    /// `tblpX`.
    pub x: i64,
    /// `tblpXSpec`.
    pub x_spec: Option<String>,
}

impl Floating {
    /// Its top where it is nested in a cell, px from below the row's top border: against the
    /// text `y` below `paragraph_top`, the top of the paragraph after it (below mode 15 taken
    /// in whole twips, the nearest, as a drawing's is); against the margin or the page `y`
    /// below the cell's text area's top, `cell_top`; `tblpYSpec` is not followed (Word,
    /// measured: `nested-float-word.json`).
    pub fn top_in_cell(&self, cell_top: Px, paragraph_top: Px, mode15: bool) -> Px {
        let from = if self.vertical != "text" {
            cell_top
        } else if mode15 {
            paragraph_top
        } else {
            let twip = Q::new(300, 1440);
            Px::from((paragraph_top.value() / twip + Q::new(1, 2)).floor() * twip)
        };
        from + Px::twips(if self.y_spec.is_some() { 0 } else { self.y })
    }

    /// Its top, exact px from the page's (`floating_top`): `paragraph_top` is the top of
    /// the paragraph after it, `height` the table's, borders included. Against the margin
    /// or the page it ends no lower than the page's bottom edge.
    pub fn top(&self, section: &SectionProps, paragraph_top: Px, height: Px) -> Px {
        if self.vertical == "text" {
            return paragraph_top + Px::twips(self.y);
        }
        let m = &section.margins;
        let page_height = Px::twips(section.page_size.height);
        let (start, extent) = if self.vertical == "margin" {
            let start = Px::twips(m.top.abs());
            (start, page_height - start - Px::twips(m.bottom.abs()))
        } else {
            (Px::ZERO, page_height)
        };
        let y = match self.y_spec.as_deref() {
            Some("center") => start + Px::from((extent - height).value() / Q::from_integer(2)),
            Some("bottom") => start + extent - height,
            _ => start + Px::twips(self.y),
        };
        // Never past the page's bottom edge (measured: `float-split-word.json`,
        // `margin_tall`, `page_y_past_foot`; every mode).
        y.min(page_height - height)
    }
}

/// A floating table as text goes beside it: where it is positioned, its outer grid lines
/// (exact px from the page's left edge) and how far its box reaches past them, twips
/// (`floating_edges`: its outer borders' outer halves, or 15 twips where it has none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingTable {
    /// Where it is positioned.
    pub position: Floating,
    /// Its first grid line.
    pub first: Q,
    /// Its last grid line.
    pub last: Q,
    /// How far its box reaches left of its first grid line and right of its last.
    pub edges: (Q, Q),
}

/// A top-level table measured for the page stack.
pub trait TableFlow: Debug + Send + Sync {
    /// How many rows it has.
    fn rows(&self) -> usize;
    /// Whether row `row` keeps with the next.
    fn keeps_with_next(&self, row: usize) -> bool;
    /// How many rows at its top repeat as headers.
    fn header_rows(&self) -> usize;
    /// Whether its first cell starts with a block of paragraph style `style` (as written:
    /// `None` no `w:pStyle`; a nested table has none): the contextual spacing of the
    /// paragraph before it.
    fn opens_with_style(&self, style: Option<&str>) -> bool;
    /// Its top border's height (the first row's).
    fn top_border(&self) -> Px;
    /// Its bottom border's height.
    fn bottom_border(&self) -> Px;
    /// One page's part of it.
    fn place(&self, request: &TableRequest) -> Result<TablePage, Unsupported>;
    /// The lines `row`, placed on a page, draws, in drawing order.
    fn lines(&self, row: &PlacedRow) -> Vec<CellLine>;
    /// Row `row`'s cells' stacked lines, cell by cell.
    fn stacks(&self, row: usize) -> Vec<Vec<StackedBlock>>;
    /// The measure of its paragraph `block` (as [`CellLine::block`]), if it is one.
    fn paragraph(&self, block: usize) -> Option<Arc<MeasuredParagraph>>;
    /// The table as its layout's own type, for what reads more of it than the paginator
    /// (the pages' drawing, the differential).
    fn as_any(&self) -> &dyn std::any::Any;
    /// Where it is positioned, where it floats (`None`: it is laid out in the flow).
    fn floating(&self) -> Option<&FloatingTable> {
        None
    }
    /// Each stacked line `row`, placed on a page, holds there, cell by cell.
    fn line_ends(&self, row: &PlacedRow) -> Vec<StackedEnd> {
        let _ = row;
        Vec::new()
    }
    /// Whether its width is stated in percent of its column's.
    fn in_percent(&self) -> bool {
        false
    }
    /// Whether, laid out in a room `width` twips wide, it keeps within it (`table_fits`):
    /// in mode 15 its right border's outer edge, below mode 15 its last cell's text.
    fn fits(&self, width: Q) -> bool;
}

/// Where a table laid out in another room than its section's first column is, twips
/// (measured: `room-table-word.json`): a table keeps the widths it started with, in
/// another column or on another page, so what its widths are taken from is not always the
/// room it stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoomAt {
    /// The room's left edge, right of the first column's (as the paginator carries it to
    /// the next page or column: of the column's the table goes on in).
    pub left: i64,
    /// Its width: what the table is indented or aligned in.
    pub width: i64,
    /// The width its columns are sized for.
    pub sized: i64,
}

/// A table laid out again in another room than its column: beside drawings, or in a
/// column right of its section's first (`TableItem.room`). Rooms are equal by where they
/// are: the table in a room is a function of the table and the room, and one laid out again
/// after a floating table in a cell was split, of the part its first row goes on from
/// ([`PlacedRow::start`]) too.
#[derive(Debug, Clone)]
pub struct TableRoom {
    /// Where it is.
    pub at: RoomAt,
    /// The table laid out in it.
    pub flow: Arc<dyn TableFlow>,
}

impl PartialEq for TableRoom {
    fn eq(&self, other: &TableRoom) -> bool {
        self.at == other.at
    }
}

impl Eq for TableRoom {}

/// Lays a flow's tables out again in other rooms while its pages are laid out.
pub trait TableRooms {
    /// Flow item `item`'s table laid out in the room `at`, a row's cells laid out again
    /// for the part `again` of it ([`laid_again`]) where given; `None` where it cannot be.
    fn room(&self, item: usize, at: RoomAt, again: Option<&(usize, RowPart)>) -> Option<TableRoom>;
}

/// What laying a table out reads and keeps: the document and its model, the faces, the
/// locale and the measures kept by content.
pub struct TableContext<'a, 'm> {
    /// The document.
    pub document: &'a WordDocument,
    /// Its model (resolution is memoised there).
    pub model: &'m mut Model,
    /// Measures kept by content.
    pub measurer: &'m mut Measurer,
    /// The faces.
    pub faces: &'a dyn Faces,
    /// The locale measures are keyed under.
    pub locale: &'a Locale,
    /// The decimal separator decimal stops line up.
    pub decimal: char,
}

/// One top-level table to lay out.
#[derive(Debug, Clone, Copy)]
pub struct TableJob<'a> {
    /// The table.
    pub table: &'a Table,
    /// Its section.
    pub section: &'a SectionGeometry,
    /// The width its columns are sized for, twips, where not its section's column's.
    pub sized: Option<i64>,
    /// The paragraph before it, if one is.
    pub previous: Option<&'a Paragraph>,
    /// Its paragraphs' list labels, in document order (nested tables' included).
    pub labels: &'a [Option<String>],
}

/// Lays top-level tables out.
pub trait TableLayout: Send + Sync {
    /// The table measured for the page stack.
    fn flow_table(&self, cx: &mut TableContext<'_, '_>, job: &TableJob<'_>) -> Result<Arc<dyn TableFlow>, Unsupported>;

    /// The table measured with a row's cells laid out again for a part of it
    /// ([`laid_again`]).
    fn flow_again(
        &self,
        cx: &mut TableContext<'_, '_>,
        job: &TableJob<'_>,
        again: &(usize, RowPart),
    ) -> Result<Arc<dyn TableFlow>, Unsupported> {
        let _ = again;
        self.flow_table(cx, job)
    }
}

/// No table layout: every table is refused.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTables;

impl TableLayout for NoTables {
    fn flow_table(
        &self,
        _cx: &mut TableContext<'_, '_>,
        _job: &TableJob<'_>,
    ) -> Result<Arc<dyn TableFlow>, Unsupported> {
        Err(Unsupported("no table layout is configured".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_place_orders_as_the_cell_goes_on() {
        let inside = |row| CellAt::within(2, Some(NestedAt { row, part: Vec::new() }), None);
        let places = [CellAt::at(1), CellAt::at(2), inside(0), inside(3), CellAt::at(3)];
        assert!(places.windows(2).all(|w| w[0] < w[1]), "{places:?}");
        assert_eq!(inside(3).index(), 2);
    }
}
