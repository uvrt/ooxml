//! The slide inheritance resolver (`ooxml-slides-layout`) against pptx2svg 0.3.10's resolved
//! model, frozen by `python/frozen_models.py` for every deck of the pptx VRT and the pptx-agent
//! fixtures and trial decks (`frozen/pptx2svg/models/`): each slide's background and
//! `showMasterSp`, and each shown element's kind, frame, geometry, fill, outline, effects,
//! placeholder chain, body properties and paragraph and run properties, field by field. Where
//! PowerPoint was measured to differ from 0.3.10 the resolver follows PowerPoint, and the
//! difference is admitted only as `frozen/pptx2svg/models-known.json` lists it: a decision
//! registered in `python/host_goldens.py`'s `ALLOWED_DECISIONS`, and its observation file.

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_oracle::slides_model::{compare_tree, Known};
use std::path::Path;

#[test]
fn every_frozen_slide_resolves_as_pptx2svg_resolved_it() {
    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let known = Known::read(&std::fs::read_to_string(frozen.join("models-known.json")).unwrap()).unwrap();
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
    let summary = compare_tree(&frozen.join("models"), &frozen.join("decks"), &known);
    let (slides, compared, equal) = summary.totals();
    eprintln!(
        "slide models: {} decks, {slides} slides, {compared} elements, {equal} equal, known {:?}; by field {:?}",
        summary.decks.len(),
        summary.known(),
        summary.by_field()
    );
    assert!(summary.decks.len() >= 16 && slides >= 70, "the frozen models are there");
    assert!(summary.skipped.is_empty(), "decks not compared: {:?}", summary.skipped);
    let shown: Vec<_> = summary
        .decks
        .iter()
        .flat_map(|(name, c)| c.differences.iter().map(move |d| (name, d)))
        .take(5)
        .collect();
    assert!(shown.is_empty(), "elements that differ from 0.3.10's: {shown:#?}");
}
