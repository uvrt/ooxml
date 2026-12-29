//! Owns: a table's rows' heights as drawn ([`TableNeeds`], [`row_heights`]): `a:tr@h` is a
//! minimum, and a row grows to what its cells' text needs (its lines, paragraph spacing and the
//! cell's top and bottom margins), laid out as every other text body is
//! ([`super::sp_autofit_needed_telling`]), a cell merged over columns as wide as they are together
//! and one over rows growing the last of them; an empty cell still holds a line at its
//! paragraph's end size (ooxml-common's `shape._row_heights` and `_with_empty_lines`, measured on
//! PowerPoint). With them the words its cells break by character.
//!
//! Must not: draw the table, or resolve its cells' text.

use super::{sp_autofit_needed_telling, LayoutRules};
use crate::drawable::{Paragraph, RunProperties, Table, TextBody, TextRun};
use crate::units::{emu_to_px, px_to_emu};
use ooxml_text::{BrokenWord, DrawingMeasure};
use std::borrow::Cow;

/// A zero-width run at a paragraph's end size: what an empty cell's line is measured with.
const EMPTY_LINE: &str = "\u{200b}";

/// `body` as its row's height is measured: unchanged when it holds text, else each (empty)
/// paragraph holding a zero-width run at its end-of-paragraph size.
fn with_empty_lines(body: &TextBody) -> Cow<'_, TextBody> {
    if body.paragraphs.iter().flat_map(|p| &p.runs).any(|r| !r.text.is_empty()) {
        return Cow::Borrowed(body);
    }
    let mut out = body.clone();
    out.paragraphs = body
        .paragraphs
        .iter()
        .map(|p| Paragraph {
            runs: vec![TextRun {
                text: EMPTY_LINE.into(),
                properties: p.end_properties.clone().unwrap_or_else(RunProperties::default),
            }],
            ..p.clone()
        })
        .collect();
    Cow::Owned(out)
}

/// The height, EMU in the table's own space, a cell `width` x `height` EMU needs for `text`,
/// where that is more; the table stands in a group scaled by `group_scale`, so the text is
/// measured at slide size and the height divided back (the painter's `sp_autofit_height`
/// for a frame with no geometry and no outline).
fn needed(
    text: &TextBody,
    width: f64,
    height: f64,
    rules: LayoutRules,
    measure: &dyn DrawingMeasure,
    group_scale: (f64, f64),
    broken: &mut Vec<(usize, BrokenWord)>,
) -> Option<f64> {
    let (sx, sy) = group_scale;
    let (width, height) = if (sx, sy) == (1.0, 1.0) || sx == 0.0 || sy == 0.0 {
        (width, height)
    } else {
        (width * sx, height * sy)
    };
    let required = sp_autofit_needed_telling(text, (emu_to_px(width), emu_to_px(height)), rules, measure, broken)?;
    let divisor = if sy == 0.0 { 1.0 } else { sy };
    Some(px_to_emu(required) / divisor)
}

/// What a cell's text needs.
#[derive(Debug, Clone, PartialEq)]
pub struct CellNeed {
    /// Its row, from 0.
    pub row: usize,
    /// Its place in the row, from 0.
    pub column: usize,
    /// How many rows it spans.
    pub rows: usize,
    /// The height its text needs with the cell's margins, EMU in the table's own space.
    pub height: f64,
    /// Each word a line ends inside, once a line, with its paragraph's index.
    pub words: Vec<(usize, BrokenWord)>,
}

/// What every cell's text of a table needs, and with it each row's height ([`heights`](Self::heights)):
/// the one place a row's height is decided, for drawing it, checking it and storing it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableNeeds {
    /// The cells that hold text (or an empty line), row by row; one merged into another is none.
    pub cells: Vec<CellNeed>,
}

/// A row's height, and the cell whose text it is as tall as (row and place in it, from 0);
/// `None` where it is as tall as stated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowHeight {
    /// EMU in the table's own space.
    pub height: f64,
    /// The cell.
    pub set_by: Option<(usize, usize)>,
}

impl TableNeeds {
    /// `table`'s, its text laid out by `rules`.
    #[must_use]
    pub fn of(table: &Table, rules: LayoutRules, measure: &dyn DrawingMeasure, group_scale: (f64, f64)) -> Self {
        let rows = table.rows.iter().enumerate();
        let places = rows.flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)));
        TableNeeds {
            cells: places
                .filter_map(|at| CellNeed::of(table, at, rules, measure, group_scale))
                .collect(),
        }
    }

    /// [`TableNeeds::of`] as far as its rows' [`heights`](Self::heights) depend on it, where `most` is
    /// what the same table with larger text needs: never less, as a line holds no less of a smaller text.
    /// Of the cells of one row only those that can be its tallest are laid out, the one that was tallest
    /// first.
    #[must_use]
    pub fn of_tallest(
        table: &Table,
        rules: LayoutRules,
        measure: &dyn DrawingMeasure,
        group_scale: (f64, f64),
        most: &TableNeeds,
    ) -> Self {
        let mut order: Vec<&CellNeed> = most.cells.iter().collect();
        order.sort_by(|a, b| b.height.total_cmp(&a.height));
        let mut tallest = vec![0.0_f64; table.rows.len()];
        let mut cells = Vec::new();
        for cell in order {
            let Some(row) = tallest.get_mut(cell.row) else {
                continue;
            };
            // (a cell over several rows counts against what they are together: it is always laid out)
            if cell.rows == 1 && cell.height <= *row {
                continue;
            }
            let need = CellNeed::of(table, (cell.row, cell.column), rules, measure, group_scale);
            if let Some(need) = need {
                if need.rows == 1 {
                    *row = row.max(need.height);
                }
                cells.push(need);
            }
        }
        cells.sort_by_key(|cell| (cell.row, cell.column));
        TableNeeds { cells }
    }

    /// Each row's height as PowerPoint draws it, the rows stated `stated` EMU tall (a minimum):
    /// a row grows to what its tallest cell of one row needs, then the last row a cell spans by
    /// what its rows together still lack, the cells that end first before those that end below
    /// them (`powerpoint/observations/table-row-heights.json`).
    #[must_use]
    pub fn heights(&self, stated: &[f64]) -> Vec<RowHeight> {
        let mut ending: Vec<Vec<&CellNeed>> = vec![Vec::new(); stated.len()];
        for cell in self.in_order() {
            if let Some(row) = ending.get_mut(cell.last(stated.len())) {
                row.push(cell);
            }
        }
        let mut out: Vec<RowHeight> = Vec::with_capacity(stated.len());
        for (&stated, cells) in stated.iter().zip(&ending) {
            let row = RowHeight::of(stated, cells.iter().copied(), &out);
            out.push(row);
        }
        out
    }

    /// The height row `row` of [`heights`](Self::heights) (`heights`, of its rows stated `stated`)
    /// has without the text of the cell that sets it.
    #[must_use]
    pub fn next(&self, row: usize, heights: &[RowHeight], stated: &[f64]) -> f64 {
        let set_by = heights.get(row).and_then(|h| h.set_by);
        let others = self
            .in_order()
            .filter(|c| c.last(stated.len()) == row && Some((c.row, c.column)) != set_by);
        RowHeight::of(
            stated.get(row).copied().unwrap_or_default(),
            others,
            heights.get(..row).unwrap_or_default(),
        )
        .height
    }

    /// Its cells as they take their room: those of one row before those over several.
    fn in_order(&self) -> impl Iterator<Item = &CellNeed> {
        let of = |spanning: bool| self.cells.iter().filter(move |c| (c.rows > 1) == spanning);
        of(false).chain(of(true))
    }
}

impl CellNeed {
    /// What the cell at `(row, column)` needs; `None` where another cell's merge covers it.
    fn of(
        table: &Table,
        (row, column): (usize, usize),
        rules: LayoutRules,
        measure: &dyn DrawingMeasure,
        group_scale: (f64, f64),
    ) -> Option<CellNeed> {
        let cell = table.rows.get(row)?.cells.get(column)?;
        let body = cell.text.as_ref()?;
        if cell.h_merge || cell.v_merge || column >= table.columns.len() {
            return None;
        }
        let width = table.cell_width(column, cell.grid_span);
        let mut words = Vec::new();
        let text = with_empty_lines(body);
        let rows = usize::try_from(cell.row_span).unwrap_or(1).max(1);
        // turned text runs along the stated height, and needs it
        let along = if text.properties.vert == "horz" {
            0.0
        } else {
            table.rows.iter().skip(row).take(rows).map(|row| row.height).sum()
        };
        let height = needed(&text, width, along, rules, measure, group_scale, &mut words);
        Some(CellNeed {
            row,
            column,
            rows,
            height: height.or((along > 0.0).then_some(along))?,
            words,
        })
    }

    /// The last row it stands in, in a table of `rows`.
    fn last(&self, rows: usize) -> usize {
        (self.row + self.rows).min(rows).saturating_sub(1)
    }
}

impl RowHeight {
    /// A row stated `stated` EMU tall in which `cells` end, the rows `above` it that tall.
    fn of<'c>(stated: f64, cells: impl Iterator<Item = &'c CellNeed>, above: &[RowHeight]) -> RowHeight {
        let mut row = RowHeight {
            height: stated,
            set_by: None,
        };
        for cell in cells {
            let above: f64 = above.get(cell.row..).unwrap_or_default().iter().map(|h| h.height).sum();
            if cell.height - above > row.height {
                row = RowHeight {
                    height: cell.height - above,
                    set_by: Some((cell.row, cell.column)),
                };
            }
        }
        row
    }
}

/// Each row's height, EMU, as `table` is drawn: [`TableNeeds::heights`] of its stated heights.
pub fn row_heights(
    table: &Table,
    rules: LayoutRules,
    measure: &dyn DrawingMeasure,
    group_scale: (f64, f64),
) -> Vec<f64> {
    let stated: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
    let needs = TableNeeds::of(table, rules, measure, group_scale);
    needs.heights(&stated).iter().map(|h| h.height).collect()
}
