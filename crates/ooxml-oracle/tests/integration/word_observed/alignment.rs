//! Edges a few twips apart (`word_alignment_probe.py`, probe A1 of lane ph4-wf;
//! `word/observations/alignment-word.json`): where the layout draws each case's grey edge,
//! and each paragraph's first pen, against Word's PDF, within one layout px (0.24 pt): a
//! paragraph's shading, a one-cell table's cell shading, a floating rectangle, each offset
//! from case 0 by 0 to 40 twips. The near-miss floor of Word check's `misaligned` stands
//! on this agreement: an edge the layout draws within a layout px of Word's.

use super::{lay_out, observations_at, probe};
use ooxml_word_layout::Px;
use serde_json::Value;

/// One layout px, pt.
const LAYOUT_PX: f64 = 0.24;

fn pt(value: Px) -> f64 {
    let q = value.value();
    *q.numer() as f64 / *q.denom() as f64 * 72.0 / 300.0
}

/// Word's values of `key` for a document, in order.
fn word(recording: &Value, document: &str, key: &str) -> Vec<f64> {
    recording["cases"][document]["pdf"][key]
        .as_array()
        .unwrap_or_else(|| panic!("{document}: no {key}"))
        .iter()
        .map(|v| v.as_f64().or_else(|| v[0].as_f64()).unwrap_or(f64::NAN))
        .collect()
}

/// Where `ours` and Word's disagree by more than a layout px: `(case, ours, Word's)`.
fn disagreeing(ours: &[f64], words: &[f64]) -> Vec<(usize, f64, f64)> {
    assert_eq!(ours.len(), words.len(), "ours {ours:?}, Word's {words:?}");
    ours.iter()
        .zip(words)
        .enumerate()
        .filter(|(_, (a, b))| (*a - *b).abs() > LAYOUT_PX + 1e-9)
        .map(|(k, (a, b))| (k, *a, *b))
        .collect()
}

/// The left edges, top to bottom, of a page's rules of `kind`.
fn rule_edges(name: &str, kind: &str) -> Vec<f64> {
    let laid = lay_out(name, probe("word_alignment_probe", name));
    let mut rules: Vec<(Px, f64)> = laid.pages[0]
        .rules
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| (r.y, pt(r.x)))
        .collect();
    rules.sort_by_key(|a| a.0);
    rules.into_iter().map(|(_, x)| x).collect()
}

#[test]
fn paragraph_edges_and_pens_as_word_draws_them() {
    let recording = observations_at("alignment-word.json");
    let laid = lay_out("paragraphs", probe("word_alignment_probe", "paragraphs"));
    let mut pens: Vec<(Px, f64)> = laid.pages[0]
        .lines
        .iter()
        .filter_map(|line| {
            let span = line.spans.iter().find(|s| s.chars.first() == Some(&'C'))?;
            Some((line.top, pt(span.x(0)?)))
        })
        .collect();
    pens.sort_by_key(|a| a.0);
    let pens: Vec<f64> = pens.into_iter().map(|(_, x)| x).collect();
    assert_eq!(disagreeing(&pens, &word(&recording, "paragraphs", "pens")), []);
    let fills = rule_edges("paragraphs", "paragraph-shading");
    assert_eq!(disagreeing(&fills, &word(&recording, "paragraphs", "fills")), []);
}

#[test]
fn table_edges_as_word_draws_them() {
    let recording = observations_at("alignment-word.json");
    // Word fills a shaded cell twice: the cell, and its text's room; the cell is the wider.
    let words: Vec<f64> = recording["cases"]["tables"]["pdf"]["fills"]
        .as_array()
        .map(|fills| {
            fills
                .iter()
                .filter(|f| f[1].as_f64().unwrap_or(0.0) > 145.0)
                .filter_map(|f| f[0].as_f64())
                .collect()
        })
        .unwrap_or_default();
    let fills = rule_edges("tables", "cell-shading");
    assert_eq!(disagreeing(&fills, &words), []);
}

#[test]
fn floating_edges_as_word_draws_them() {
    let recording = observations_at("alignment-word.json");
    let laid = lay_out("floats", probe("word_alignment_probe", "floats"));
    let mut drawn: Vec<(Px, f64)> = laid.pages[0]
        .drawings
        .iter()
        .filter(|d| !d.inline)
        .map(|d| (d.y, pt(d.x)))
        .collect();
    drawn.sort_by_key(|a| a.0);
    let ours: Vec<f64> = drawn.into_iter().map(|(_, x)| x).collect();
    assert_eq!(disagreeing(&ours, &word(&recording, "floats", "fills")), []);
}
