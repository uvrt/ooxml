//! Owns: a table whose cells shapes are tied to ([`CellTable`]): laid out once, its rows and columns
//! given ids where another program wrote none (`ooxml_slides::table::grid_ids`), and what ties a shape
//! to one of its cells ([`CellTable::bond`]); and the cells a refusal lists where a call names none
//! ([`cells_for`]).
//!
//! Must not: place a shape, or write the bond on one (the tools do).

use super::cell_places::CellPlaces;
use super::with_table;
use crate::checks::Measuring;
use crate::edit::Working;
use crate::read::sheet::Frame;
use crate::shapes::change_shape;
use crate::shapes::frames::whole;
use crate::text::cells::cell_step;
use crate::text::{text_address, Found};
use ooxml_slides::cell_bond::{Bonded, CellBond};
use ooxml_slides::table::{cell_texts, grid_ids, own_cells};
use ooxml_slides::{ShapeIndex, Sheet};
use ooxml_tools::ToolError;
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// How many cells a refusal lists.
const CELLS: usize = 20;

/// A table shapes are tied to: its cells on the slide, and its sheet with its rows and columns
/// numbered, before the shapes.
pub(crate) struct CellTable {
    pub found: Found,
    pub places: CellPlaces,
    tree: Tree,
    index: Arc<ShapeIndex>,
}

impl CellTable {
    /// The table `found`; `None` where it is none with a place on a slide (a layout's is not laid out).
    ///
    /// # Errors
    /// As [`CellPlaces::of`].
    pub(crate) fn of(
        working: &mut Working,
        found: Found,
        measuring: Measuring<'_>,
    ) -> Result<Option<CellTable>, ToolError> {
        let on_slide = matches!(found.sheet, Sheet::Slide(_));
        let Some(places) = CellPlaces::of(working, &found, measuring)?.filter(|_| on_slide) else {
            return Ok(None);
        };
        change_shape(working, &found.part, &found.local, |frame, _| {
            with_table(frame, grid_ids::give);
            Some(())
        })?;
        let tree = working.tree(&found.part)?;
        let index = working.index(&tree);
        Ok(Some(CellTable {
            found,
            places,
            tree,
            index,
        }))
    }

    /// What ties a shape in the frame `shape`, at `anchor` of the cell `at`, to it.
    pub(crate) fn bond(&self, at: (usize, usize), (anchor, shape): (&str, Frame)) -> Option<CellBond> {
        let region = self.places.region(at);
        let cell = Bonded {
            table: self.found.local.clone(),
            row: region.top,
            column: region.left,
        };
        let (x, y, _, _) = self.places.rect(&self.places.region((0, 0)));
        let stand = ((shape.0, shape.1), (whole(x), whole(y)));
        CellBond::to(&cell, (self.tree.root(), &self.index), anchor, stand)
    }
}

/// The cells of `table`, at `found`, for the refusal of `step`, which names none of them or more than
/// one: those of the row or the column it says, else all; the empty ones first.
pub(crate) fn cells_for((found, table): (&Found, &Element), step: &str) -> Vec<String> {
    let of = |what: &str| step.strip_prefix(what).and_then(|at| at.parse::<usize>().ok());
    let (row, column) = (cell_step(step).map(|(row, _)| row).or(of("row")), of("col"));
    let cells: Vec<(usize, usize)> = own_cells(table).map(|(at, _)| at).collect();
    let mut there = cells.clone();
    there.retain(|(r, c)| row.is_none_or(|row| row == *r) && column.is_none_or(|column| column == *c));
    let there = if there.is_empty() { cells } else { there };
    let mut listed: Vec<_> = cell_texts(table, &there).into_iter().zip(there).collect();
    listed.sort_by_key(|(text, _)| !text.trim().is_empty());
    let listed = listed.iter().take(CELLS);
    listed.map(|(_, at)| text_address(found, Some(*at))).collect()
}
