//! A measure written as a decimal number without a unit (`w:gridCol w:w="4514.5"`,
//! `w:sz w:val="21.0"`), laid out as Word reads it (lane p5-w1, probe D1:
//! `crates/ooxml-oracle/word/probes/decimal_measures_probe.py`,
//! `word/observations/decimal-measures-word.json`). Word drew every case's decimal document
//! as its twin with the integer toward zero; the layout must too, and where Word drew the
//! twin without the attribute apart, the layout must not read the decimal as absent.
//!
//! The documents are the probe's own (`--freeze`), in
//! `tests/data/word-probes/decimal_measures_probe/<case>-<twin>.docx`.

use super::glyphs::{laid_glyphs, Glyph};
use super::{lay_out, observations_at, probe};

/// A glyph as the twins are held to each other: page, character, pen and baseline to
/// 1/100 px, size.
type Drawn = (usize, char, i64, i64, i64);

/// Every glyph the layout draws of a case's twin ([`Drawn`]), and every rule's place (a
/// table's borders).
fn drawn(case: &str, twin: &str) -> (Vec<Drawn>, Vec<String>) {
    let name = format!("{case}-{twin}");
    let laid = lay_out(&name, probe("decimal_measures_probe", &name));
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    let glyphs = laid_glyphs(&laid.pages)
        .iter()
        .map(|g: &Glyph| (g.page, g.ch, hundredths(g.x), hundredths(g.y), hundredths(g.size_px)))
        .collect();
    let rules = laid
        .pages
        .iter()
        .enumerate()
        .flat_map(|(page, paint)| paint.rules.iter().map(move |r| format!("{page} {r:?}")))
        .collect();
    (glyphs, rules)
}

#[test]
fn a_decimal_measure_lays_out_as_word_reads_it() {
    let observed = observations_at("decimal-measures-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 19, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    for (case, recorded) in cases {
        let read_as: Vec<&str> = recorded["read_as"]
            .as_array()
            .unwrap_or_else(|| panic!("{case}: no reading recorded"))
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        // Word's reading: the integer toward zero, in every case
        assert!(read_as.contains(&"trunc"), "{case}: Word read it as {read_as:?}");
        let decimal = drawn(case, "decimal");
        if decimal != drawn(case, "trunc") {
            problems.push(format!("{case}: not laid out as its integer toward zero"));
        }
        let absent_apart = recorded["twins_apart_from_trunc"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t == "absent"));
        if absent_apart && decimal == drawn(case, "absent") {
            problems.push(format!("{case}: laid out as if the attribute were left out"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
