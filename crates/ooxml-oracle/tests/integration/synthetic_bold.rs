//! Bold text in a face with no bold cut, against PowerPoint: how much wider it is measured
//! (`powerpoint/probes/synthetic_bold_probe.py`), which faces are thickened and by what line
//! (`powerpoint/probes/bold_without_cut_probe.py`).

#![allow(clippy::expect_used, clippy::panic)]

use ooxml_fonts::testing::repo_office_tables;
use ooxml_fonts::{bold_line_pt, FaceResolver};
use ooxml_render::measure::TableMeasurer;
use ooxml_render::POWERPOINT;
use ooxml_text::{DrawingMeasure, Faces, Style};

/// Bold in a face with no bold cut (decision synthetic-bold-2026-12-03;
/// crates/ooxml-oracle/powerpoint/observations/synthetic-bold.json): a Latin line's bold
/// width over its upright's is within 0.6 % of PowerPoint's (1.000 to 1.006, not 5 %), and an
/// East Asian line widens by PowerPoint's points a character (0.125 from 16 pt, none below)
/// within 0.01 pt. PowerPoint does not widen a Korean or Traditional Chinese face at all, which
/// the measure does not tell apart yet: those are listed, and stay different.
#[test]
fn powerpoint_widens_bold_without_a_bold_cut_as_measured() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/synthetic-bold.json"))
            .expect("synthetic-bold.json");
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    // Wansung and Big5 faces: PowerPoint adds nothing, the measure 0.125 pt from 16 pt
    let unmodelled = ["PMingLiU", "MingLiU", "Batang", "Gulim", "Dotum"];
    let mut checked = 0;
    for (face, seen) in observed["faces"].as_object().expect("faces") {
        if seen["bold_cut"].as_bool() != Some(false) {
            continue;
        }
        let script = seen["text"].as_str().expect("text");
        let text = observed[script].as_str().expect("sample");
        let faces = Faces {
            latin: Some(face),
            east_asian: Some(face),
            complex: None,
            symbol: None,
        };
        for (size, at) in seen["sizes"].as_object().expect("sizes") {
            let size: f64 = size.parse().expect("size");
            let (Some(ratio), Some(extra)) = (at["ratio"].as_f64(), at["extra_pt_per_char"].as_f64()) else {
                continue;
            };
            // the measure answers CSS pixels
            let upright = measure.width(text, size, Style::REGULAR, faces) * 0.75;
            let bold = measure.width(text, size, Style::BOLD, faces) * 0.75;
            if script == "latin" {
                let ours = bold / upright;
                assert!(
                    (ours - ratio).abs() <= 0.006,
                    "{face} {size} pt: bold/upright {ours:.4}, PowerPoint {ratio:.4}"
                );
            } else {
                let ours = (bold - upright) / text.chars().count() as f64;
                let differs = (ours - extra).abs() > 0.01;
                let known = unmodelled.contains(&face.as_str()) && size >= 16.0;
                assert_eq!(
                    differs, known,
                    "{face} {size} pt: {ours:.3} pt a character wider, PowerPoint {extra:.3}"
                );
            }
            checked += 1;
        }
    }
    assert!(checked >= 170, "only {checked} cases checked");
}

/// Each face PowerPoint thickens in bold is thickened, and no other: with the bundle alone, so
/// most of them known by their widths only (decision bold-without-cut-2026-12-25).
#[test]
fn powerpoint_s_faces_are_thickened_as_it_thickens_them() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/bold-without-cut.json"))
            .expect("bold-without-cut.json");
    let resolver = FaceResolver::new(Default::default(), repo_office_tables(), None);
    // symbol faces are drawn as Unicode, by a rule of the drawing's own
    let drawn_otherwise = ["Wingdings", "Symbol"];
    let mut checked = 0;
    for (face, seen) in observed["faces"].as_object().expect("faces") {
        if drawn_otherwise.contains(&face.as_str()) {
            continue;
        }
        let named = resolver.face(face);
        for (style, bold, italic) in [
            ("plain", false, false),
            ("bold", true, false),
            ("italic", false, true),
            ("bold italic", true, true),
        ] {
            let line = seen[style]["line"].as_f64().expect("line");
            let cut = named.cut(bold, italic);
            assert_eq!(cut.thickened, line > 0.0, "{face} {style}: {cut:?}");
            if cut.thickened {
                assert!((line - bold_line_pt(40.0)).abs() < 1e-3, "{face} {style}: {line}");
                // asked for as itself: no viewer may make it bold a second time
                assert_eq!(cut.weight, named.cut(false, italic).weight, "{face} {style}");
            }
            checked += 1;
        }
    }
    assert!(checked >= 160, "only {checked} checked");
    for (size, seen) in observed["sizes"].as_object().expect("sizes") {
        let line = seen["line"].as_f64().expect("line");
        let ours = bold_line_pt(size.parse().expect("size"));
        assert!((line - ours).abs() < 1e-3, "{size} pt: {ours}, PowerPoint {line}");
    }
}
