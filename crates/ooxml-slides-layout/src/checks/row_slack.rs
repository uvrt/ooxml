//! Owns: a slide's tables whose rows are stored taller than their text with uneven gaps
//! (pptx-agent 0.1's `fit.row_slack`): PowerPoint keeps a row's stored height, a minimum,
//! when its text gets shorter (measured, round 54), so rows copied from a sample keep its
//! height and a short text leaves a wider gap than a long one. Rows made alike are none of those
//! ([`alike`]). The text's heights are the table layout's (`fit_bodies_and_tables`, the rows laid out at
//! height 0).
//!
//! Must not: say what a reply carries, or name a table by its id.

use super::TOLERANCE;
use crate::fit::TableFit;
use crate::resolve::{Element, Kind, Layer, ResolvedSlide, TableLook};

/// A row stored at least this much taller than its text is listed, EMU: a fifth of an 18 pt
/// line, well above the 0.4 pt a PowerPoint table inserted with 18 pt text keeps (0.1's
/// `SLACK`).
pub const SLACK: f64 = 4.0 * 12_700.0;

/// One table's rows stored taller than their text.
#[derive(Debug, Clone, PartialEq)]
pub struct RowSlack {
    /// The table's frame, by its index path in the slide's tree.
    pub path: Vec<usize>,
    /// Each row listed: `(row, stored, text)`, from 0, EMU.
    pub rows: Vec<(usize, f64, f64)>,
}

/// The tables of `tables` (as `slide` shows them) on the slide's own layer, groups looked
/// into, whose rows are stored taller than their text when that leaves gaps that differ from
/// row to row: each row stored at
/// least [`SLACK`] taller than its text needs; listed only when the body rows' slack
/// differs by [`SLACK`] or more (the header row, where the table has one, left out of that
/// comparison), and the rows are not [`alike`].
#[must_use]
pub fn row_slack(tables: &[TableFit], slide: &ResolvedSlide) -> Vec<RowSlack> {
    let mut out = Vec::new();
    for fit in tables {
        if fit.layer != Layer::Slide {
            continue;
        }
        let Some(look) = table_at(&slide.elements, &fit.path) else {
            continue;
        };
        let text: Vec<f64> = fit
            .text_heights()
            .iter()
            .map(|h| h.round_ties_even().max(0.0))
            .collect();
        let stored: Vec<f64> = look.rows.iter().map(|r| r.height).collect();
        let slack: Vec<f64> = stored.iter().zip(&text).map(|(h, n)| (h - n).max(0.0)).collect();
        let header = look.first_row && slack.len() > 1;
        let body = slack.get(usize::from(header)..).unwrap_or_default();
        let (Some(low), Some(high)) = (
            body.iter().copied().reduce(f64::min),
            body.iter().copied().reduce(f64::max),
        ) else {
            continue;
        };
        if high - low < SLACK || alike(&stored, &slack, header) {
            continue;
        }
        let rows: Vec<(usize, f64, f64)> = slack
            .iter()
            .enumerate()
            .filter(|(_, extra)| **extra >= SLACK)
            .filter_map(|(row, _)| Some((row, *stored.get(row)?, *text.get(row)?)))
            .collect();
        if !rows.is_empty() {
            out.push(RowSlack {
                path: fit.path.clone(),
                rows,
            });
        }
    }
    out
}

/// Whether rows stored `stored` tall, `slack` of it more than their texts need, are alike by design, as
/// `fit_rows` with an `end` makes them (decision table-end-2026-12-29): the header as tall as its text, the
/// others of one height, but for those whose text needs more. A row without room to spare that is as low as
/// that height or lower says otherwise: the tall ones were copied, or their text got shorter.
fn alike(stored: &[f64], slack: &[f64], header: bool) -> bool {
    if header && slack.first().is_some_and(|slack| *slack > TOLERANCE) {
        return false;
    }
    let body = stored.iter().zip(slack).skip(usize::from(header));
    let (spare, tight): (Vec<_>, Vec<_>) = body.partition(|(_, slack)| **slack > TOLERANCE);
    let Some((level, _)) = spare.first() else {
        return true;
    };
    let same = |(height, _): &(&f64, &f64)| (**height - **level).abs() <= TOLERANCE;
    spare.iter().all(same) && tight.iter().all(|(height, _)| **height > **level + TOLERANCE)
}

/// The table whose frame is at `path` among `elements`, groups looked into.
fn table_at<'e>(elements: &'e [Element], path: &[usize]) -> Option<&'e TableLook> {
    elements.iter().find_map(|e| match &e.kind {
        Kind::Table(look) if e.path == path => Some(&**look),
        Kind::Group { children, .. } => table_at(children, path),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether rows of so many points, each with the height its text needs, are alike.
    fn rows(rows: &[(f64, f64)], header: bool) -> bool {
        let stored: Vec<f64> = rows.iter().map(|(stored, _)| stored * 12_700.0).collect();
        let slack: Vec<f64> = rows
            .iter()
            .map(|(stored, text)| (stored - text).max(0.0) * 12_700.0)
            .collect();
        alike(&stored, &slack, header)
    }

    #[test]
    fn rows_of_one_height_are_a_design_but_for_copies_of_a_row() {
        // fit_rows with an end: a tight header, one height, and more where a text needs it
        assert!(rows(
            &[(21.6, 21.6), (64.8, 64.8), (55.9, 21.6), (55.9, 50.4), (55.9, 21.6)],
            true
        ));
        assert!(rows(&[(44.93, 21.6), (64.8, 64.8), (44.93, 21.6)], false));
        // copies of row 1, whose text is as tall as it: the others have gaps nobody asked for
        assert!(!rows(&[(19.2, 19.2), (64.2, 64.2), (64.2, 19.2), (64.2, 19.2)], true));
        // a row whose text needs more than that height, never fitted
        assert!(!rows(&[(28.8, 28.8), (40.0, 72.0), (40.0, 28.8)], true));
        // one tall row among low ones: its text was longer once
        assert!(!rows(&[(28.8, 28.8), (18.7, 28.8), (18.7, 28.8), (102.8, 93.6)], true));
        // a header with room to spare, and rows of two heights
        assert!(!rows(&[(62.0, 28.8), (70.0, 28.8), (70.0, 50.4)], true));
        assert!(!rows(&[(21.6, 21.6), (60.0, 21.6), (50.0, 21.6)], true));
    }
}
