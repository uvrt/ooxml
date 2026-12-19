//! Owns: a table's grid as docx-agent reads it (`edit/document.py`, `Table.grid`): each
//! row's cells (inside row-level content controls and custom XML too) placed by
//! `w:gridBefore` and `w:gridSpan`, a vertically merged cell answering at each position it
//! covers with its origin; the grid's column count (`w:tblGrid`); the rows accepting the
//! tracked changes keeps, and the columns (`accepted_columns`, the grid Word's Accept All
//! rebuilds, [`crate::view::ViewGrid`]: a deleted cell merged into the cell beside it or gone
//! with the cells after it moved left, columns between the cells' edges, the grid spanning
//! to the widest row); a cell's text; a cell found by labels (`labels`). A table as the
//! layout's model holds it in a view is the projection's reader's
//! (`crate::projection::reader`).
//!
//! Must not: change a table or resolve its formatting.

use crate::docx::text::paragraph_text;

use crate::docx::{at_path, StoryPart};
use crate::ids::TableId;
use crate::view::View;
use crate::xmlread::Name;
use ooxml_xml::Element;
use std::collections::HashMap;
use std::sync::Arc;

mod accepted;
mod grid;
#[cfg(test)]
mod grid_reference_tests;
mod labels;
mod merge_heads;
mod places;
pub use crate::projection::reader::{cell_conditions, leading_header_rows};
pub use accepted::{Accepted, Axis, ColumnRuns, Misplaced, MOVED_COLUMN};
pub use grid::{
    grid_columns, grid_count, grid_span, grid_value, grid_widths, past_widest, placed_row_cells, row_cells,
    source_cells, CellSpec, Coverage, Elements, Grid, GridCell, GridRow, GridSource, RowSpec, GRID_VALUE_MAX,
    TABLE_COLUMNS_MAX,
};
pub use labels::{collapse_space, no_cell_text};
pub use merge_heads::{merge_heads, VMerge};
pub use places::{GridPlaces, PlaceRun, Spot};

/// A cell element with its place in its part.
type Placed = (Arc<Element>, Box<[u32]>);

/// A table's grid.
pub struct TableGrid<'a> {
    part: &'a StoryPart,
    table: Arc<Element>,
    rows: Vec<Arc<Element>>,
    /// Per row, per grid position: the origin `(row, column)` of the cell there.
    grid: GridPlaces,
    /// The cell element at each origin, with its place.
    cells: HashMap<(usize, usize), Placed>,
}

/// A row's `w:tc` ([`row_cells`]), with their places in the part (`base`, the row's).
fn cells_of(row: &Element, base: &[u32]) -> Vec<(Arc<Element>, Box<[u32]>)> {
    row_cells(row)
        .into_iter()
        .map(|(tc, place)| (tc, [base, &place].concat().into_boxed_slice()))
        .collect()
}

impl<'a> TableGrid<'a> {
    /// The grid of `table`, a table of `part`.
    #[must_use]
    pub fn new(part: &'a StoryPart, table: &TableId) -> TableGrid<'a> {
        let mut out = TableGrid {
            part,
            table: Arc::clone(&table.element),
            rows: Vec::new(),
            grid: GridPlaces::default(),
            cells: HashMap::new(),
        };
        let mut paths = Vec::new();
        for (path, _) in &table.rows {
            if let Some(row) = at_path(part.root(), path) {
                out.rows.push(Arc::clone(row));
                paths.push(path);
            }
        }
        let specs: Vec<RowSpec> = out.rows.iter().map(|row| RowSpec::of(row)).collect();
        let grid = Grid::build(&specs, grid_columns(&table.element));
        for (r, ((row, path), line)) in out.rows.iter().zip(&paths).zip(&grid.rows).enumerate() {
            for (k, ((tc, place), cell)) in cells_of(row, path).into_iter().zip(&line.cells).enumerate() {
                if cell.origin == (r, k) {
                    out.cells.insert((r, cell.first), (tc, place));
                }
            }
        }
        out.grid = GridPlaces::of(&grid);
        out
    }

    /// The number of grid columns (`w:gridCol` in `w:tblGrid`).
    #[must_use]
    pub fn column_count(&self) -> usize {
        grid_columns(&self.table)
    }

    /// How many columns the table has as accepted (docx-agent's `accepted_columns`; the
    /// grid Word's Accept All rebuilds, [`crate::view::ViewGrid`]).
    #[must_use]
    pub fn accepted_columns(&self) -> usize {
        self.kept_columns().len()
    }

    /// The grid columns accepting the tracked changes keeps, in order (docx-agent's
    /// `accepted_columns`' first value).
    #[must_use]
    pub fn kept_columns(&self) -> Vec<usize> {
        self.accepted_layout().kept
    }

    /// How many rows accepting the tracked changes keeps: every row not deleted as one.
    #[must_use]
    pub fn accepted_rows(&self) -> usize {
        self.rows.iter().filter(|r| !View::Final.removes_row(r)).count()
    }

    /// The number of rows.
    #[must_use]
    pub fn row_count(&self) -> usize {
        self.grid.row_count()
    }

    /// The paragraphs (indexes among the part's) of the cell over grid position `(row,
    /// column)`, those of tables nested in it included, in document order; none where no
    /// cell is there (docx-agent's `Table.cell(row, column).paragraphs`).
    #[must_use]
    pub fn cell_paragraphs(&self, row: usize, column: usize) -> Vec<usize> {
        let Some(origin) = self.grid.get(row, column) else {
            return Vec::new();
        };
        let Some((_, path)) = self.cells.get(&origin) else {
            return Vec::new();
        };
        self.part.ids.paragraphs_within(path).iter().map(|p| p.index).collect()
    }

    /// The text of the cell over grid position `(row, column)`: its paragraphs' text in the
    /// current view, one line each; `None` where no cell is there.
    #[must_use]
    pub fn cell_text(&self, row: usize, column: usize) -> Option<String> {
        let origin = self.grid.get(row, column)?;
        let (_, path) = self.cells.get(&origin)?;
        let paragraphs: Vec<String> = self
            .part
            .ids
            .paragraphs_within(path)
            .iter()
            .map(|p| paragraph_text(&p.element, View::Final))
            .collect();
        Some(paragraphs.join("\n"))
    }
}

/// A row's cells (row-level wrappers seen through) with the grid column each starts at and
/// its span.
fn placed_cells(row: &Element) -> Vec<(Arc<Element>, usize, usize)> {
    cells_at(row, &[])
        .into_iter()
        .map(|cell| (cell.element, cell.column, cell.span))
        .collect()
}

/// A cell of a row, placed.
#[derive(Debug, Clone)]
pub struct PlacedCell {
    /// The `w:tc`.
    pub element: Arc<Element>,
    /// Its place in its part.
    pub path: Box<[u32]>,
    /// The grid column it starts at (`w:gridBefore` and the spans before it counted).
    pub column: usize,
    /// Its span (`w:gridSpan`, at least 1).
    pub span: usize,
}

/// The cells of the row at `path` (row-level wrappers seen through), each with its place,
/// the grid column it starts at and its span.
#[must_use]
pub fn cells_at(row: &Element, path: &[u32]) -> Vec<PlacedCell> {
    placed_row_cells(row)
        .into_iter()
        .map(|(element, place, cell)| PlacedCell {
            element,
            path: [path, &place[..]].concat().into_boxed_slice(),
            column: cell.first,
            span: cell.span,
        })
        .collect()
}

/// A table's own rows (inside row-level wrappers too, not its nested tables'), each with its
/// place below the table (docx-agent's `own_table_rows`).
#[must_use]
pub fn own_rows(table: &Element) -> Vec<(Arc<Element>, Vec<u32>)> {
    // one place, grown and shrunk along the walk: copied only for a row
    fn walk(element: &Element, at: &mut Vec<u32>, out: &mut Vec<(Arc<Element>, Vec<u32>)>) {
        for (k, node) in element.children().iter().enumerate() {
            let Some(child) = node.as_element() else { continue };
            at.push(u32::try_from(k).unwrap_or(u32::MAX));
            if Name::WTr.is(child) {
                out.push((Arc::clone(child), at.clone()));
            } else if !Name::WTbl.is(child) {
                walk(child, at, out);
            }
            at.pop();
        }
    }
    let mut out = Vec::new();
    walk(table, &mut Vec::new(), &mut out);
    out
}

/// The cells of the table whose own rows are at `rows` (in `part`) Word's Accept All removes
/// with their text, as
/// `(row, cell)` (docx-agent's `cells_lost_on_accept`): in each row not itself deleted, a
/// cell with no next cell kept in its row whose last paragraph mark is a pending deletion,
/// not taken into a cell before it.
#[must_use]
pub fn cells_lost_on_accept(part: &StoryPart, rows: &[crate::ids::Path]) -> Vec<(usize, PlacedCell)> {
    let mut out = Vec::new();
    for (r, path) in rows.iter().enumerate() {
        let Some(row) = at_path(part.root(), path) else {
            continue;
        };
        if View::Final.removes_row(row) {
            continue;
        }
        let shown: Vec<PlacedCell> = cells_at(row, path)
            .into_iter()
            .filter(|cell| !View::Final.removes_cell(&cell.element))
            .collect();
        let cells: Vec<&Element> = shown.iter().map(|cell| &*cell.element).collect();
        let lost: Vec<usize> = crate::view::cell_ends(&cells).lost().collect();
        out.extend(
            shown
                .into_iter()
                .enumerate()
                .filter(|(n, _)| lost.contains(n))
                .map(|(_, cell)| (r, cell)),
        );
    }
    out
}
