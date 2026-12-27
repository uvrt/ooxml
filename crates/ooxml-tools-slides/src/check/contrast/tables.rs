//! Owns: a table's cells as contrast weighs their text ([`Tables::texts`]): each cell's words and
//! runs, its fill as drawn (its own, else its table style's), the table's own background, and
//! where the cell lies on the slide, its rows as they are laid out -- that last asked only where
//! what is beneath the table shows through the cell.
//!
//! A cell filled with a picture cannot be told (`contrast_unknown`). An estimate: a text over a
//! picture beneath the table is looked at over its whole cell.
//!
//! Must not: weigh a text, or resolve a cell's look (the resolver's).

use super::{fill_of, opaque, Beneath, Shown, Text, Weigher};
use crate::read::compact::body_runs;
use crate::read::sheet::Shape;
use ooxml_slides_layout::fit::fit_bodies_and_tables;
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::{Element, Kind, Layer, TableCellLook, TableLook};
use ooxml_xml::view::{child, children, elements, local};
use std::cell::OnceCell;
use std::collections::HashMap;

/// The tables of a slide being weighed, their rows laid out once, where asked.
pub(super) struct Tables<'w, 'd> {
    weigher: &'w Weigher<'d>,
    of: Shown<'w>,
    rows: OnceCell<HashMap<Vec<usize>, Vec<f64>>>,
}

impl<'w, 'd> Tables<'w, 'd> {
    pub fn new(weigher: &'w Weigher<'d>, of: Shown<'w>) -> Tables<'w, 'd> {
        Tables {
            weigher,
            of,
            rows: OnceCell::new(),
        }
    }

    /// The text of each cell of the graphic frame `frame`, drawn as `element`, at `address`, given
    /// to `weigh`; none where it shows no table. A position a merge covers has none.
    pub fn texts(&self, frame: &Shape<'_>, element: Option<&Element>, address: &str, weigh: &mut dyn FnMut(&Text<'_>)) {
        let Some(Kind::Table(look)) = element.map(|e| &e.kind) else {
            return;
        };
        let table = child(frame.element, "graphic")
            .and_then(|g| child(g, "graphicData"))
            .and_then(|d| elements(d).find(|e| local(e) == "tbl"));
        let rows: Vec<_> = table.into_iter().flat_map(|t| children(t, "tr")).collect();
        let background = fill_of(look.background.as_ref(), || None);
        for (r, row) in look.rows.iter().enumerate() {
            let cells: Vec<_> = rows.get(r).into_iter().flat_map(|row| children(row, "tc")).collect();
            for (c, cell) in row.cells.iter().enumerate() {
                let (false, false, Some(body)) = (cell.h_merge, cell.v_merge, &cell.text) else {
                    continue;
                };
                let words = body
                    .paragraphs
                    .iter()
                    .map(|p| p.runs.iter().map(|run| run.text.as_str()).collect::<String>())
                    .collect::<Vec<_>>()
                    .join("\n");
                if words.trim().is_empty() {
                    continue;
                }
                let own = [fill_of(cell.fill.as_ref(), || None), background.clone()];
                let hidden = own.iter().any(hides);
                let area = || self.area(&frame.path, look, (r, c), cell);
                let centre = if hidden { None } else { area() };
                weigh(&Text {
                    address: format!("{address}/cell{r},{c}"),
                    words,
                    runs: body_runs(cells.get(c).and_then(|tc| child(tc, "txBody")), Layer::Slide, body),
                    scale: body.properties.font_scale,
                    own: &own,
                    named: "fill",
                    centre: centre.map(|(x0, y0, x1, y1)| ((x0 + x1) / 2.0, (y0 + y1) / 2.0)),
                    area: &area,
                    cells: None,
                });
            }
        }
    }

    /// Where the cell `at` of the table at `path` is drawn on the slide, its merged columns and
    /// rows with it.
    fn area(
        &self,
        path: &[usize],
        look: &TableLook,
        (row, column): (usize, usize),
        cell: &TableCellLook,
    ) -> Option<Rect> {
        let laid = self.rows.get_or_init(|| {
            let (_, tables) = self
                .weigher
                .laid(self.of, |fitting, slide, _| fit_bodies_and_tables(fitting, slide));
            let own = tables.into_iter().filter(|t| t.layer == Layer::Slide);
            own.map(|t| (t.path, t.row_heights)).collect()
        });
        let span = |sizes: &[f64], from: usize, count: i64| {
            let start: f64 = sizes.iter().take(from).sum();
            let count = usize::try_from(count).unwrap_or(1).max(1);
            (start, start + sizes.iter().skip(from).take(count).sum::<f64>())
        };
        let (x0, x1) = span(&look.columns, column, cell.grid_span);
        let (y0, y1) = span(laid.get(path)?, row, cell.row_span);
        let placement = self.of.context.placement(path)?;
        placement.rect_on_slide((x0, y0, x1, y1), (1.0, 1.0))
    }
}

/// Whether `own` hides what is beneath it, or ends the look beneath it.
fn hides(own: &Beneath) -> bool {
    match own {
        Beneath::Colours(colours) => !colours.is_empty() && opaque(colours),
        Beneath::Opaque => true,
        Beneath::Picture(_) | Beneath::Cut(..) | Beneath::Passed => false,
    }
}
