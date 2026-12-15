//! Table rows at the page's foot laid out where Word lays them out (lane p5-w5: probe
//! `crates/ooxml-oracle/word/probes/row_split_probe.py`, `word/observations/row-split-word.json`):
//! a tall first, middle, last or header row split at the foot, `w:cantSplit`, `w:trHeight`
//! exact and at least, keeps and widow control in cells, a merge down, a section of two
//! columns, cell margins at the break, page and column breaks in a cell, and the spacing
//! the first line of a split row's part on the next page keeps.
//!
//! Every mark Word drew (a filler `F01`, a cell line `R1A01`, a wrapped paragraph's word
//! `W01`, a nested table's line `N1A01`) must be drawn by the layout on the same page, its
//! baseline as far below the first filler's as Word's top is below its (to [`SAME_TOP`]):
//! the marks are all one face and size. A case Word drew alike in every compatibility mode
//! is frozen once (mode 15); the documents are the probe's own (`--freeze`), in
//! `tests/data/word-probes/row_split_probe/<case>-<mode>.docx`.

use super::{lay_out, observations_at};
use ooxml_word_layout::paint::PagePaint;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Within this, in points, a mark is where Word drew it (the probe's `SAME_TOP`).
const SAME_TOP: f64 = 0.6;

/// The cases the layout does not lay out as Word, each with why; strictly: one that now
/// agrees fails too.
const KNOWN_DIFFERENCES: [(&str, &str); 2] = [
    (
        "nested",
        "Word splits a nested table at the foot between its rows; the layout moves the outer row",
    ),
    (
        "nested_tall_row",
        "Word splits a nested table's tall row at the foot; the layout moves the outer row",
    ),
];

/// Each mark's places in drawing order: `(page, top)`, the top in points below the first
/// filler's on the first page.
type Marks = BTreeMap<String, Vec<(usize, f64)>>;

/// Word's marks of a recorded case.
fn word_marks(recorded: &Value) -> Marks {
    let mut out: Marks = BTreeMap::new();
    let marks = recorded["marks"]
        .as_array()
        .unwrap_or_else(|| panic!("no marks recorded"));
    let mut origin = None;
    for mark in marks {
        let name = mark[0].as_str().unwrap_or_default().to_owned();
        let page = mark[1].as_u64().unwrap_or_default() as usize;
        let top = mark[3].as_f64().unwrap_or_default();
        if name == "F01" && origin.is_none() {
            origin = Some(top);
        }
        out.entry(name).or_default().push((page, top));
    }
    relative(out, origin)
}

fn relative(mut marks: Marks, origin: Option<f64>) -> Marks {
    let origin = origin.unwrap_or_else(|| panic!("no first filler drawn"));
    for places in marks.values_mut() {
        for (_, top) in places.iter_mut() {
            *top -= origin;
        }
    }
    marks
}

/// The mark starting at `chars[k]`, where one does: `F` and two digits, `R` or `N`, a
/// digit, a cell letter and two digits, or `W` and two digits -- not inside a word.
fn mark_at(chars: &[char], k: usize) -> Option<String> {
    if k > 0 && chars[k - 1].is_alphanumeric() {
        return None;
    }
    let digit = |i: usize| chars.get(k + i).is_some_and(char::is_ascii_digit);
    let len = match chars[k] {
        'F' | 'W' if digit(1) && digit(2) => 3,
        'R' | 'N' if digit(1) && chars.get(k + 2).is_some_and(|c| ('A'..='D').contains(c)) && digit(3) && digit(4) => 5,
        _ => return None,
    };
    if digit(len) {
        return None;
    }
    Some(chars[k..k + len].iter().collect())
}

/// The layout's marks: each painted line's, at its span's baseline.
fn laid_marks(pages: &[Arc<PagePaint>]) -> Marks {
    let mut out: Marks = BTreeMap::new();
    let mut origin = None;
    for (page, paint) in pages.iter().enumerate() {
        for line in paint.lines.iter().filter(|l| l.story.is_none()) {
            let mut chars = Vec::new();
            let mut ys = Vec::new();
            for span in &line.spans {
                chars.extend(span.chars.iter().copied());
                ys.extend(span.chars.iter().map(|_| span.y));
            }
            for (k, y) in ys.iter().enumerate() {
                if let Some(name) = mark_at(&chars, k) {
                    let top = *y as f64 * 72.0 / 300.0;
                    if name == "F01" && origin.is_none() {
                        origin = Some(top);
                    }
                    out.entry(name).or_default().push((page, top));
                }
            }
        }
    }
    relative(out, origin)
}

/// What of `laid` disagrees with `word`.
fn disagreements(word: &Marks, laid: &Marks) -> Vec<String> {
    let mut out = Vec::new();
    for (name, places) in word {
        let ours = laid.get(name).map(Vec::as_slice).unwrap_or_default();
        if ours.len() != places.len() {
            out.push(format!(
                "{name}: Word drew it {} times, the layout {}",
                places.len(),
                ours.len()
            ));
            continue;
        }
        for ((wp, wt), (op, ot)) in places.iter().zip(ours) {
            if wp != op || (wt - ot).abs() > SAME_TOP {
                out.push(format!(
                    "{name}: Word p{} {wt:.1} pt, the layout p{} {ot:.1} pt",
                    wp + 1,
                    op + 1
                ));
            }
        }
    }
    out
}

/// The frozen document of `case` in `mode`, where it was frozen.
fn frozen(case: &str, mode: &str) -> Option<Vec<u8>> {
    let path = format!(
        "{}/tests/data/word-probes/row_split_probe/{case}-{mode}.docx",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).ok()
}

#[test]
fn rows_at_the_page_foot_split_as_word_splits_them() {
    let observed = observations_at("row-split-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 130, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    let mut laid = 0;
    for (key, recorded) in cases {
        let (case, mode) = key.rsplit_once('-').unwrap_or_else(|| panic!("{key}: no mode"));
        let word = word_marks(recorded);
        let Some(data) = frozen(case, mode) else {
            // Frozen once: Word drew it as in mode 15.
            let first = word_marks(&cases[&format!("{case}-15")]);
            let differ = disagreements(&first, &word);
            if !differ.is_empty() {
                problems.push(format!(
                    "{key}: not frozen, yet Word drew it otherwise than in mode 15: {differ:?}"
                ));
            }
            continue;
        };
        let differ = disagreements(&word, &laid_marks(&lay_out(key, data).pages));
        if let Some((_, why)) = KNOWN_DIFFERENCES.iter().find(|(name, _)| *name == case) {
            if differ.is_empty() {
                problems.push(format!("{key}: a known difference ({why}) laid out as Word"));
            }
            continue;
        }
        laid += 1;
        if !differ.is_empty() {
            problems.push(format!("{key}: {:?}", &differ[..differ.len().min(4)]));
        }
    }
    assert!(laid >= 45, "{laid} documents laid out");
    assert!(problems.is_empty(), "{problems:#?}");
}
