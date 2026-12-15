//! Hidden paragraphs (`w:vanish` on a paragraph's mark, its runs or both) laid out as Word
//! lays them out when hidden text is not printed (lane p5-w3: probe
//! `crates/ooxml-oracle/word/probes/hidden_paragraphs_probe.py`,
//! `word/observations/hidden-paragraphs-word.json`). A paragraph whose mark and every run
//! are hidden takes no room -- no line, no spacing, no page break before, no break of its
//! runs -- while its list counts it, the paragraphs beside it read it for their contextual
//! spacing, and a cell's last paragraph stays an empty line; hidden runs before a shown mark
//! leave an empty line.
//!
//! Each case Word read as the probe's `word` rule must lay out glyph for glyph as its `word`
//! twin (nothing hidden, every hidden paragraph written out as that rule lays it out). The
//! documents are the probe's own (`--freeze`), in
//! `tests/data/word-probes/hidden_paragraphs_probe/<case>-<twin>.docx`.

use super::glyphs::{laid_glyphs, Glyph};
use super::{lay_out, observations_at, probe};

/// A glyph as the twins are held to each other: page, character, pen and baseline to
/// 1/100 px, size.
type Drawn = (usize, char, i64, i64, i64);

/// The cases the layout does not lay out as Word, each with why; strictly: where Word read
/// one as the `word` rule, the layout must still lay it out otherwise.
const KNOWN_DIFFERENCES: [(&str, &str); 4] = [
    (
        "mark_only",
        "Word joins visible runs before a hidden mark to the next paragraph's first line",
    ),
    (
        "spec_vanish",
        "Word joins visible runs before a w:specVanish mark to the next paragraph's first line",
    ),
    (
        "section_break",
        "Word starts no page at a hidden paragraph's section break; the layout keeps the paragraph",
    ),
    (
        "section_landscape",
        "Word starts no page at a hidden paragraph's section break; the layout keeps the paragraph",
    ),
];

/// Every glyph the layout draws of a case's twin ([`Drawn`]).
fn drawn(case: &str, twin: &str) -> Vec<Drawn> {
    let name = format!("{case}-{twin}");
    let laid = lay_out(&name, probe("hidden_paragraphs_probe", &name));
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    laid_glyphs(&laid.pages)
        .iter()
        .map(|g: &Glyph| (g.page, g.ch, hundredths(g.x), hundredths(g.y), hundredths(g.size_px)))
        .collect()
}

#[test]
fn hidden_paragraphs_lay_out_as_word_lays_them_out() {
    let observed = observations_at("hidden-paragraphs-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 27, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    let mut laid = 0;
    for (case, recorded) in cases {
        let read_as: Vec<&str> = recorded["read_as"]
            .as_array()
            .unwrap_or_else(|| panic!("{case}: no reading recorded"))
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        if let Some((_, why)) = KNOWN_DIFFERENCES.iter().find(|(name, _)| name == case) {
            // Strictly: one the layout now lays out as Word is no known difference.
            if read_as.contains(&"word") && drawn(case, "hidden") == drawn(case, "word") {
                problems.push(format!("{case}: a known difference ({why}) laid out as its word twin"));
            }
            continue;
        }
        if !read_as.contains(&"word") {
            problems.push(format!("{case}: Word read it as {read_as:?}, not the word rule"));
            continue;
        }
        laid += 1;
        if drawn(case, "hidden") != drawn(case, "word") {
            problems.push(format!("{case}: not laid out as its word twin"));
        }
    }
    assert!(laid >= 23, "{laid} cases laid out");
    assert!(problems.is_empty(), "{problems:#?}");
}
