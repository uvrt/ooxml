//! Owns: what a table call says that its call does not (`ooxml_tools::news`): the height a new
//! table takes and its rows', how far it runs past its box and its text where a source gave it
//! ([`added`]), the slides it goes on over ([`continued`]); of an edited table the rows its text
//! made taller or `fit_rows` set, and its frame's height where the rows changed it ([`edited`]).
//!
//! Must not: measure anything (the tools hand over what they measured), or tell a style, a flag,
//! a label or a text the call gave.

use super::add_table::{number, points, Spec};
use super::LISTED_ROWS;
use crate::read::sheet::pt;
use ooxml_tools::news::News;
use serde_json::{json, Value};

/// A new table of rows `heights` (EMU) in the box `spec` gives it, its answer's data `table`.
pub(super) fn added(spec: &Spec, heights: &[i64], table: &Value) -> News {
    let sourced = spec.from.is_some();
    let total = heights.iter().sum();
    let (taken, room) = (points(total), points(spec.frame.cy));
    let mut news = News::default();
    if sourced {
        news = news.of(table, &["rows", "columns"]);
    }
    if (taken - room).abs() > 0.01 {
        news = news.with("frame_h", pt(total));
    }
    let mut each = heights.iter().map(|h| pt(*h));
    let first = each.next().unwrap_or_default();
    news = if each.all(|h| h == first) {
        news.with("row_h", first)
    } else {
        let left_out = heights.len().saturating_sub(LISTED_ROWS);
        news.of(table, &["heights"])
            .with("rows_left_out", (left_out > 0).then_some(left_out))
    };
    if spec.frame.cy != 0 && taken > room + 0.01 {
        let over = number(ooxml_base::pyfmt::round2(taken - room));
        news = news.with(
            "note",
            format!("{over} pt past its box; continue: true goes on over the next slides"),
        );
    }
    if sourced {
        news = news.of(table, &["cells"]);
    }
    news.with("placed", spec.place())
}

/// A table continued over the slides `pages` (`created` lists none of the ids they name), its
/// answer's data `data`.
pub(super) fn continued(pages: &[Value], data: &Value) -> News {
    let page = |page: &Value| {
        let mut page = page.clone();
        if let Some(page) = page.as_object_mut() {
            page.shift_remove("from");
        }
        page
    };
    News::default()
        .with("pages", pages.iter().map(page).collect::<Vec<_>>())
        .of(data, &["too_tall"])
}

/// An edited table, its answer's data `data`: its frame `was` and `is` so many EMU high;
/// `sourced`: its cells' text came from a source.
pub(super) fn edited(data: &Value, (was, is): (i64, i64), sourced: bool) -> News {
    let changed = (was != is).then(|| json!({"from": pt(was), "to": pt(is)}));
    let news = News::default()
        .of(data, &["row_changes", "fit", "rows_left_out"])
        .with("frame_h", changed);
    if sourced {
        news.of(data, &["cells"])
    } else {
        news
    }
}
