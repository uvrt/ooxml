//! Owns: a table's rows past the slide's bottom, as `off_slide` states them ([`into`]), with the
//! `ppt_edit_table` call that makes a table only a little too tall end above it, where there is one ([`ends`];
//! decision off-slide-fix-2026-12-30).
//!
//! Must not: judge a row (`ooxml_slides_layout::checks` does), or try what the call would do.

use crate::read::describe::slide_content_area;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::checks::{Problem, RowsPast, SlideReport};
use ooxml_slides_layout::SheetContext;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub(super) const NOTE: &str = "rows_past: a table's rows grow to fit their text and PowerPoint cuts off what passes the slide's bottom; keep rows_fit rows and move the rest to a table on the next slide, or shorten the text; fix, where there is one, makes all rows fit, the text smaller if it must";
/// How many times the room it has a table can take and be told to end there: a fifth more is text about a
/// tenth too large. A table further past it has more rows, or more text, than its slide holds.
const LITTLE: f64 = 1.2;

/// Where tables past the slide's bottom can end, points down the slide, by their paths.
pub(super) type Ends = HashMap<Vec<usize>, f64>;

/// Where the tables of `report`, of the slide `entry`, that run past its bottom can end: at the bottom of its
/// content area, for one drawn upright and at most [`LITTLE`] too tall for that.
pub(super) fn ends(report: &SlideReport, (deck, entry): (&Deck, &SlideEntry), context: &SheetContext<'_>) -> Ends {
    let bottom = deck.size().1 as f64;
    let end = |problem: &Problem| {
        let Problem::OffSlide {
            path,
            past,
            rows: Some(_),
            ..
        } = problem
        else {
            return None;
        };
        let placement = context.placement(path).filter(|placement| !placement.turned())?;
        let (_, top, ..) = placement.rect_on_slide((0.0, 0.0, 0.0, 0.0), (1.0, 1.0))?;
        let (_, y, _, height) = slide_content_area(deck, entry).ok()?;
        let end = (y + height) as f64;
        let fits = bottom + *past as f64 - top <= (end - top) * LITTLE;
        fits.then(|| (path.clone(), (end / EMU_PER_POINT * 10.0).floor() / 10.0))
    };
    report.problems.iter().filter_map(end).collect()
}

/// The `rows` of a table past the slide's bottom in its `entry`, which names it (`shape`): which, how many end
/// above it, and the call that makes the last end at `end`.
pub(super) fn into(rows: &RowsPast, end: Option<&f64>, entry: &mut Map<String, Value>) {
    entry.insert("rows_past".into(), Value::from(vec![rows.first, rows.last]));
    entry.insert("rows_fit".into(), Value::from(rows.fit));
    if let Some(end) = end {
        let table = entry.get("shape").cloned().unwrap_or_default();
        let fix = json!({"tool": "ppt_edit_table", "target": table, "action": "fit_rows", "end": end});
        entry.insert("fix".into(), fix);
    }
}
