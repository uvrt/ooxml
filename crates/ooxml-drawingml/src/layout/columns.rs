//! Owns: how the lines of a body are shared out among its columns (`powerpoint/observations/
//! text-columns*.json`; [`super::ColumnFlow::Balanced`]).
//!
//! Must not: place a column, or lay a line out.

use super::{Column, LaidLine};

/// How far past a column's room its last line may go, px: what a sum of heights is rounded by.
const ROUNDING: f64 = 1e-6;

/// A line's top below the first line's, the text's height past the last.
pub(super) fn line_top(whole: &Column, i: usize) -> f64 {
    let first = whole.lines.first().map_or(0.0, LaidLine::top);
    whole.lines.get(i).map_or(whole.text_height, |l| l.top() - first)
}

/// The lines each of `count` columns takes from `whole`, a column `available` px high: as
/// many as fit, or its even share where they overflow, the last column the rest.
pub(super) fn shares(whole: &Column, available: f64, count: usize) -> Vec<std::ops::Range<usize>> {
    let total = whole.lines.len();
    let target = total.div_ceil(count.max(1));
    let mut out = Vec::new();
    let mut first = 0;
    for c in 0..count {
        if first >= total {
            break;
        }
        let fit = (first..total)
            .take_while(|&j| line_top(whole, j + 1) - line_top(whole, first) <= available + ROUNDING)
            .count();
        let end = if c + 1 == count {
            total
        } else {
            (first + fit.max(target)).min(total)
        };
        out.push(first..end);
        first = end;
    }
    out
}
