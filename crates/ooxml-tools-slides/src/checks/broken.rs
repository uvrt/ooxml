//! Owns: words cut in two for want of width as the checks state them (`broken_word`, decision
//! broken-word-fact-2026-12-26): which a call's checks tell, by what it wrote, and each word's entry.
//!
//! Must not: judge which words are cut (`ooxml_slides_layout::fit` does).

use super::pt;
use ooxml_slides_layout::checks::SlideReport;
use ooxml_slides_layout::fit::Broken;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const BROKEN_WORD_NOTE: &str = "broken_word: a word too wide for its line is cut in two; make the box or the column at least over pt wider (turned text: taller), or the text smaller";
/// At most this many broken words in one result; `broken_word_total` counts them all.
const BROKEN_WORDS_LISTED: usize = 12;
/// At most this many characters of a broken word.
const BROKEN_WORD_SHOWN: usize = 60;

/// One word cut in two as a reply states it: the word as typed and how much wider, points, its box
/// must be.
fn broken_entry(broken: &Broken) -> Map<String, Value> {
    let mut word: String = broken.word.chars().take(BROKEN_WORD_SHOWN).collect();
    if word.len() < broken.word.len() {
        word.push('\u{2026}');
    }
    let mut out = Map::new();
    out.insert("word".into(), Value::from(word));
    out.insert("over".into(), pt(broken.over as f64));
    out
}

/// A shape's words cut in two, at most [`BROKEN_WORDS_LISTED`]; a last entry's `more` counts the rest.
pub(crate) fn broken_json(broken: &[Broken]) -> Value {
    let listed = broken.iter().take(BROKEN_WORDS_LISTED);
    let mut out: Vec<Value> = listed.map(|b| Value::Object(broken_entry(b))).collect();
    if broken.len() > BROKEN_WORDS_LISTED {
        out.push(json!({"more": broken.len() - BROKEN_WORDS_LISTED}));
    }
    Value::Array(out)
}

/// The words `report` finds cut in two, each with the address of its shape (by `ids`) or its cell.
pub(super) fn broken_words(report: &SlideReport, ids: &HashMap<Vec<usize>, String>) -> Vec<(String, Broken)> {
    let shapes = report
        .fits
        .iter()
        .filter_map(|(path, fit)| Some((ids.get(path)?.clone(), &fit.broken)));
    let cells = report
        .broken_cells
        .iter()
        .filter_map(|(path, (row, column), broken)| Some((format!("{}/cell{row},{column}", ids.get(path)?), broken)));
    shapes
        .chain(cells)
        .flat_map(|(at, broken)| broken.iter().map(move |b| (at.clone(), b.clone())))
        .collect()
}

/// Whether a call that wrote `wrote` may have cut a word at `at`, a shape's or a cell's address: it
/// made the slide, or wrote the shape, the cell or text in it; of a table whose cells it names, those
/// cells only.
pub(super) fn wrote_at(wrote: &[String], at: &str) -> bool {
    let within = |inner: &str, outer: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let shape = at.split('/').next().unwrap_or(at);
    let slide = at.split('.').next().unwrap_or(at);
    let wrote = || wrote.iter().map(|w| w.strip_prefix("s:").unwrap_or(w));
    let by_cell = wrote().any(|w| within(w, shape) && w.contains("/cell"));
    wrote().any(|w| w == slide || within(w, at) || (!by_cell && within(at, w)))
}

/// `broken_word` of `broken`, each word with its shape's or cell's address, in `out`: at most
/// [`BROKEN_WORDS_LISTED`], their total where there are more, and what it means; nothing of none.
pub(super) fn list(broken: &[(String, Broken)], out: &mut Map<String, Value>) {
    if broken.is_empty() {
        return;
    }
    let listed = broken.iter().take(BROKEN_WORDS_LISTED).map(|(at, broken)| {
        let mut entry = Map::new();
        entry.insert("shape".into(), Value::from(at.as_str()));
        entry.extend(broken_entry(broken));
        Value::Object(entry)
    });
    out.insert("broken_word".into(), Value::Array(listed.collect()));
    if broken.len() > BROKEN_WORDS_LISTED {
        out.insert("broken_word_total".into(), Value::from(broken.len()));
    }
    out.insert("broken_word_note".into(), Value::from(BROKEN_WORD_NOTE));
}
