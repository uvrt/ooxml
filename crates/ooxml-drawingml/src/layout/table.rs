//! Owns: a table's rows' heights as drawn ([`row_heights`]): `a:tr@h` is a minimum, and a row
//! grows to what its tallest single-row cell's text needs (its lines, paragraph spacing and
//! the cell's top and bottom margins), laid out as every other text body is
//! ([`super::sp_autofit_needed_telling`]); an empty cell still holds a line at its paragraph's end
//! size (ooxml-common's `shape._row_heights` and `_with_empty_lines`, measured on PowerPoint).
//! A cell spanning several rows, or merged into another, grows none. Measured for its text alone
//! ([`row_text_heights`]), a table also tells the words its cells break by character.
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

/// Each row's height, EMU, as `table` is drawn: its stated height, or what its tallest
/// single-row cell's text needs where that is more, laid out by `rules`.
pub fn row_heights(
    table: &Table,
    rules: LayoutRules,
    measure: &dyn DrawingMeasure,
    group_scale: (f64, f64),
) -> Vec<f64> {
    grown(
        table,
        table.rows.iter().map(|r| r.height).collect(),
        rules,
        measure,
        group_scale,
        None,
    )
}

/// Each row's height, EMU, its text needs, the stated height (a minimum) left out: the
/// height PowerPoint draws a row stored lower at (ooxml-common's `row_text_heights`, the
/// rows laid out at height 0); a row whose every cell spans rows needs 0. With them each cell
/// holding a word a line ends inside, those spanning rows too.
pub fn row_text_heights(
    table: &Table,
    rules: LayoutRules,
    measure: &dyn DrawingMeasure,
    group_scale: (f64, f64),
) -> (Vec<f64>, Vec<BrokenCell>) {
    let mut broken = Vec::new();
    let heights = vec![0.0; table.rows.len()];
    let heights = grown(table, heights, rules, measure, group_scale, Some(&mut broken));
    (heights, broken)
}

/// A table's cell holding words broken by character.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenCell {
    /// Its row, from 0.
    pub row: usize,
    /// Its place in the row, from 0.
    pub column: usize,
    /// Each word a line ends inside, once a line, with its paragraph's index.
    pub words: Vec<(usize, BrokenWord)>,
}

/// `heights`, each row's grown to what its tallest single-row cell's text needs where that
/// is more; the cells with broken words added to `broken` where given.
fn grown(
    table: &Table,
    mut heights: Vec<f64>,
    rules: LayoutRules,
    measure: &dyn DrawingMeasure,
    group_scale: (f64, f64),
    mut broken: Option<&mut Vec<BrokenCell>>,
) -> Vec<f64> {
    for (r, row) in table.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            let Some(body) = &cell.text else { continue };
            let grows = cell.row_span <= 1;
            if cell.h_merge || cell.v_merge || c >= table.columns.len() || !(grows || broken.is_some()) {
                continue;
            }
            let width = table.columns.get(c).copied().unwrap_or(0.0) * cell.grid_span.max(1) as f64;
            let height = heights.get(r).copied().unwrap_or(0.0);
            let mut words = Vec::new();
            let text = with_empty_lines(body);
            let required = needed(&text, width, height, rules, measure, group_scale, &mut words);
            if let (true, Some(required), Some(slot)) = (grows, required, heights.get_mut(r)) {
                *slot = required;
            }
            if let (false, Some(cells)) = (words.is_empty(), broken.as_deref_mut()) {
                cells.push(BrokenCell {
                    row: r,
                    column: c,
                    words,
                });
            }
        }
    }
    heights
}
