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
//! picture's see-through parts are not known.
//!
//! Must not: judge what a table itself lies over.

use super::meet::area_in;
use super::template::{lines, SQUARES};
use super::{around, meets, through, Forms, Letters, LINE_SEEN};
use crate::checks::{Overlap, CROSSING};
use crate::fit::{fit_table, Fitting};
use crate::items::{Item, Rect};
use crate::resolve::geometry::Point;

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
    pub fn over_cells(&self, fitting: &Fitting<'_>) -> Vec<OverCells> {
        let tables = self.items.iter().filter(|item| item.has_cells());
        tables.flat_map(|table| self.over_table(table, fitting)).collect()
    }

    fn over_table(&self, table: &Item, fitting: &Fitting<'_>) -> Vec<OverCells> {
        let mut front = self.near(table.bounds);
        front.retain(|(_, item, _)| item.order > table.order);
        let reaches: Vec<Rect> = front.iter().map(|(at, item, _)| self.reach(*at, item)).collect();
        let cells = self.letters_under(table, &reaches, fitting);
        let mut out = Vec::new();
        for (n, ((at, item, element), reach)) in front.iter().zip(&reaches).enumerate() {
            let under = |line: &&Letters| meets(around(line.iter()), *reach, 0.0);
            if !cells.iter().any(|(_, lines)| lines.iter().any(|line| under(&line))) {
                continue;
            }
            let seen = |p: Point| !front.iter().take(n).any(|(at, item, _)| self.covers(*at, item, p));
            let over = self.over((*at, item, element), false, fitting);
            let told = |detail: Overlap, least: f64, amount: &dyn Fn(&Letters) -> f64| {
                let of = |lines: &[Letters]| lines.iter().filter(under).map(amount).sum::<f64>();
                let hit = cells.iter().map(|(cell, lines)| (*cell, of(lines)));
                let hit: Vec<((usize, usize), f64)> = hit.filter(|(_, amount)| *amount > least).collect();
                (!hit.is_empty()).then(|| OverCells {
                    detail,
                    shape: item.path.clone(),
                    table: table.path.clone(),
                    amount: hit.iter().map(|(_, amount)| amount).sum::<f64>().round_ties_even() as i64,
                    cells: hit.iter().map(|(cell, _)| *cell).collect(),
                })
            };
            let covered = |line: &Letters| area_in(line, SQUARES, &|p| over.at(p) && seen(p));
            let outline = || {
                let form = self.form(*at).filter(|form| !form.strokes.is_empty())?;
                let grown = (form.width / 2.0 - CROSSING).max(0.0);
                let shows = |p: Point, on: Point| seen(on) && self.stands_out(Some(&form.ink), LINE_SEEN, item, p);
                told(Overlap::Line, CROSSING, &|line| {
                    through(&form.strokes, &[*line], grown, &shows)
                })
            };
            out.extend(told(Overlap::Text, 0.0, &covered).or_else(outline));
        }
        out
    }

    /// The box around all that the shape `item`, at `at` among them, draws.
    fn reach(&self, at: usize, item: &Item) -> Rect {
        let form = self.form(at).map(|form| form.around);
        let rects = [Some(item.bounds), item.ink, form];
        let corners: Vec<Point> = rects.iter().flatten().flat_map(|r| [(r.0, r.1), (r.2, r.3)]).collect();
        around(corners.iter())
    }

    /// The cells of `table` that lie under one of `reaches`, with the letters of their text.
    fn letters_under(&self, table: &Item, reaches: &[Rect], fitting: &Fitting<'_>) -> Vec<Cell> {
        if reaches.is_empty() {
            return Vec::new();
        }
        let placed = self.sheet.placement(&table.path);
        let Some((placement, laid)) = placed.zip(fit_table(fitting, self.slide, &table.path)) else {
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
            let lines: Vec<Letters> = lines(&fit, &placement, fitting).iter().map(|l| l.letters).collect();
            (!lines.is_empty()).then_some((at, lines))
        });
        letters.collect()
    }
}
