//! Owns: where a table's cells stand on its slide, as PowerPoint draws them ([`CellPlaces`]): the
//! columns as the grid has them, the rows as tall as their text makes them, a merged cell with all
//! it covers; the size of each row's text, and where a cell's lines are ([`CellPlaces::inks`]); and where
//! in a cell an icon of a size stands ([`standing`]), one tied to it too ([`CellPlaces::put`]), and how
//! large one can be ([`room`]).
//!
//! Must not: lay a row out (`ooxml_slides_layout::fit`), or change the slide.

use crate::args::AddPictureAnchor;
use crate::checks::{measured_table, Measuring};
use crate::edit::Working;
use crate::read::sheet::Frame;
use crate::shapes::add_picture::anchor_point;
use crate::shapes::frames::whole;
use crate::text::{text_address, Found};
use ooxml_drawingml::tree::Table;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::table::{column_widths, table_of, Merged, Region};
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_slides_layout::{OnlyCells, SheetContext};
use ooxml_tools::{ArgEnum, ToolError};

/// A table's cells on its slide.
pub(crate) struct CellPlaces {
    /// Where each column begins and the last ends, EMU from the table's left; its rows, from its top.
    columns: Vec<f64>,
    rows: Vec<f64>,
    merged: Merged,
    /// Each row's text size, points.
    sizes: Vec<f64>,
    placement: Placement,
}

impl CellPlaces {
    /// The cells of the table `found`, as the edit has left it; `None` where it is no table with a place
    /// on a slide.
    ///
    /// # Errors
    /// As [`Working::deck_now`].
    pub(crate) fn of(
        working: &mut Working,
        found: &Found,
        measuring: Measuring<'_>,
    ) -> Result<Option<CellPlaces>, ToolError> {
        working.reads_shape(&found.part, &found.local);
        working.reads_design(&found.part);
        Ok(CellPlaces::on(&working.deck_now()?, found, measuring))
    }

    /// The cells of the table `found` of `deck`, as [`CellPlaces::of`]; nothing else of the slide is laid
    /// out.
    pub(crate) fn on(deck: &Deck, found: &Found, measuring: Measuring<'_>) -> Option<CellPlaces> {
        let (tree, index) = (
            deck.package().tree(&found.part).ok()??,
            deck.shape_index(&found.part).ok()?,
        );
        let path = &index.find(&found.local)?.path;
        let table = table_of(shape_at(tree.root(), path)?)?;
        let every = |table: &Table| OnlyCells {
            cells: table
                .rows
                .iter()
                .enumerate()
                .flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)))
                .collect(),
            rows: Vec::new(),
        };
        let (heights, sizes) = measured_table(deck, &text_address(found, None), every, measuring, |laid| {
            let rows = 0..laid.fit.row_heights.len();
            Some((
                laid.fit.row_heights.clone(),
                rows.map(|row| laid.text_size(row)).collect(),
            ))
        })?;
        let placement = SheetContext::new(deck, measuring.office, &found.part)
            .ok()??
            .placement(path)?;
        placement.rect_on_slide((0.0, 0.0, 0.0, 0.0), (1.0, 1.0))?;
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let widths = column_widths(table).into_iter().map(|w| w as f64);
        Some(CellPlaces {
            columns: edges(widths),
            rows: edges(heights.into_iter()),
            merged: Merged::of(table),
            sizes,
            placement,
        })
    }

    /// The cell at `(row, column)` with all it covers: its own place, or the merged cell's over it.
    pub(crate) fn region(&self, (row, column): (usize, usize)) -> Region {
        self.merged.at(row, column)
    }

    /// Where `region` is on the slide, EMU; what of it is past the grid's end, at that end.
    pub(crate) fn rect(&self, region: &Region) -> Rect {
        let at = |edges: &[f64], at: usize| edges.get(at).or(edges.last()).copied().unwrap_or(0.0);
        let (left, right) = (at(&self.columns, region.left), at(&self.columns, region.right + 1));
        let rect = (
            left,
            at(&self.rows, region.top),
            right,
            at(&self.rows, region.bottom + 1),
        );
        self.placement.rect_on_slide(rect, (1.0, 1.0)).unwrap_or(rect)
    }

    /// The whole table's place on the slide.
    pub(crate) fn whole(&self) -> Rect {
        let last = |edges: &[f64]| edges.len().saturating_sub(2);
        self.rect(&Region {
            top: 0,
            left: 0,
            bottom: last(&self.rows),
            right: last(&self.columns),
        })
    }

    /// The whole of row `row`.
    pub(crate) fn row(&self, row: usize) -> Region {
        Region {
            top: row,
            left: 0,
            bottom: row,
            right: self.columns.len().saturating_sub(2),
        }
    }

    /// The cell the middle of `icon` is in, a merged one by its first.
    pub(crate) fn under(&self, icon: Frame) -> Option<(usize, usize)> {
        let cells =
            (1..self.rows.len()).flat_map(|row| (1..self.columns.len()).map(move |column| (row - 1, column - 1)));
        let mut own = cells.filter(|at| {
            let region = self.region(*at);
            (region.top, region.left) == *at && holds(self.rect(&region), icon)
        });
        own.next()
    }

    /// The cell at `at`, and where in it an icon as large as `icon` stands at `anchor`, a bond's word for
    /// it; `tiled`: with its tile.
    pub(crate) fn put(&self, at: (usize, usize), anchor: &str, icon: Frame, tiled: bool) -> (Rect, Frame) {
        let cell = self.rect(&self.region(at));
        let anchor = AddPictureAnchor::from_str_value(anchor).unwrap_or(AddPictureAnchor::Center);
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let size = (icon.2 as f64 / EMU_PER_POINT, icon.3 as f64 / EMU_PER_POINT);
        (cell, standing(size, cell, anchor_point(anchor), margins(cell, tiled)))
    }

    /// Where the text of each of `cells` is on the slide, these being the places of the table `found` of
    /// `deck`; `None` for a cell with none that shows.
    pub(crate) fn inks(
        &self,
        (deck, found): (&Deck, &Found),
        cells: &[(usize, usize)],
        measuring: Measuring<'_>,
    ) -> Vec<Option<Rect>> {
        let only = |_: &_| OnlyCells {
            cells: cells.iter().copied().collect(),
            rows: Vec::new(),
        };
        let inks = measured_table(deck, &text_address(found, None), only, measuring, |table| {
            let ink = |at: &(usize, usize)| {
                let region = self.region(*at);
                let edge = |edges: &[f64], at: usize| edges.get(at).copied().unwrap_or_default();
                let (left, top) = (edge(&self.columns, region.left), edge(&self.rows, region.top));
                let (x0, y0, x1, y1) = table.ink(*at, edge(&self.rows, region.bottom + 1) - top)?;
                let ink = (left + x0, top + y0, left + x1, top + y1);
                self.placement.rect_on_slide(ink, (1.0, 1.0))
            };
            Some(cells.iter().map(ink).collect())
        });
        inks.unwrap_or_default()
    }

    /// The size of the text in the first row of `region`, points.
    pub(crate) fn text_size(&self, region: &Region) -> f64 {
        self.sizes.get(region.top).copied().unwrap_or(f64::INFINITY)
    }
}

/// Where each of `sizes`, one after another, begins, and the last ends.
fn edges(sizes: impl Iterator<Item = f64>) -> Vec<f64> {
    let ends = sizes.scan(0.0, |at, size| {
        *at += size;
        Some(*at)
    });
    std::iter::once(0.0).chain(ends).collect()
}

/// A rectangle's width and height, points.
pub(crate) fn extent((x0, y0, x1, y1): Rect) -> (f64, f64) {
    ((x1 - x0) / EMU_PER_POINT, (y1 - y0) / EMU_PER_POINT)
}

/// What is kept free at a cell's sides and at its top and bottom, points: PowerPoint's own margins
/// for an icon, less in a small cell; a tile may use these, but does not touch the edge.
pub(crate) fn margins(cell: Rect, tiled: bool) -> (f64, f64) {
    let (w, h) = extent(cell);
    let (across, down): (f64, f64) = if tiled { (1.8, 1.8) } else { (7.2, 3.6) };
    (across.min(w / 8.0), down.min(h / 8.0))
}

/// The side of the largest square that goes into a cell, points.
pub(crate) fn room(cell: Rect, tiled: bool) -> f64 {
    let ((w, h), (across, down)) = (extent(cell), margins(cell, tiled));
    (w - 2.0 * across).min(h - 2.0 * down)
}

/// The frame `size` points large at `anchor` of `rect`, `margins` from its edges.
pub(crate) fn standing(size: (f64, f64), rect: Rect, anchor: (f64, f64), margins: (f64, f64)) -> Frame {
    let along = |from: f64, to: f64, size: f64, margin: f64, part: f64| {
        let free = to - from - size;
        let margin = (margin * EMU_PER_POINT).min(free / 2.0).max(0.0);
        whole(from + margin + (free - 2.0 * margin) * part)
    };
    let (w, h) = (size.0 * EMU_PER_POINT, size.1 * EMU_PER_POINT);
    let x = along(rect.0, rect.2, w, margins.0, anchor.0);
    let y = along(rect.1, rect.3, h, margins.1, anchor.1);
    (x, y, whole(w), whole(h))
}

/// Whether the middle of `icon` is in `cell`.
#[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
pub(crate) fn holds(cell: Rect, icon: Frame) -> bool {
    let (x, y) = ((2 * icon.0 + icon.2) as f64 / 2.0, (2 * icon.1 + icon.3) as f64 / 2.0);
    (cell.0..=cell.2).contains(&x) && (cell.1..=cell.3).contains(&y)
}
