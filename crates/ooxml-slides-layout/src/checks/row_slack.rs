//! Owns: a slide's tables whose rows are stored taller than their text with uneven gaps
//! (pptx-agent 0.1's `fit.row_slack`): PowerPoint keeps a row's stored height, a minimum,
//! when its text gets shorter (measured, round 54), so rows copied from a sample keep its
//! height and a short text leaves a wider gap than a long one. The text's heights are the
//! table layout's (`fit_bodies_and_tables_with_text`, the rows laid out at height 0).
//!
//! Must not: say what a reply carries, or name a table by its id.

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
/// comparison).
#[must_use]
pub fn row_slack(tables: &[TableFit], slide: &ResolvedSlide) -> Vec<RowSlack> {
    let mut out = Vec::new();
    for fit in tables {
        if fit.layer != Layer::Slide {
            continue;
        }
        let (Some(look), Some(text)) = (table_at(&slide.elements, &fit.path), fit.text_heights.as_ref()) else {
            continue;
        };
        if text.len() != look.rows.len() {
            continue;
        }
        let text: Vec<f64> = text.iter().map(|h| h.round_ties_even().max(0.0)).collect();
        let stored: Vec<f64> = look.rows.iter().map(|r| r.height).collect();
        let slack: Vec<f64> = stored.iter().zip(&text).map(|(h, n)| (h - n).max(0.0)).collect();
        let body = match slack.split_first() {
            Some((_, rest)) if look.first_row && !rest.is_empty() => rest,
            _ => &slack[..],
        };
        let (Some(low), Some(high)) = (
            body.iter().copied().reduce(f64::min),
            body.iter().copied().reduce(f64::max),
        ) else {
            continue;
        };
        if high - low < SLACK {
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

/// The table whose frame is at `path` among `elements`, groups looked into.
fn table_at<'e>(elements: &'e [Element], path: &[usize]) -> Option<&'e TableLook> {
    elements.iter().find_map(|e| match &e.kind {
        Kind::Table(look) if e.path == path => Some(&**look),
        Kind::Group { children, .. } => table_at(children, path),
        _ => None,
    })
}
