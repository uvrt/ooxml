//! What lies on top of what (lane fid-borders: probe
//! `crates/ooxml-oracle/word/probes/paint_order_probe.py`,
//! `word/observations/paint-order-word.json`): the shading and borders of tables nested up to
//! three deep, reaching out of their cells and floating in them, of cells of different fills,
//! of tables, rows and cells, and of paragraphs in cells, beside a drawing and over two
//! columns; and what of a nested table's text and pictures Word cuts or keeps. Word's page on
//! screen is recorded as areas of one colour; each at least [`WIDE`] both ways must show
//! that colour all over, but for its edges, in the page's PNG. The screen is followed where
//! Word's PDF differs from it (`pdf_differs`): the PDF does not cut a nested table at its
//! cell's sides.
//!
//! And the borders and shading of paragraphs in cells (lane fid-cellboxes: probe
//! `cell_boxes_probe.py`, `word/observations/cell-boxes-word.json`), recorded and held the
//! same way.

use super::{engine, observations_at, probe, CRATE};
use ooxml_raster::Fit;
use ooxml_word_pages::png::{sized::sized, PageRaster};
use ooxml_word_pages::DiskFonts;
use serde_json::Value;
use std::sync::Arc;
use tiny_skia::Pixmap;

/// The smallest area held, points: a thinner one may be an edge a device pixel off.
const WIDE: f64 = 1.5;

/// The pixels a point is drawn in: the rules' own, 300 to the inch.
const SCALE: f64 = 300.0 / 72.0;

/// Where a vertical line crosses a horizontal one Word draws the horizontal, across any
/// vertical line's width; the layout the vertical.
const CROSSINGS: &str = "Word draws the horizontal line where two cross";
/// The layout draws a nested table's text on past its cell.
const TEXT: &str = "Word cuts the text of a nested table at its cell's edge; its pictures it keeps whole";
/// The layout lets them overlap: where the tables stand, not what is painted over what.
const PLACED: &str = "Word puts a nested table below a floating one it has no room beside";
/// Not of the page, and not among the `handles`: it meets the margin.
const HANDLE: &str = "the handle Word's screen shows at the table's corner";
/// Beside a drawing Word makes the box as narrow as its lines.
const BESIDE: &str = "Word's paragraph box is as narrow as its lines beside a drawing";

/// What the layout does not paint as Word, in both modes or the one named: the case, how many areas show
/// another colour, and why.
const KNOWN: &[(&str, usize, &str)] = &[
    ("beside_drawing", 3, BESIDE),
    ("beside_drawing_only", 10, BESIDE),
    ("cell_borders", 2, CROSSINGS),
    ("content_past_cell", 3, TEXT),
    ("content_past_text_row", 1, TEXT),
    ("floating_over_line", 2, CROSSINGS),
    ("floating_over_nested", 32, PLACED),
    ("flush_bordered", 1, HANDLE),
    ("grid_double", 19, CROSSINGS),
    ("grid_thick", 3, CROSSINGS),
    ("into_cell_before", 2, CROSSINGS),
    ("into_next_cell", 3, CROSSINGS),
    ("one_shaded", 3, CROSSINGS),
    ("row_shading", 3, CROSSINGS),
    ("shaded_past_cell", 2, CROSSINGS),
    ("table_shading", 3, CROSSINGS),
    ("three_deep_grid", 3, CROSSINGS),
];

/// As [`KNOWN`], of `cell-boxes-word.json`.
const KNOWN_IN_CELLS: &[(&str, usize, &str)] = &[
    ("beside_float-14", 24, BESIDE),
    ("beside_float-15", 22, BESIDE),
    ("body_blank", 7, BLANK),
    ("body_blank@2", 3, BLANK),
    (
        "double",
        32,
        "a paragraph's double border is drawn as one line, in the body too",
    ),
    ("merged_split", 2, MERGED),
    ("merged_split@2", 5, MERGED),
    ("nested_cut", 1, HANDLE),
    (
        "split_spaced-15",
        11,
        "at a page's end mode 15 keeps the space after in the row",
    ),
    (
        "text_box",
        59,
        "a table in a text box is laid out from the page's left edge",
    ),
];
/// In a cell they are counted.
const BLANK: &str = "a body paragraph's box leaves out its blank lines at the start and at a page's end";
/// The cell's own shading, with or without paragraphs' boxes.
const MERGED: &str = "a cell merged down over two pages is shaded past the first's table and not on the second";

/// How far a letter's edge on Word's screen may be from the layout's, points.
const LETTERS: f64 = 1.0;

/// Every area of Word's page that shows another colour somewhere in `drawn`, but for the
/// handles the screen shows on the table the caret is in.
fn differing(recorded: &Value, drawn: &Pixmap, palette: &Value, slack: f64) -> Vec<String> {
    let handles = recorded["handles"].as_array().map_or(&[][..], Vec::as_slice);
    let screen = &recorded["screen"];
    let number = |v: &Value| v.as_f64().unwrap_or_default();
    let mut out = Vec::new();
    for band in screen.as_array().into_iter().flatten() {
        let (top, bottom) = (number(&band[0]), number(&band[1]));
        for run in band[2].as_array().into_iter().flatten() {
            let (left, right) = (number(&run[1]), number(&run[2]));
            if bottom - top < WIDE || right - left < WIDE {
                continue;
            }
            let (x, y) = ((left + right) / 2.0, (top + bottom) / 2.0);
            let near = |v: &Value, at: f64| (number(v) - at).abs() < 0.1;
            if handles.iter().any(|h| near(&h[0], x) && near(&h[1], y)) {
                continue;
            }
            let colour = palette[run[0].as_str().unwrap_or_default()].as_str();
            let want = colour.and_then(|c| u32::from_str_radix(c, 16).ok());
            let inner = |from: f64, to: f64| {
                let steps = (to - from - WIDE) as usize;
                (0..=steps).map(move |k| from + WIDE / 2.0 + k as f64)
            };
            let other = inner(top, bottom)
                .flat_map(|y| inner(left, right).map(move |x| (x, y)))
                .find_map(|(x, y)| {
                    let ours = |(dx, dy): (f64, f64)| {
                        let p = drawn.pixel(((x + dx) * SCALE) as u32, ((y + dy) * SCALE) as u32)?;
                        Some(u32::from_be_bytes([0, p.red(), p.green(), p.blue()]))
                    };
                    let near = [(0.0, 0.0), (-slack, 0.0), (slack, 0.0), (0.0, -slack), (0.0, slack)];
                    (!near.into_iter().any(|at| ours(at) == want))
                        .then(|| format!("{x:.0},{y:.0} {}/{:06X}", run[0], ours((0.0, 0.0)).unwrap_or_default()))
                });
            out.extend(other);
        }
    }
    out
}

#[test]
fn shading_and_borders_lie_as_word_paints_them() {
    held("paint-order-word.json", "paint_order_probe", KNOWN);
}

#[test]
fn a_cells_paragraphs_have_words_borders_and_shading() {
    held("cell-boxes-word.json", "cell_boxes_probe", KNOWN_IN_CELLS);
}

/// The pages of `probe_name`'s documents show the areas `observations` records, but for as
/// many as `known` says; `case@2` is a document's second page.
fn held(observations: &str, probe_name: &str, known: &[(&str, usize, &str)]) {
    let observed = observations_at(observations);
    let cases = observed["cases"].as_object().unwrap_or_else(|| panic!("no cases"));
    let faces = format!("{CRATE}/../../python/ooxml-fonts/src/ooxml_fonts/files");
    let raster = PageRaster::new(&DiskFonts, None, (&[], &[faces]), None);
    let mut problems = Vec::new();
    for (key, recorded) in cases {
        let case = key.replacen("-14", "", 1).replacen("-15", "", 1);
        let named = |name: &str| name == case || name == key;
        let known = known
            .iter()
            .find(|(name, ..)| named(name))
            .map_or(0, |(_, areas, _)| *areas);
        let (key, page) = key.split_once('@').map_or((key.as_str(), 0), |(key, _)| (key, 1));
        let mut engine = engine();
        let version = match engine.lay_out_bytes(Arc::from(probe(probe_name, key))) {
            Ok(Ok(version)) => version,
            other => panic!("{key}: not laid out: {:?}", other.err()),
        };
        let (svg, _) = engine
            .page_svg(&version, page)
            .unwrap_or_else(|| panic!("{key}: no page"));
        let paint = engine
            .paint(&version, page)
            .unwrap_or_else(|| panic!("{key}: not painted"));
        let drawn = sized(&svg, &paint.geometry.frame, (300.0 * SCALE) as i64)
            .ok_or_else(|| "no size".to_owned())
            .and_then(|(svg, _)| raster.png(&svg, Fit::Original, None).map_err(|e| e.to_string()))
            .and_then(|png| Pixmap::decode_png(&png).map_err(|e| e.to_string()))
            .unwrap_or_else(|e| panic!("{key}: {e}"));
        let slack = if key.starts_with("content_") { LETTERS } else { 0.0 };
        let found = differing(recorded, &drawn, &observed["palette"], slack);
        if found.len() != known {
            problems.push(format!(
                "{key} page {}: {} areas, {known} known: {}",
                page + 1,
                found.len(),
                found.join("; ")
            ));
        }
    }
    assert!(cases.len() >= 40, "{} cases", cases.len());
    assert!(problems.is_empty(), "{problems:#?}");
}
