//! Owns: where a table's cells stand on its slide, as PowerPoint draws them ([`CellPlaces`]): the
//! columns as the grid has them, the rows as tall as their text makes them, a merged cell with all
//! it covers; the size of each row's text; and where in a cell an icon of a size stands
//! ([`standing`]), and how large one can be ([`room`]).
//!
//! Must not: lay a row out (`ooxml_slides_layout::fit`), or change the slide.

use crate::checks::{measured_shape, Measuring};
use crate::edit::Working;
use crate::read::sheet::Frame;
use crate::shapes::frames::whole;
use crate::text::{text_address, Found};
use ooxml_slides::table::{column_widths, table_of, Merged, Region};
use ooxml_slides::EMU_PER_POINT;
use ooxml_slides_layout::fit::fit_table;
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_tools::ToolError;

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
        let deck = working.deck_now()?;
        let frame = found.element(&deck);
        let Some(table) = frame.as_deref().and_then(table_of) else {
            return Ok(None);
        };
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let widths = column_widths(table).into_iter().map(|w| w as f64);
        let address = text_address(found, None);
        Ok(measured_shape(
            &deck,
            &address,
            measuring,
            |fitting, slide, sheet, path| {
                let laid = fit_table(fitting, slide, path)?;
                let placement = sheet.placement(path)?;
                placement.rect_on_slide((0.0, 0.0, 0.0, 0.0), (1.0, 1.0))?;
                Some(CellPlaces {
                    columns: edges(widths),
                    rows: edges(laid.fit.row_heights.iter().copied()),
                    merged: Merged::of(table),
                    sizes: (0..laid.fit.row_heights.len()).map(|row| laid.text_size(row)).collect(),
                    placement,
                })
            },
        ))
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
