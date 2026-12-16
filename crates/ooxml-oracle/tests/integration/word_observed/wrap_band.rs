//! Lines around a drawing text wraps top and bottom of (`wp:wrapTopAndBottom`), anchored in
//! a paragraph and positioned from it, laid out where Word puts them (lane p5-w9: probe
//! `crates/ooxml-oracle/word/probes/wrap_band_probe.py`, `word/observations/wrap-band-word.json`).
//! A line reaching into the band goes below it. A paragraph's first line reaches up through
//! the paragraph's own space before, and when it moves, that space goes below the band with
//! it. On a page of a document with a section of several columns, each drawing is placed
//! from the page laid out with the bands of the drawings above it, as on any other page.
//!
//! Each case's document is the probe's own (`--freeze`), in
//! `tests/data/word-probes/wrap_band_probe/<case>.docx`. Every line with text that the layout
//! draws is held to the baseline Word drew for it, taken from the first line's offset,
//! within [`SAME`].

use super::{lay_out, observations_at, probe};

/// Within this, in points, a line is where Word put it. Word's PDF rounds baselines; lines
/// that agree today differ by up to 0.15 pt.
const SAME: f64 = 0.2;

/// Each page's lines with text: page and top in points.
fn tops(case: &str) -> Vec<(usize, f64)> {
    let laid = lay_out(case, probe("wrap_band_probe", case));
    let points = |q: ooxml_base::Q| *q.numer() as f64 / *q.denom() as f64 * 72.0 / 300.0;
    laid.pages
        .iter()
        .enumerate()
        .flat_map(|(page, paint)| {
            paint
                .lines
                .iter()
                .filter(|l| l.spans.iter().any(|s| s.chars.iter().any(|c| !c.is_whitespace())))
                .map(move |l| (page, points(l.top.value())))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn lines_around_top_and_bottom_wraps_lay_out_where_word_puts_them() {
    let observed = observations_at("wrap-band-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 25, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    for (case, recorded) in cases {
        let word: Vec<(usize, f64)> = recorded["lines"]
            .as_array()
            .unwrap_or_else(|| panic!("{case}: no lines recorded"))
            .iter()
            .map(|l| (l[0].as_u64().unwrap_or(0) as usize, l[1].as_f64().unwrap_or(f64::NAN)))
            .collect();
        let ours = tops(case);
        if ours.len() != word.len() {
            problems.push(format!("{case}: {} lines, Word {}", ours.len(), word.len()));
            continue;
        }
        let ascent = word[0].1 - ours[0].1;
        for (k, (w, o)) in word.iter().zip(&ours).enumerate() {
            let off = w.1 - ascent - o.1;
            if w.0 != o.0 || off.abs() > SAME {
                problems.push(format!(
                    "{case}: line {k} on page {} at {:.2} pt, Word {:+.2} pt",
                    o.0, o.1, off
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
