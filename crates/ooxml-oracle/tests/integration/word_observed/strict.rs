//! A strict Open XML document laid out (phase 3 RD1a): Word's Save As Strict of
//! `constructs.docx` beside its Save As Word Document (`make_strict_probe`,
//! `crates/ooxml-oracle/word/observations/strict-word.json`). The layout reads a strict
//! document through the namespace-exact views, whose namespaces hold strict's URIs, and the
//! universal measures strict writes (`35.40pt`) as Word reads them:
//!
//! - `a_strict_document_lays_out_as_its_transitional_twin`: every glyph the layout draws of
//!   the strict twin, where it draws it on the transitional one (the strict forms this
//!   document does not hold -- measures in run sizes, DrawingML coordinates, percentages in
//!   text scales -- are held to Word by `strict-sizes-word.json` and
//!   `strict-drawings-word.json` in the readers' own tests);
//! - `a_strict_document_places_the_pictures_and_drawings_its_transitional_twin_does`;
//! - `the_strict_twin_agrees_with_word_as_the_transitional_one_does` (end gate): the
//!   layout's lines held to Word's of each twin (as `baselines` holds them), the strict one
//!   agreeing as far as the transitional one does.

use super::glyphs::{laid_glyphs, Glyph};
use super::lines::text_lines;
use super::{lay_out, probe, Scored};
use serde_json::Value;

fn glyphs(name: &str) -> Vec<Glyph> {
    laid_glyphs(&lay_out(name, probe("make_strict_probe", name.trim_end_matches(".docx"))).pages)
}

/// A glyph as the two layouts are held to each other: its page, character, pen and
/// baseline to 1/100 px, face and size.
fn drawn(glyph: &Glyph) -> (usize, char, i64, i64, String, i64) {
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    (
        glyph.page,
        glyph.ch,
        hundredths(glyph.x),
        hundredths(glyph.y),
        glyph.face.clone(),
        hundredths(glyph.size_px),
    )
}

#[test]
fn a_strict_document_lays_out_as_its_transitional_twin() {
    let strict: Vec<_> = glyphs("strict.docx").iter().map(drawn).collect();
    let transitional: Vec<_> = glyphs("transitional.docx").iter().map(drawn).collect();
    assert!(!strict.is_empty(), "the strict twin lays out nothing");
    let first = strict.iter().zip(&transitional).position(|(a, b)| a != b);
    assert!(
        first.is_none() && strict.len() == transitional.len(),
        "{} glyphs against {}; first apart at {first:?}: {:?} against {:?}",
        strict.len(),
        transitional.len(),
        first.and_then(|k| strict.get(k)),
        first.and_then(|k| transitional.get(k)),
    );
}

/// Every picture and drawing the layout places on each page, where and how large: a picture
/// by its relationship.
fn placed(name: &str) -> Vec<String> {
    let laid = lay_out(name, probe("make_strict_probe", name.trim_end_matches(".docx")));
    let mut out = Vec::new();
    for (page, paint) in laid.pages.iter().enumerate() {
        for p in &paint.pictures {
            out.push(format!(
                "{page} picture {:?} {:?} {:?} {:?} {:?}",
                p.relationship, p.x, p.y, p.width, p.height
            ));
        }
        for d in &paint.drawings {
            out.push(format!(
                "{page} drawing {} {:?} {:?} {:?} {:?}",
                d.inline, d.x, d.y, d.width, d.height
            ));
        }
    }
    out
}

#[test]
fn a_strict_document_places_the_pictures_and_drawings_its_transitional_twin_does() {
    // a strict picture names its part in strict's relationships namespace, and a strict text
    // box is `wp:wsp` holding `wne:txbxContent` (strict-drawings-word.json); before PJ2c the
    // strict twin's inline picture was read without its relationship and not placed
    let transitional = placed("transitional.docx");
    assert!(transitional.iter().any(|p| p.contains(" picture Some(")));
    assert_eq!(placed("strict.docx"), transitional);
}

#[test]
#[ignore = "end gate: the layout against Word's recording of the twins"]
fn the_strict_twin_agrees_with_word_as_the_transitional_one_does() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/word/observations/strict-word.json");
    let recording: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let score = |name: &str| {
        let mut scored = Scored::default();
        let laid = lay_out(name, probe("make_strict_probe", name.trim_end_matches(".docx")));
        text_lines(&mut scored, "lines", &recording["documents"][name], &laid.pages);
        scored.cases["lines"]
    };
    let (strict, transitional) = (score("strict.docx"), score("transitional.docx"));
    assert!(strict.1 > 0, "Word drew no line of the strict twin");
    assert_eq!(strict, transitional, "(lines the layout misses, Word's lines)");
}
