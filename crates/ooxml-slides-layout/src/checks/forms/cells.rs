//! Owns: what lies over the text of a table's cells ([`Forms::over_cells`]).
//!
//! Judged as what lies over a layout's text is ([`super::template`]): by each line's letters, where the
//! cell stands with the rows as tall as they are drawn, under a fill, a picture, another table, a chart, a
//! diagram's shapes or other letters; a part that shows none of these there by its outline or line. So an
//! empty cell, a cell's margins and the border between two rows are free, and a frame around a row or a
//! see-through highlight on it are meant. What a part further back covers already is told of that part.
//!
//! A text in front of a table that covers no cell's letters but runs over the table's outer edge is told
//! with the table itself, by its box, where the slide's shapes are held against each other.
//!
//! A table is laid out only where something is in front of it, and of its cells those that lie under it.
//!
//! Limits: a table is taken as it is painted, so one that runs from right to left (`a:tblPr@rtl`) by its
//! columns from left to right, and a cell whose text is turned (`a:tcPr@vert`) as if it were upright; a
//! picture hides what is under it where it is opaque ([`super::hides`]).
//!
//! Must not: judge what a table itself lies over.

use super::template::lines;
use super::{meets, Forms, Letters};
use crate::checks::Overlap;
use crate::fit::fit_table;
use crate::items::{Item, Rect};

/// One of the slide's shapes over the text of a table's cells.
#[derive(Debug, Clone, PartialEq)]
pub struct OverCells {
    /// How: [`Overlap::Text`], letters are covered, or [`Overlap::Line`].
    pub detail: Overlap,
    /// The shape.
    pub shape: Vec<usize>,
    /// The table.
    pub table: Vec<usize>,
    /// The cells, by row and place in it, from 0; one at least.
    pub cells: Vec<(usize, usize)>,
    /// The area of the letters covered (EMU²) or the length of the line in them (EMU), rounded.
    pub amount: i64,
}

/// A cell and the letters of each of its lines.
type Cell = ((usize, usize), Vec<Letters>);

impl Forms<'_> {
    /// The slide's shapes over the text of its tables' cells, each shape and table once.
    pub fn over_cells(&self) -> Vec<OverCells> {
        let tables = self.items.iter().filter(|item| item.has_cells());
        tables.flat_map(|table| self.over_table(table)).collect()
    }

    fn over_table(&self, table: &Item) -> Vec<OverCells> {
        let front = self.in_front(table, table.bounds);
        let reaches: Vec<Rect> = front.iter().map(|front| front.reach).collect();
        let cells = self.letters_under(table, &reaches);
        let told = self
            .over_letters(&front, &cells, true)
            .into_iter()
            .map(|over| OverCells {
                detail: over.detail,
                shape: over.shape.path.clone(),
                table: table.path.clone(),
                amount: over.amount().round_ties_even() as i64,
                cells: over.hit.iter().map(|(cell, _)| *cell).collect(),
            });
        told.collect()
    }

    /// The cells of `table` that lie under one of `reaches`, with the letters of their text.
    fn letters_under(&self, table: &Item, reaches: &[Rect]) -> Vec<Cell> {
        if reaches.is_empty() {
            return Vec::new();
        }
        let placed = self.sheet.placement(&table.path);
        let Some((placement, laid)) = placed.zip(fit_table(self.fitting, self.slide, &table.path)) else {
            return Vec::new();
        };
        let Some(own) = placement.frame.as_ref().map(|f| (f.width, f.height)) else {
            return Vec::new();
        };
        let rows = laid.table.rows.iter().enumerate();
        let places = rows.flat_map(|(row, cells)| (0..cells.cells.len()).map(move |column| (row, column)));
        let under = places.filter(|at| {
            let place = placement.rect_on_slide(laid.place_of(*at), (1.0, 1.0));
            place.is_some_and(|place| reaches.iter().any(|reach| meets(place, *reach, 0.0)))
        });
        let letters = under.filter_map(|at| {
            let fit = laid.cell_fit(at, own)?;
            let lines: Vec<Letters> = lines(&fit, &placement, self.fitting)
                .iter()
                .map(|l| l.letters)
                .collect();
            (!lines.is_empty()).then_some((at, lines))
        });
        letters.collect()
    }
}
