//! The slide text layout (`ooxml-slides-layout`'s fit over `ooxml_drawingml::layout`) against
//! pptx2svg 0.3.10's, frozen by `python/frozen_text.py` for every deck of the pptx VRT and the
//! pptx-agent fixtures and trial decks (`frozen/pptx2svg/text/`): per shown text body and column
//! the box, first baseline, text height, default size and scale, and per line its paragraph,
//! anchor point, advance, baseline, runs' text and sizes and bullet, field by field. Where
//! PowerPoint was measured to differ from 0.3.10 the layout follows PowerPoint, and the
//! difference is admitted only as `frozen/pptx2svg/text-known.json` lists it: a decision
//! registered in `python/host_goldens.py`'s `ALLOWED_DECISIONS`, and its observation file.

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_oracle::slides_model::Known;
use ooxml_oracle::slides_text::compare_tree;
use std::path::Path;

#[test]
fn every_frozen_text_body_lays_out_as_pptx2svg_laid_it_out() {
    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let known = Known::read(&std::fs::read_to_string(frozen.join("text-known.json")).unwrap()).unwrap();
    let registry = std::fs::read_to_string(oracle.join("python/host_goldens.py")).unwrap();
    for k in &known {
        assert!(
            registry.contains(&format!("\"{}\"", k.decision)),
            "{} is not a registered decision",
            k.decision
        );
        assert!(
            oracle.join("../..").join(&k.observation).is_file(),
            "{} is missing",
            k.observation
        );
    }
    let summary = compare_tree(&frozen.join("text"), &frozen.join("decks"), &known);
    let (slides, compared, equal, lines) = summary.totals();
    let (tables, tables_equal, rows) = summary.table_totals();
    eprintln!("tables: {tables} ({rows} rows), {tables_equal} with every row height equal");
    assert!(tables >= 8, "the frozen tables are there");
    eprintln!(
        "slide text: {} decks, {slides} slides, {compared} bodies ({lines} lines), {equal} equal, known {:?}; by field {:?}",
        summary.decks.len(),
        summary.known(),
        summary.by_field()
    );
    assert!(
        summary.decks.len() >= 16 && compared >= 250,
        "the frozen layouts are there"
    );
    assert!(summary.skipped.is_empty(), "decks not compared: {:?}", summary.skipped);
    let shown: Vec<_> = summary
        .decks
        .iter()
        .flat_map(|(name, c)| c.differences.iter().map(move |d| (name, d)))
        .take(5)
        .collect();
    assert!(shown.is_empty(), "text bodies that differ from 0.3.10's: {shown:#?}");
}
