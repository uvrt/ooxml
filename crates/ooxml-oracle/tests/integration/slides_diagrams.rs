//! SmartArt presentation trees made by `ooxml-drawingml`'s layout interpreter from each
//! diagram's data model and layout definition equal the trees PowerPoint saved, node for node
//! (R3c-4b's case C1), for every diagram of the repository's decks: the frozen pptx2svg decks
//! and the pptx-agent stream inputs (powerpoint-smartart's `default` and vList2), and
//! hierarchy6 with six levels as PowerPoint 16.106 saved it (labels past depth 4 stay at 4);
//! and their geometry against the cached drawings PowerPoint saved (R3c-4b's cases C2/C3, and
//! probe P1's `default` decks, observation smartart-layouts-2026-12-06); and the drawings
//! made for them with every cached drawing dropped, against PowerPoint's (R3c-4b's case C3 at
//! T0, decision smartart-drawing-2026-12-08), hierarchy6, pyramid2 and target1 included
//! (R3c-4c, observation smartart-layouts-4c-2026-12-08).

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_oracle::slides_diagram_drawing::compare_drawings;
use ooxml_oracle::slides_diagram_geometry::{compare_geometry, Verdict};
use ooxml_oracle::slides_diagrams::{compare_tree, decks, open};
use std::path::Path;

#[test]
fn every_diagram_presents_as_powerpoint_saved_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut diagrams = 0;
    let mut differences = Vec::new();
    for folder in [
        "frozen/pptx2svg/decks",
        "frozen/pptx-agent/streams/inputs",
        "fixtures/smartart",
    ] {
        for (path, compared) in compare_tree(&root.join(folder)) {
            for c in compared {
                diagrams += 1;
                if let Some(d) = c.difference {
                    differences.push(format!("{} {} {}: {d}", path.display(), c.data, c.layout));
                }
            }
        }
    }
    eprintln!("diagram presentation trees: {diagrams}, {} differ", differences.len());
    assert!(diagrams >= 6, "the repository's SmartArt decks are there");
    assert!(differences.is_empty(), "{differences:#?}");
}

/// The layouts whose geometry is checked: at T1, or (`false`) within T2, where PowerPoint's
/// scale or rounding leaves a few thousand EMU (hierarchy6: a scale one to three 1/4096 steps
/// below the largest that fits; target1: edges off by up to 92 EMU), decision
/// `smartart-hierarchy-target-2026-12-08`.
const LAID_OUT: [(&str, bool); 5] = [
    ("urn:microsoft.com/office/officeart/2005/8/layout/vList2", true),
    ("urn:microsoft.com/office/officeart/2005/8/layout/default", true),
    ("urn:microsoft.com/office/officeart/2005/8/layout/pyramid2#1", true),
    ("urn:microsoft.com/office/officeart/2005/8/layout/hierarchy6", false),
    ("urn:microsoft.com/office/officeart/2005/8/layout/target1", false),
];

#[test]
fn every_laid_out_diagram_lays_out_as_powerpoint_saved_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut checked = 0;
    let mut off = Vec::new();
    for folder in [
        "frozen/pptx2svg/decks",
        "frozen/pptx-agent/streams/inputs",
        "fixtures/smartart",
    ] {
        for path in decks(&root.join(folder)) {
            let Some(package) = open(&path) else { continue };
            for c in compare_geometry(&package) {
                let layout = package
                    .tree(&c.parts.layout)
                    .ok()
                    .flatten()
                    .and_then(|t| ooxml_xml::view::attr(t.root(), "uniqueId").map(str::to_owned))
                    .unwrap_or_default();
                let Some(&(_, exact)) = LAID_OUT.iter().find(|(l, _)| *l == layout) else {
                    continue;
                };
                checked += 1;
                if c.verdict() != Verdict::T1 && (exact || c.verdict() != Verdict::T2) {
                    off.push(format!("{} {}: {:?}", path.display(), c.parts.data, c.verdict()));
                }
            }
        }
    }
    eprintln!("diagram geometry: {checked} diagrams, {} off T1", off.len());
    assert!(checked >= 9, "the repository's laid-out diagrams are there");
    assert!(off.is_empty(), "{off:#?}");
}

#[test]
fn every_laid_out_diagram_draws_as_powerpoint_saved_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut drawn = 0;
    let mut off = Vec::new();
    for folder in [
        "frozen/pptx2svg/decks",
        "frozen/pptx-agent/streams/inputs",
        "fixtures/smartart",
    ] {
        for path in decks(&root.join(folder)) {
            let Some(package) = open(&path) else { continue };
            for c in compare_drawings(&package).unwrap() {
                if c.made.is_none() {
                    off.push(format!("{} slide {}: not made", path.display(), c.slide));
                    continue;
                }
                drawn += 1;
                if !c.t0() {
                    off.push(format!("{} slide {}: {:?}", path.display(), c.slide, c.structure));
                }
                // text sized by hand: its insets and indents follow its size, and a point
                // sized by hand whose runs state none is written at 36 pt (probe
                // smartart_sized_probe.py, decisions custT-sized-fields-2026-12-08 and
                // custT-unsized-run-2026-12-08)
                let by_hand = path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().contains("-custt-"));
                let sized: Vec<_> = c
                    .sized
                    .keys()
                    .filter(|k| ["margin", "indent", "font_size"].iter().any(|f| k.contains(f)))
                    .collect();
                if by_hand && !sized.is_empty() {
                    off.push(format!("{} slide {}: {sized:?}", path.display(), c.slide));
                }
            }
        }
    }
    eprintln!("diagram drawings: {drawn} made, {} off T0", off.len());
    assert!(drawn >= 21, "the repository's diagrams are drawn");
    assert!(off.is_empty(), "{off:#?}");
}
