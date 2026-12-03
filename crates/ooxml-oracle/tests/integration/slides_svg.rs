//! The slide painter (`ooxml-slides-render`) against pptx2svg 0.3.10's SVG of every slide of the
//! pptx VRT and corpus decks (`frozen/pptx2svg/svg/`), unit by unit: the document, the
//! background and each member drawn. A unit differs only where the member's resolved model or
//! text layout differs as a registered decision admits (`models-known.json`,
//! `text-known.json`), where its drawing differs as one admits (`svg-known.json`), or where its
//! kind is not drawn yet (counted as waiting).

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_oracle::slides_model::Known;
use ooxml_oracle::slides_svg::{compare_tree, Frozen, SvgKnown};
use std::path::Path;

#[test]
fn every_frozen_slide_paints_as_pptx2svg_painted_it() {
    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let read = |name: &str| Known::read(&std::fs::read_to_string(frozen.join(name)).unwrap()).unwrap();
    let (models, texts) = (read("models-known.json"), read("text-known.json"));
    let painting = SvgKnown::read(&std::fs::read_to_string(frozen.join("svg-known.json")).unwrap()).unwrap();
    let registry = std::fs::read_to_string(oracle.join("python/host_goldens.py")).unwrap();
    for k in &painting {
        let registered = registry.contains(&format!("\"{}\"", k.decision));
        assert!(registered, "{} is not a registered decision", k.decision);
        assert!(
            oracle.join("../..").join(&k.observation).is_file(),
            "{} is missing",
            k.observation
        );
    }
    let (model_dir, text_dir) = (frozen.join("models"), frozen.join("text"));
    let summary = compare_tree(
        &frozen.join("svg"),
        &frozen.join("decks"),
        Some(Frozen {
            folder: &model_dir,
            known: &models,
        }),
        Some(Frozen {
            folder: &text_dir,
            known: &texts,
        }),
        &painting,
        None,
    );
    let (slides, slides_equal, units, equal, different) = summary.totals();
    eprintln!(
        "slide svg: {} decks, {slides} slides ({slides_equal} equal), {units} units, {equal} equal, {different} different; known {:?}; waiting {:?}",
        summary.decks.len(),
        summary.known(),
        summary.waiting()
    );
    assert!(
        summary.decks.len() >= 16 && slides >= 73,
        "the frozen renders are there"
    );
    assert!(summary.skipped.is_empty(), "decks not compared: {:?}", summary.skipped);
    let shown: Vec<_> = summary
        .decks
        .iter()
        .flat_map(|(name, c)| c.differences.iter().map(move |d| (name, d)))
        .take(5)
        .collect();
    assert!(shown.is_empty(), "units that differ from 0.3.10's: {shown:#?}");
}
