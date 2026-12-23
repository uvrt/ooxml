//! Marks Word drew and the layout draws, by page and top (the probes `row_split_probe.py`
//! and `float_split_probe.py`): every mark Word drew (a filler `F01`, a cell line `R1A01`,
//! a wrapped paragraph's word `W01`, a nested table's line `N1A01`) must be drawn by the
//! layout on the same page, its baseline as far below the first filler's as Word's top is
//! below its (to [`SAME_TOP`]): the marks are all one face and size. A case Word drew alike
//! in every compatibility mode is frozen once (mode 15); the documents are the probe's own
//! (`--freeze`), in `tests/data/word-probes/<probe>/<case>-<mode>.docx`.

use super::{lay_out, observations_at};
use ooxml_word_layout::paint::PagePaint;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Within this, in points, a mark is where Word drew it (the probes' `SAME_TOP`).
const SAME_TOP: f64 = 0.6;

/// Within this, in points, a mark starts where Word drew it across: Word's is its ink's
/// left edge, the layout's its pen, a letter's bearing apart.
const SAME_LEFT: f64 = 1.5;

/// Each mark's places in drawing order: `(page, top, left)`, the top in points below the
/// first filler's on the first page, the left from the page's.
type Marks = BTreeMap<String, Vec<(usize, f64, f64)>>;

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
        let left = mark[2].as_f64().unwrap_or_default();
        let top = mark[3].as_f64().unwrap_or_default();
        if name == "F01" && origin.is_none() {
            origin = Some(top);
        }
        out.entry(name).or_default().push((page, top, left));
    }
    relative(out, origin)
}

fn relative(mut marks: Marks, origin: Option<f64>) -> Marks {
    let origin = origin.unwrap_or_else(|| panic!("no first filler drawn"));
    for places in marks.values_mut() {
        for (_, top, _) in places.iter_mut() {
            *top -= origin;
        }
    }
    marks
}

/// The mark starting at `chars[k]`, where one does: `F` and two digits, `R` or `N`, one
/// or two digits, a cell letter and two digits, or `W` and two digits -- not inside a word.
fn mark_at(chars: &[char], k: usize) -> Option<String> {
    if k > 0 && chars[k - 1].is_alphanumeric() {
        return None;
    }
    let digit = |i: usize| chars.get(k + i).is_some_and(char::is_ascii_digit);
    let len = match chars[k] {
        'F' | 'W' if digit(1) && digit(2) => 3,
        'R' | 'N' if digit(1) => {
            // One or two digits of row.
            let row = if digit(2) { 2 } else { 1 };
            let cell = chars.get(k + 1 + row).is_some_and(|c| ('A'..='D').contains(c));
            if !(cell && digit(row + 2) && digit(row + 3)) {
                return None;
            }
            row + 4
        }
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
                ys.extend(span.pens().map(|x| (span.y, x)));
            }
            for (k, (y, x)) in ys.iter().enumerate() {
                if let Some(name) = mark_at(&chars, k) {
                    let top = *y as f64 * 72.0 / 300.0;
                    if name == "F01" && origin.is_none() {
                        origin = Some(top);
                    }
                    let left = x.value();
                    let left = *left.numer() as f64 / *left.denom() as f64 * 72.0 / 300.0;
                    out.entry(name).or_default().push((page, top, left));
                }
            }
        }
    }
    relative(out, origin)
}

/// What of `laid` disagrees with `word`; `across`: where a mark starts across too.
fn disagreements(word: &Marks, laid: &Marks, across: bool) -> Vec<String> {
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
        for ((wp, wt, wl), (op, ot, ol)) in places.iter().zip(ours) {
            if wp != op || (wt - ot).abs() > SAME_TOP {
                out.push(format!(
                    "{name}: Word p{} {wt:.1} pt, the layout p{} {ot:.1} pt",
                    wp + 1,
                    op + 1
                ));
            } else if across && (wl - ol).abs() > SAME_LEFT {
                out.push(format!("{name}: Word {wl:.1} pt from the left, the layout {ol:.1} pt"));
            }
        }
    }
    out
}

/// The frozen document of `case` in `mode` of `probe`, where it was frozen.
fn frozen(probe: &str, case: &str, mode: &str) -> Option<Vec<u8>> {
    let path = format!(
        "{}/tests/data/word-probes/{probe}/{case}-{mode}.docx",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).ok()
}

/// What a probe's recorded cases come to against the layout.
pub struct Held {
    /// How many cases were recorded.
    pub cases: usize,
    /// How many frozen documents were laid out and held to Word (known differences not
    /// counted).
    pub laid: usize,
    /// Each known difference as it is today: the case, how many marks differ and the first.
    pub differ: Vec<String>,
    /// Each disagreement, and each known difference that now agrees.
    pub problems: Vec<String>,
}

/// Every case of `observations` (recorded by `probe`, its documents frozen under its name)
/// held to Word: a case frozen in a mode is laid out and its marks compared; one not frozen
/// must have been drawn by Word as in mode 15. `known`: the cases (or one in a
/// mode, `case-mode`) the layout does not lay out as Word, with why; strictly, one that agrees is a problem too.
pub fn hold(observations: &str, probe: &str, known: &[(&str, &str)]) -> Held {
    held(observations, probe, known, false)
}

/// [`hold`], each mark held to where Word starts it across too (to [`SAME_LEFT`]).
pub fn hold_across(observations: &str, probe: &str, known: &[(&str, &str)]) -> Held {
    held(observations, probe, known, true)
}

fn held(observations: &str, probe: &str, known: &[(&str, &str)], across: bool) -> Held {
    let observed = observations_at(observations);
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    let mut problems = Vec::new();
    let mut today = Vec::new();
    let mut laid = 0;
    for (key, recorded) in cases {
        let (case, mode) = key.rsplit_once('-').unwrap_or_else(|| panic!("{key}: no mode"));
        let word = word_marks(recorded);
        let Some(data) = frozen(probe, case, mode) else {
            // Frozen once: Word drew it as in mode 15.
            let first = word_marks(&cases[&format!("{case}-15")]);
            let differ = disagreements(&first, &word, false);
            if !differ.is_empty() {
                problems.push(format!(
                    "{key}: not frozen, yet Word drew it otherwise than in mode 15: {differ:?}"
                ));
            }
            continue;
        };
        let differ = disagreements(&word, &laid_marks(&lay_out(key, data).pages), across);
        if let Some((_, why)) = known.iter().find(|(name, _)| *name == case || name == key) {
            if differ.is_empty() {
                problems.push(format!("{key}: a known difference ({why}) laid out as Word"));
            }
            let first = differ.first().map_or("", String::as_str);
            today.push(format!("{key}: {} marks, {first}", differ.len()));
            continue;
        }
        laid += 1;
        if !differ.is_empty() {
            problems.push(format!("{key}: {:?}", &differ[..differ.len().min(4)]));
        }
    }
    Held {
        cases: cases.len(),
        laid,
        differ: today,
        problems,
    }
}
