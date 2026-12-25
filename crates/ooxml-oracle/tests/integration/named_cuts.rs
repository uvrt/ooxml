//! Which measured table a family name that names a cut is measured with, against PowerPoint
//! (`powerpoint/probes/named_weights_probe.py`).

#![allow(clippy::expect_used, clippy::panic)]

use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{POWERPOINT, WORD};
use ooxml_text::{DrawingMeasure, Faces, Style};

/// A family name that names a weight's own cut is measured with that cut under PowerPoint
/// (decision named-weights-2026-12-03; crates/ooxml-oracle/powerpoint/observations/
/// named-weights.json): each upright case whose closest candidate is the cut's own, or its
/// full name's, is within 0.5 % of PowerPoint's width, as is each full name that is no GDI
/// family ("DM Sans Bold"), measured as the family it peels to. Word keeps the peeled
/// family's table.
#[test]
fn powerpoint_measures_a_named_cut_with_its_own_table() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/named-weights.json"))
            .expect("named-weights.json");
    let text = observed["text"].as_str().expect("text");
    let size = observed["size_pt"].as_f64().expect("size");
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut checked = 0;
    for (case, seen) in observed["cases"].as_object().expect("cases") {
        let (name, cut) = case.rsplit_once('/').expect("name/cut");
        let Some(powerpoint) = seen["powerpoint_pt"].as_f64() else {
            continue;
        };
        if cut != "regular" || seen["closest"].is_null() {
            continue; // bold is the no-bold-cut question; a name no file has is a missing face
        }
        let faces = Faces {
            latin: Some(name),
            east_asian: None,
            complex: None,
            symbol: None,
        };
        // the measure answers CSS pixels
        let ours = measure.width(text, size, Style::REGULAR, faces) * 0.75;
        assert!(
            (ours - powerpoint).abs() / powerpoint < 0.005,
            "{name}: {ours:.3} pt, PowerPoint {powerpoint:.3} pt"
        );
        checked += 1;
    }
    assert!(checked >= 25, "the observed cuts are measured ({checked})");
    // Word: a weight's name peels to its family's substitution row, as before
    let word = TableMeasurer::for_rules(&WORD, repo_office_tables());
    let width = |measure: &TableMeasurer, family: &str| {
        let faces = Faces {
            latin: Some(family),
            east_asian: None,
            complex: None,
            symbol: None,
        };
        measure.width(text, size, Style::REGULAR, faces)
    };
    assert_eq!(width(&word, "Calibri Light"), width(&word, "Calibri"));
    assert_ne!(width(&measure, "Calibri Light"), width(&measure, "Calibri"));
}

/// A weight's name is measured in its own instance of a variable face of the bundle or in the
/// bundle's static cut (Open Sans Light and SemiBold, open-sans-weights-2026-12-24), and the
/// family's name in its regular (Raleway's and Noto Sans JP's files are Thin unvaried): each
/// within 1 % of PowerPoint's width (named-weights-drawn-2026-12-24,
/// powerpoint/observations/named-weight-files.json). Left out: "Open Sans Bold", a name only a
/// folder's file gives, and the italic of a cut that has none on the machine measured.
#[test]
fn the_bundles_weights_are_as_wide_as_powerpoints() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/named-weight-files.json")).expect("json");
    let text = observed["text"].as_str().expect("text");
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut checked = 0;
    for (case, width) in observed["cases"].as_object().expect("cases") {
        let (name, bold) = case.strip_suffix(" b=1").map_or((case.as_str(), false), |n| (n, true));
        let held = ["Raleway", "Noto", "Open Sans", "OpenSans-"]
            .iter()
            .any(|f| name.starts_with(f));
        if !held || name == "Open Sans Bold" || name.ends_with(" i=1") {
            continue;
        }
        let faces = Faces {
            latin: Some(name),
            east_asian: None,
            complex: None,
            symbol: None,
        };
        let ours = measure.width(text, 14.0, Style::new(bold, false), faces) * 0.75;
        let powerpoint = width.as_f64().expect("width");
        println!("{case}: {ours:.2} pt, PowerPoint {powerpoint:.2} pt");
        assert!(
            (ours - powerpoint).abs() / powerpoint < 0.01,
            "{case}: {ours:.2} pt, PowerPoint {powerpoint:.2} pt"
        );
        checked += 1;
    }
    assert_eq!(checked, 21);
}
