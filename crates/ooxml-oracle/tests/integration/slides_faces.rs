//! A deck's embedded faces and the recorded symbol tables (`ooxml-slides-layout`'s `faces`,
//! `ooxml-fonts`' `eot`, `mtx` and `measured`) against pptx2svg 0.3.10's, frozen by
//! `python/frozen_faces.py` for every deck of the pptx VRT and the pptx-agent fixtures and trial
//! decks that embeds a font (`frozen/pptx2svg/faces/`): per family and cut the decoded TrueType
//! file's SHA-256 and length, or the problem's code, and per family the measure table, number
//! for number; and Symbol's and Wingdings' recorded tables.

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_oracle::slides_faces::compare_tree;
use std::path::Path;

#[test]
fn every_embedded_face_decodes_and_measures_as_pptx2svg_did() {
    let frozen = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx2svg");
    let summary = compare_tree(&frozen.join("faces"), &frozen.join("decks"));
    let [cuts, cuts_equal, tables, tables_equal] = summary.counts;
    eprintln!("embedded faces: {cuts} cuts, {cuts_equal} equal; {tables} tables, {tables_equal} equal");
    assert!(cuts >= 4 && tables >= 4, "the frozen faces are there");
    assert!(summary.skipped.is_empty(), "decks not compared: {:?}", summary.skipped);
    assert!(
        summary.differences.is_empty(),
        "faces that differ from 0.3.10's: {:#?}",
        summary.differences.iter().take(5).collect::<Vec<_>>()
    );
}
