//! SmartArt presentation trees made by `ooxml-drawingml`'s layout interpreter from each
//! diagram's data model and layout definition equal the trees PowerPoint saved, node for node
//! (R3c-4b's case C1), for every diagram of the repository's decks: the frozen pptx2svg decks
//! and the pptx-agent stream inputs (powerpoint-smartart's `default` and vList2).

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_oracle::slides_diagrams::compare_tree;
use std::path::Path;

#[test]
fn every_diagram_presents_as_powerpoint_saved_it() {
    let frozen = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen");
    let mut diagrams = 0;
    let mut differences = Vec::new();
    for folder in ["pptx2svg/decks", "pptx-agent/streams/inputs"] {
        for (path, compared) in compare_tree(&frozen.join(folder)) {
            for c in compared {
                diagrams += 1;
                if let Some(d) = c.difference {
                    differences.push(format!("{} {} {}: {d}", path.display(), c.data, c.layout));
                }
            }
        }
    }
    eprintln!("diagram presentation trees: {diagrams}, {} differ", differences.len());
    assert!(diagrams >= 4, "the repository's SmartArt decks are there");
    assert!(differences.is_empty(), "{differences:#?}");
}
