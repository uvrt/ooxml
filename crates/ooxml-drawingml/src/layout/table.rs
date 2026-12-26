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
        let mut cells = Vec::new();
        for (r, row) in table.rows.iter().enumerate() {
            for (c, cell) in row.cells.iter().enumerate() {
                let Some(body) = &cell.text else { continue };
                if cell.h_merge || cell.v_merge || c >= table.columns.len() {
                    continue;
                }
                let width = table.cell_width(c, cell.grid_span);
                let mut words = Vec::new();
                let text = with_empty_lines(body);
                let rows = usize::try_from(cell.row_span).unwrap_or(1).max(1);
                // turned text runs along the stated height, and needs it
                let along = if text.properties.vert == "horz" {
                    0.0
                } else {
                    table.rows.iter().skip(r).take(rows).map(|row| row.height).sum()
                };
                let height = needed(&text, width, along, rules, measure, group_scale, &mut words);
                if let Some(height) = height.or((along > 0.0).then_some(along)) {
                    cells.push(CellNeed {
                        row: r,
                        column: c,
                        rows,
                        height,
                        words,
                    });
                }
            }
        }
        TableNeeds { cells }
    }

    /// Each row's height as PowerPoint draws it, the rows stated `stated` EMU tall (a minimum):
    /// a row grows to what its tallest cell of one row needs, then the last row a cell spans by
    /// what its rows together still lack, the cells that end first before those that end below
    /// them (`powerpoint/observations/table-row-heights.json`).
    #[must_use]
    pub fn heights(&self, stated: &[f64]) -> Vec<RowHeight> {
        let mut out: Vec<RowHeight> = Vec::with_capacity(stated.len());
        for (r, &stated_height) in stated.iter().enumerate() {
            let mut row = RowHeight {
                height: stated_height,
                set_by: None,
            };
            let last = |cell: &CellNeed| (cell.row + cell.rows).min(stated.len()) - 1;
            for spanning in [false, true] {
                for cell in self.cells.iter().filter(|c| (c.rows > 1) == spanning && last(c) == r) {
                    let above: f64 = out.get(cell.row..).unwrap_or_default().iter().map(|h| h.height).sum();
                    if cell.height - above > row.height {
                        row = RowHeight {
                            height: cell.height - above,
                            set_by: Some((cell.row, cell.column)),
                        };
                    }
                }
            }
            out.push(row);
        }
        out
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
