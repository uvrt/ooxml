//! HTML-style autospacing (`w:beforeAutospacing`, `w:afterAutospacing`: 14 pt) in table
//! cells and beside them, laid out as Word spaces it (lane p5-w2: probe
//! `crates/ooxml-oracle/word/probes/cell_autospacing_probe.py`,
//! `word/observations/cell-autospacing-word.json`). Word gives a cell's first block's
//! autospaced space before and its last block's autospaced space after nothing, and keeps
//! 14 pt on every other autospaced side, beside nested tables and top-level tables too;
//! under `w:doNotUseHTMLParagraphAutoSpacing` the written spaces hold everywhere.
//!
//! Each case's autospaced document must lay out glyph for glyph as its twin of the rule
//! Word matched (every autospaced side written out as the space the rule gives it). The
//! documents are the probe's own (`--freeze`), in
//! `tests/data/word-probes/cell_autospacing_probe/<case>-<twin>.docx`.

use super::glyphs::{laid_glyphs, Glyph};
use super::{lay_out, observations_at, probe};

/// A glyph as the twins are held to each other: page, character, pen and baseline to
/// 1/100 px, size.
type Drawn = (usize, char, i64, i64, i64);

/// The rules the probe freezes a twin for, in its order (`FROZEN_RULES`).
const FROZEN_RULES: [&str; 3] = ["cell_edges_none", "written", "doc_first_none"];

/// Every glyph the layout draws of a case's twin ([`Drawn`]).
fn drawn(case: &str, twin: &str) -> Vec<Drawn> {
    let name = format!("{case}-{twin}");
    let laid = lay_out(&name, probe("cell_autospacing_probe", &name));
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    laid_glyphs(&laid.pages)
        .iter()
        .map(|g: &Glyph| (g.page, g.ch, hundredths(g.x), hundredths(g.y), hundredths(g.size_px)))
        .collect()
}

#[test]
fn autospacing_in_and_beside_cells_lays_out_as_word_spaces_it() {
    let observed = observations_at("cell-autospacing-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 15, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    for (case, recorded) in cases {
        let read_as: Vec<&str> = recorded["read_as"]
            .as_array()
            .unwrap_or_else(|| panic!("{case}: no reading recorded"))
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        let rule = FROZEN_RULES
            .iter()
            .find(|r| read_as.contains(r))
            .unwrap_or_else(|| panic!("{case}: Word read it as {read_as:?}"));
        if drawn(case, "auto") != drawn(case, rule) {
            problems.push(format!("{case}: not laid out as its {rule} twin"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
