//! The text after right, centre and decimal tabs, and the line it wraps on, as Word draws
//! them (lane p5-w11: probe `crates/ooxml-oracle/word/probes/tab_stops_probe.py`,
//! `word/observations/tab-stops-word.json`). A pulling stop's text ends at, centres on or
//! puts its decimal separator at the stop, and the pen leaves it there: a tab after it goes
//! to the next stop past where the text ends -- the hanging indent's own stop when the text
//! ends before it -- and the line wraps from there.
//!
//! Each case must break into Word's lines, each line's text the same and every character's
//! pen within a layout px of Word's. The documents are the probe's own (`--freeze`), in
//! `tests/data/word-probes/tab_stops_probe/<case>.docx`.

use super::glyphs::laid_glyphs;
use super::{lay_out, observations_at, probe};
use serde_json::Value;

/// One layout px, pt.
const LAYOUT_PX: f64 = 0.24;
/// The column's left edge, device px (72 pt at 300 dpi).
const COLUMN_LEFT: f64 = 300.0;

/// The cases the layout does not lay out as Word, each with why; strictly: one the layout
/// lays out as Word fails.
const KNOWN_DIFFERENCES: [(&str, &str); 2] = [
    (
        "left_past_14",
        "below mode 15 Word lets the text after a left stop past the right margin run on past it (to about \
         1,550 pt here) before it wraps; the layout never wraps it",
    ),
    (
        "right_past_14",
        "below mode 15 Word lets the text after a right stop past the right margin run on past it (to about \
         1,550 pt here) before it wraps; the layout wraps it at the margin",
    ),
];

/// A line: its text without white space and each character's pen, pt from the column's left.
type Drawn = (String, Vec<f64>);

/// The first page's lines the layout draws of a case's document.
fn ours(case: &str) -> Vec<Drawn> {
    let laid = lay_out(case, probe("tab_stops_probe", case));
    let mut glyphs: Vec<_> = laid_glyphs(&laid.pages).into_iter().filter(|g| g.page == 0).collect();
    glyphs.sort_by(|a, b| a.line_y.total_cmp(&b.line_y).then(a.x.total_cmp(&b.x)));
    let mut lines: Vec<(f64, Drawn)> = Vec::new();
    for g in glyphs {
        let pen = (g.x - COLUMN_LEFT) * 72.0 / 300.0;
        match lines.last_mut() {
            Some((y, (text, pens))) if (*y - g.line_y).abs() < 1e-6 => {
                text.push(g.ch);
                pens.push(pen);
            }
            _ => lines.push((g.line_y, (g.ch.to_string(), vec![pen]))),
        }
    }
    lines.into_iter().map(|(_, d)| d).collect()
}

fn word(recorded: &Value, case: &str) -> Vec<Drawn> {
    recorded["lines"]
        .as_array()
        .unwrap_or_else(|| panic!("{case}: no lines recorded"))
        .iter()
        .map(|line| {
            let text = line["text"].as_str().unwrap_or_default().to_owned();
            let pens = line["pens"]
                .as_str()
                .unwrap_or_else(|| panic!("{case}: no pens"))
                .split(' ')
                .map(|pen| pen.parse().unwrap_or_else(|e| panic!("{case}: pen {pen}: {e}")))
                .collect();
            (text, pens)
        })
        .collect()
}

/// How `ours` differs from Word's, or `None` where it agrees.
fn difference(ours: &[Drawn], words: &[Drawn]) -> Option<String> {
    if ours.len() != words.len() {
        return Some(format!(
            "{} lines, Word {}: ours {:?}, Word's {:?}",
            ours.len(),
            words.len(),
            ours.iter().map(|l| &l.0).collect::<Vec<_>>(),
            words.iter().map(|l| &l.0).collect::<Vec<_>>()
        ));
    }
    for (k, ((text, pens), (word_text, word_pens))) in ours.iter().zip(words).enumerate() {
        if text != word_text {
            return Some(format!("line {k}: {text:?}, Word {word_text:?}"));
        }
        if let Some((at, (a, b))) = pens
            .iter()
            .zip(word_pens)
            .enumerate()
            .find(|(_, (a, b))| (*a - *b).abs() > LAYOUT_PX + 1e-9)
        {
            return Some(format!("line {k} character {at}: pen {a:.3} pt, Word {b:.3} pt"));
        }
    }
    None
}

#[test]
fn text_after_tabs_is_placed_and_wrapped_as_word_does() {
    let observed = observations_at("tab-stops-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 20, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    for (case, recorded) in cases {
        let differs = difference(&ours(case), &word(recorded, case));
        match (KNOWN_DIFFERENCES.iter().find(|(name, _)| name == case), differs) {
            (Some((_, why)), None) => problems.push(format!("{case}: a known difference ({why}) laid out as Word")),
            (None, Some(how)) => problems.push(format!("{case}: {how}")),
            _ => {}
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
