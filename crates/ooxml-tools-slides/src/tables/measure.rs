//! Owns: `ppt_add_table`'s measure form (pptx-agent 0.1's `_measure` and `measure_table`):
//! the table built as the add builds it ([`super::add_table::build`]), on a scratch edit of
//! the deck that is never committed, at the box's width (or `widths`') with its rows stored 0
//! tall, each row's height its text needs as PowerPoint draws it; the rows split into pages of
//! the box's height (the slide's content area where it gives none), the header row repeated
//! atop each ([`paginate`]); stated in points.
//!
//! A layout's or master's table is measured in 0.1 on a slide built on it, which waits for
//! T5's `ppt_add_slide`: refused as not supported until then.
//!
//! Must not: change the deck (the scratch edit is dropped), or lay text out
//! (ooxml-slides-layout's).

use super::add_table::{build, given, on_a_template, Built, Spec};
use super::default_size::said;
use crate::args::AddTable;
use crate::call::DeckCall;
use crate::checks::table_text_heights;
use crate::edit::Working;
use crate::read::describe::slide_content_area;
use crate::read::sheet::pt;
use ooxml_base::pyfmt::repr_float;
use ooxml_base::Cancel;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{SeenIds, Sheet};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::ops::Range;
use std::sync::Arc;

/// How far past a page a table may run and still fit it, EMU (0.1's `_TOLERANCE`).
const TOLERANCE: i64 = 1270;

/// `ppt_add_table` with `measure`: the table measured; nothing added.
///
/// # Errors
/// The call refused as 0.1 refuses it; a layout's or master's table as not supported yet.
pub fn measure_table(args: &AddTable, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let spec = given(args, call)?;
    if spec.widths.is_none() && args.box_.as_ref().is_some_and(|b| b.w <= 0.0) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "measuring needs a width over 0, or widths",
            WayOut::one(Value::from(100)),
        )
        .at("box.w"));
    }
    let Sheet::Slide(_) = spec.host.sheet else {
        let kind = if matches!(spec.host.sheet, Sheet::Layout(_)) {
            "layout"
        } else {
            "master"
        };
        if args.box_.as_ref().is_none_or(|b| b.h <= 0.0) {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("a {kind} has no content area: give the page height as h"),
                WayOut::one(Value::from(100)),
            )
            .at("box.h"));
        }
        return Err(on_a_template(&spec.host));
    };
    let Measured {
        heights,
        page_height,
        default_size,
        ..
    } = measured_heights(&spec, call)?;
    let mut done = measured(
        &heights,
        page_height,
        (spec.rows, spec.columns),
        usize::from(spec.header()),
    );
    done.summary.push_str(&said(default_size));
    Ok(done)
}

/// The rows of the table `spec` (on a slide) as tall as their text needs, built on a scratch
/// edit at the slide's corner, as wide as asked, its rows stored 0 tall; the page height (the
/// box's, else the slide's content area's) and the rows split into pages under the header.
///
/// # Errors
/// As [`build`]; a slide the deck does not have, as an internal error.
pub(super) fn measured_heights(spec: &Spec, call: &DeckCall<'_>) -> Result<Measured, ToolError> {
    let Sheet::Slide(slide) = spec.host.sheet else {
        return Err(ToolError::internal(
            "measured on a template",
            "tools-slides:measure_table",
        ));
    };
    let mut spec = spec.clone();
    let deck = call.deck;
    let page_height = if spec.frame.cy > 0 {
        spec.frame.cy
    } else {
        let entry = deck
            .slide(slide)
            .ok_or_else(|| ToolError::internal(format!("no slide {slide}"), "tools-slides:measure_table"))?;
        slide_content_area(deck, entry)
            .map_err(|e| ToolError::internal(e.to_string(), "tools-slides:measure_table"))?
            .3
    };
    // built at the slide's corner, as wide as asked, its rows stored 0 tall
    let width = spec.widths.as_ref().map_or(spec.frame.cx, |w| w.iter().sum());
    spec.frame.x = 0;
    spec.frame.y = 0;
    spec.frame.cx = width;
    spec.frame.cy = 0;
    let mut working = Working::new(
        deck.clone(),
        SeenIds::opened(deck.package().clone()),
        Arc::clone(call.office),
    );
    let language = default_language(deck.package(), deck.presentation(), Some(call.language));
    let Built { found, default_size } = build(&mut working, &spec, &spec.host, &language)?;
    let address = spec.host.address(&found.local);
    let heights =
        table_text_heights(&working.deck_now()?, &address, call.measuring()).unwrap_or_else(|| vec![0; spec.rows]);
    let pages = paginate(&heights, page_height, usize::from(spec.header()));
    Ok(Measured {
        heights,
        page_height,
        pages,
        default_size,
    })
}

/// A table measured ([`measured_heights`]).
pub(super) struct Measured {
    /// Each row's height, EMU.
    pub heights: Vec<i64>,
    /// A page's height, EMU.
    pub page_height: i64,
    /// The rows below the header, page by page.
    pub pages: Vec<Range<usize>>,
    /// Its text's size where the deck's default gives it, hundredths of a point.
    pub default_size: Option<u32>,
}

/// The reply of a table `rows` by `columns` whose rows are `heights` EMU tall, split into pages
/// of `page_height` EMU under its `header_rows` header rows (one, or none for a source's rows
/// placed without a header; 0.1's `measure_table` and its summary).
fn measured(heights: &[i64], page_height: i64, (rows, columns): (usize, usize), header_rows: usize) -> Done {
    let pages = paginate(heights, page_height, header_rows);
    let header: i64 = heights.iter().take(header_rows).sum();
    let height: i64 = heights.iter().sum();
    let fits = height <= page_height + TOLERANCE;
    let first = header_rows;
    let rows_of = |page: &Range<usize>| format!("{}-{}", page.start - first + 1, page.end - first);
    let listed: Vec<Value> = pages
        .iter()
        .map(|page| json!({"rows": rows_of(page), "h": pt(header + heights.get(page.clone()).unwrap_or_default().iter().sum::<i64>())}))
        .collect();
    let mut data = Map::new();
    data.insert("heights".into(), heights.iter().map(|h| pt(*h)).collect());
    data.insert("height".into(), pt(height));
    data.insert("page_height".into(), pt(page_height));
    data.insert("fits".into(), Value::from(fits));
    data.insert(
        "header".into(),
        heights
            .first()
            .filter(|_| header_rows > 0)
            .map_or(Value::Null, |h| pt(*h)),
    );
    data.insert("pages".into(), Value::from(listed));
    let too_tall = too_tall(heights, page_height, header_rows);
    if !too_tall.is_empty() {
        data.insert("too_tall".into(), json!(too_tall));
    }
    let spread: Vec<String> = pages.iter().take(10).map(rows_of).collect();
    let shown = |emu: i64| repr_float(pt(emu).as_f64().unwrap_or_default());
    let summary = format!(
        "Measured a {}x{} table, nothing added: {} pt tall; {}",
        rows,
        columns,
        shown(height),
        if fits {
            "it fits".to_owned()
        } else {
            format!(
                "{} page(s) of {} pt{}: rows {}",
                pages.len(),
                shown(page_height),
                if header_rows > 0 {
                    " with the header repeated"
                } else {
                    ""
                },
                spread.join(", ")
            )
        }
    );
    let mut done = Done::new(summary);
    done.data = Some(Value::Object(data).into());
    done
}

/// The rows below the header too tall for a page under it, numbered from 1 below the header
/// (0.1's `too_tall`).
pub(super) fn too_tall(heights: &[i64], page_height: i64, header_rows: usize) -> Vec<usize> {
    let header: i64 = heights.iter().take(header_rows).sum();
    (header_rows..heights.len())
        .filter(|row| heights.get(*row).is_some_and(|h| header + h > page_height + TOLERANCE))
        .map(|row| row - header_rows + 1)
        .collect()
}

/// A table's rows split into pages of `page_height` EMU, the first `header_rows` repeated atop
/// each (0.1's `paginate`): each page's other rows, filled in order until the next would run
/// past the page; a row too tall for a page under the header gets one of its own. None for a
/// table with no rows below its header.
#[must_use]
pub(crate) fn paginate(heights: &[i64], page_height: i64, header_rows: usize) -> Vec<Range<usize>> {
    let header: i64 = heights.iter().take(header_rows).sum();
    let mut pages = Vec::new();
    let (mut start, mut y) = (header_rows, header);
    for (row, height) in heights.iter().enumerate().skip(header_rows) {
        if row > start && y + height > page_height + TOLERANCE {
            pages.push(start..row);
            start = row;
            y = header;
        }
        y += height;
    }
    if start < heights.len() {
        pages.push(start..heights.len());
    }
    pages
}
