//! Owns: a table's grid as it is drawn ([`Grid`]): its columns' widths and its rows' heights, each grown to
//! fit its text on a slide (`fit_tables`), as stored elsewhere; the size that gives the table ([`table_grid`]);
//! and where its rows and columns are on the slide ([`Grid::places_into`]: `row_y`, `column_x`; decision
//! table-places-2026-12-29).
//!
//! Must not: lay a row out itself.

use super::{table_of, walk, Walked, CELL_COLUMNS, CELL_ROWS};
use crate::checks::Measuring;
use crate::read::sheet::{pt, Shape, Sheet};
use ooxml_base::pystr::py_int;
use ooxml_slides::{Deck, SlidesError};
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_slides_layout::{fit_tables, resolve_slide};
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// A table's columns' widths and its rows' heights, EMU.
pub(super) struct Grid {
    columns: Vec<f64>,
    rows: Vec<f64>,
}

impl Grid {
    /// Its width and its height, EMU: what `Placement::drawn_bounds` takes.
    pub fn size(&self) -> (f64, f64) {
        (self.columns.iter().sum(), self.rows.iter().sum())
    }

    /// Where on the slide, points, each row begins and the last ends (`row_y`), and each column (`column_x`),
    /// into the entry's `table`, of the rows and columns whose cells it gives; not of a table drawn turned,
    /// none of whose rows is at one y.
    pub fn places_into(&self, placement: &Placement, data: &mut Map<String, Value>) {
        let Some(Value::Object(table)) = data.get_mut("table").filter(|_| !placement.turned()) else {
            return;
        };
        let edges = |sizes: &[f64], most: usize| {
            let ends = sizes.iter().take(most).scan(0.0, |at, size| {
                *at += size;
                Some(*at)
            });
            std::iter::once(0.0).chain(ends).collect::<Vec<f64>>()
        };
        let on_slide = |at: (f64, f64)| placement.rect_on_slide((at.0, at.1, at.0, at.1), (1.0, 1.0));
        let points = |emu: f64| pt(super::whole(emu));
        let rows = edges(&self.rows, CELL_ROWS).into_iter();
        let rows: Option<Vec<Value>> = rows.map(|y| Some(points(on_slide((0.0, y))?.1))).collect();
        let columns = edges(&self.columns, CELL_COLUMNS).into_iter();
        let columns: Option<Vec<Value>> = columns.map(|x| Some(points(on_slide((x, 0.0))?.0))).collect();
        if let (Some(rows), Some(columns)) = (rows, columns) {
            table.insert("row_y".into(), Value::Array(rows));
            table.insert("column_x".into(), Value::Array(columns));
        }
    }
}

/// The drawn size of the table at `path` on the sheet `part` (its columns' widths and its rows'
/// heights added up, as `entries` gives a table's drawn box: what `Placement::drawn_bounds` takes);
/// `None` for any other shape. An edit's drawn boxes (`ppt_arrange`) read it.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn table_grid(
    deck: &Deck,
    part: &str,
    path: &[usize],
    measuring: Measuring<'_>,
) -> Result<Option<(f64, f64)>, SlidesError> {
    let sheet = Sheet::of(deck, part)?;
    let mut shapes = Vec::new();
    walk(sheet.members(), None, &mut shapes);
    shapes.retain(|(s, _, _)| s.path == path && table_of(s).is_some());
    if shapes.is_empty() {
        return Ok(None);
    }
    Ok(grids(deck, part, &shapes, measuring)?.get(path).map(Grid::size))
}

/// Each table's drawn grid on a sheet, by its path.
pub(super) fn grids(
    deck: &Deck,
    part: &str,
    shapes: &[Walked<'_>],
    measuring: Measuring<'_>,
) -> Result<HashMap<Vec<usize>, Grid>, SlidesError> {
    let mut out = HashMap::new();
    let tables: Vec<(&Shape<'_>, &Element)> = shapes.iter().filter_map(|(s, _, _)| Some((s, table_of(s)?))).collect();
    if tables.is_empty() {
        return Ok(out);
    }
    let mut fitted: HashMap<Vec<usize>, Vec<f64>> = HashMap::new();
    if let Some(entry) = deck.slides().iter().find(|e| e.part == part) {
        if let Some(slide) = resolve_slide(deck, measuring.office, entry)? {
            let measure = measuring.measure(deck);
            let fitting = measuring.fitting(deck, entry, &measure);
            fitted.extend(
                fit_tables(&fitting, &slide)
                    .into_iter()
                    .map(|table| (table.path, table.row_heights)),
            );
        }
    }
    for (shape, table) in tables {
        #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
        let number = |e: &Element, name: &str| attr(e, name).and_then(py_int).unwrap_or(0) as f64;
        let columns = child(table, "tblGrid").into_iter().flat_map(|g| children(g, "gridCol"));
        let stored = || children(table, "tr").map(|r| number(r, "h")).collect();
        let grid = Grid {
            columns: columns.map(|c| number(c, "w")).collect(),
            rows: fitted.remove(&shape.path).unwrap_or_else(stored),
        };
        out.insert(shape.path.clone(), grid);
    }
    Ok(out)
}
