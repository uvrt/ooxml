//! Owns: `check`'s `contrast` on a document as JSON (W-facts WF1, decision
//! `word-check-contrast-2026-12-06`): each paragraph's text below the ratio asked, lowest
//! first, the first [`CAP`] (`contrast_left_out` the rest), with the note when any is listed
//! -- the deck's keys and note, a paragraph named by its id.
//!
//! Must not: measure (`ooxml_word_pages::layout_facts::contrast` does).

use super::laid_facts::CAP;
use ooxml_word_pages::layout_facts::contrast::{contrasts, Contrast};
use ooxml_word_pages::layout_facts::Facts;
use serde_json::{Map, Value};

/// Said with the contrasts: what an entry measures.
const NOTE: &str = "contrast: measured, lowest first: WCAG 2 ratio of the text's colour as drawn \
(source: automatic where Word chooses it, white on a dark shading or fill) to the topmost fill \
behind it (over: highlight, run shading, paragraph shading, cell shading, text box or page); one \
entry per paragraph, its worst; large text (18 pt, 14 pt bold) held to 2/3 of the threshold; \
behind unknown: a drawing behind the text, not sampled";

/// `contrast`, `contrast_left_out` and `contrast_note` of `facts` below `minimum`:1, into
/// `out`.
pub(super) fn contrast_json(facts: &Facts<'_>, minimum: f64, out: &mut Map<String, Value>) {
    let found = contrasts(facts, minimum);
    let left_out = found.len().saturating_sub(CAP);
    let listed = !found.is_empty();
    out.insert("contrast".into(), found.iter().take(CAP).map(entry).collect());
    if left_out > 0 {
        out.insert("contrast_left_out".into(), Value::from(left_out));
    }
    if listed {
        out.insert("contrast_note".into(), Value::from(NOTE));
    }
}

fn entry(found: &Contrast) -> Value {
    let mut out = Map::new();
    out.insert("para".into(), Value::from(found.para.clone()));
    out.insert("text".into(), Value::from(found.text.clone()));
    out.insert("color".into(), Value::from(found.colour.clone()));
    out.insert("behind".into(), Value::from(found.behind.clone()));
    if let Some(ratio) = found.ratio {
        out.insert("ratio".into(), Value::from(ratio));
    }
    out.insert("source".into(), Value::from(found.source));
    out.insert("over".into(), Value::from(found.over));
    if found.large {
        out.insert("large".into(), Value::from(true));
    }
    out.insert("pages".into(), Value::from(found.pages.clone()));
    Value::Object(out)
}
