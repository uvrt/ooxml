//! Owns: a DrawingML table's grid fitted to its frame as pptx-agent 0.1 fits it
//! (`_rescale_table`, what dragging the frame in PowerPoint does): its columns' widths or its
//! rows' heights spread over a new total in proportion to what they are, the rounding's
//! remainder given to the last ([`rescale`]).
//!
//! Must not: lay a row out (a row still grows to fit its text when it is drawn) or know the
//! frame that holds the table.

use ooxml_xml::owned::Owned;

/// Which of a table's sizes a frame's change rescales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Its columns' widths (`a:tblGrid/a:gridCol@w`): the frame's width.
    Columns,
    /// Its rows' heights (`a:tr@h`): the frame's height.
    Rows,
}

/// `table` (`a:tbl`) with its columns or rows spread over `total` EMU in proportion: their
/// sizes before and after; `None` where it has none, they add up to nothing, or to `total`
/// already.
pub fn rescale(table: &mut Owned, axis: Axis, total: i64) -> Option<(Vec<i64>, Vec<i64>)> {
    let (name, holder) = match axis {
        Axis::Columns => ("w", Some("tblGrid")),
        Axis::Rows => ("h", None),
    };
    let nodes: &mut Owned = match holder {
        Some(grid) => table.child(grid)?,
        None => table,
    };
    let tag = if axis == Axis::Columns { "gridCol" } else { "tr" };
    let places = nodes.places(tag);
    let current: Vec<i64> = places
        .iter()
        .map(|at| {
            nodes
                .read(*at)
                .and_then(|n| ooxml_xml::view::attr(&n, name).and_then(|v| v.trim().parse().ok()))
                .unwrap_or(0)
        })
        .collect();
    let sum: i64 = current.iter().sum();
    if places.is_empty() || sum <= 0 || sum == total {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "EMU products are far below 2^52"
    )]
    let mut scaled: Vec<i64> = current
        .iter()
        .map(|v| ((v * total) as f64 / sum as f64).round_ties_even() as i64)
        .collect();
    let remainder = total - scaled.iter().sum::<i64>();
    if let Some(last) = scaled.last_mut() {
        *last += remainder;
    }
    for (at, value) in places.iter().zip(&scaled) {
        if let Some(node) = nodes.at(*at) {
            node.set_attr(name, &(*value).max(0).to_string());
        }
    }
    Some((current, scaled))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn rows_take_a_new_height_in_proportion_and_the_last_the_remainder() {
        let row = |h: &str| Owned::named(Some("a"), "tr", None).with_attr("h", h);
        let mut table = Owned::named(Some("a"), "tbl", None).with(row("100")).with(row("200"));
        let (before, after) = rescale(&mut table, Axis::Rows, 1000).unwrap();
        assert_eq!((before, after), (vec![100, 200], vec![333, 667]));
        assert!(rescale(&mut table, Axis::Rows, 1000).is_none());
        assert!(rescale(&mut table, Axis::Columns, 1000).is_none());
    }
}
