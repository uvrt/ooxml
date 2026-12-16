//! Complex fields' cached results drawn as Word draws them (lane p5-w10: probe
//! `crates/ooxml-oracle/word/probes/field_results_probe.py`,
//! `word/observations/field-results-word.json`): a field whose instruction begins with a
//! letter or `=` draws its cached result; one whose instruction is empty or absent, or begins
//! with a digit or punctuation, draws nothing of it, and a paragraph mark inside that result
//! goes with it -- the text before the field joins the text after it (Word under the first
//! paragraph's properties but the last's space after; the layout under the last's: a known
//! difference).
//!
//! Each case must lay out glyph for glyph as the twin Word drew it like (no field at all: the
//! result kept as text, or dropped with the marks inside it). The documents are the probe's
//! own (`--freeze`), in `tests/data/word-probes/field_results_probe/<case>-<twin>.docx`.

use super::glyphs::{laid_glyphs, Glyph};
use super::{lay_out, observations_at, probe};

/// A glyph as the twins are held to each other: page, character, pen and baseline to
/// 1/100 px, size.
type Drawn = (usize, char, i64, i64, i64);

/// The twin a case is frozen with: the first of these Word matched (the probe's
/// `FROZEN_TWINS`).
const FROZEN_TWINS: [&str; 4] = ["undrawn", "undrawn_begin", "undrawn_mixed", "drawn"];

/// The cases the layout does not lay out as Word, each with why; strictly: one the layout
/// lays out as its twin fails.
const KNOWN_DIFFERENCES: [(&str, &str); 1] = [(
    "paragraphs_props",
    "Word lays the joined paragraph out under the first paragraph's properties but the last's space after; \
     the layout joins them as a deleted mark does, under the last paragraph's properties",
)];

/// Every glyph the layout draws of a case's document ([`Drawn`]).
fn drawn(case: &str, twin: &str) -> Vec<Drawn> {
    let name = format!("{case}-{twin}");
    let laid = lay_out(&name, probe("field_results_probe", &name));
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    laid_glyphs(&laid.pages)
        .iter()
        .map(|g: &Glyph| (g.page, g.ch, hundredths(g.x), hundredths(g.y), hundredths(g.size_px)))
        .collect()
}

#[test]
fn field_results_are_drawn_as_word_draws_them() {
    let observed = observations_at("field-results-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 45, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    let mut laid = 0;
    for (case, recorded) in cases {
        let read_as: Vec<&str> = recorded["read_as"]
            .as_array()
            .unwrap_or_else(|| panic!("{case}: no reading recorded"))
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        let Some(twin) = FROZEN_TWINS.iter().find(|t| read_as.contains(t)) else {
            problems.push(format!("{case}: Word drew it like no twin"));
            continue;
        };
        let same = drawn(case, "field") == drawn(case, twin);
        if let Some((_, why)) = KNOWN_DIFFERENCES.iter().find(|(name, _)| name == case) {
            if same {
                problems.push(format!(
                    "{case}: a known difference ({why}) laid out as its {twin} twin"
                ));
            }
            continue;
        }
        laid += 1;
        if !same {
            problems.push(format!("{case}: not laid out as its {twin} twin"));
        }
    }
    assert!(laid >= 44, "{laid} cases laid out");
    assert!(problems.is_empty(), "{problems:#?}");
}
