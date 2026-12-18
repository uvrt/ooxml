//! Text in a family no table is found for, measured per application (decision
//! missing-face-calibri-2026-12-02; crates/ooxml-oracle/powerpoint/observations/text-pitch.json:
//! PowerPoint draws "Pitch line 1" at 28 pt in Inter, Inter SemiBold and "Nosuchface Probe" as
//! wide as in Calibri, 131.29 pt, under a Calibri or an Arial theme). An open face Office
//! downloads from its cloud catalog PowerPoint draws in that face, so it keeps its own table
//! (crates/ooxml-oracle/powerpoint/observations/cloud-fonts.json).

#![allow(clippy::float_cmp)]

use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{MissingFace, POWERPOINT, WORD};
use ooxml_text::{DrawingMeasure, Faces, Style};

fn width(measure: &TableMeasurer, family: &str) -> f64 {
    let faces = Faces {
        latin: Some(family),
        east_asian: None,
        complex: None,
        symbol: None,
    };
    measure.width("Pitch line 1", 28.0, Style::REGULAR, faces)
}

#[test]
fn powerpoint_measures_a_missing_family_as_calibri() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    assert_eq!(POWERPOINT.missing_face, MissingFace::StandIn("Calibri"));
    let calibri = width(&measure, "Calibri");
    for missing in ["Inter", "Inter SemiBold", "Nosuchface Probe"] {
        assert_eq!(width(&measure, missing), calibri, "{missing}");
    }
    // a family the tables have keeps its own widths
    assert_ne!(width(&measure, "Arial"), calibri);
    // the line box stays 1.2 em whatever the face (text-pitch.json: 33.6 pt at 28 pt)
    let faces = Faces {
        latin: Some("Inter"),
        east_asian: None,
        complex: None,
        symbol: None,
    };
    assert_eq!(measure.line_height_ratio(faces), 1.2);
}

#[test]
fn powerpoint_measures_an_open_cloud_face_with_its_own_table() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let calibri = width(&measure, "Calibri");
    for cloud in ["DM Sans", "Poppins", "Ubuntu", "Montserrat", "Roboto"] {
        assert_ne!(width(&measure, cloud), calibri, "{cloud}");
        let faces = Faces {
            latin: Some(cloud),
            east_asian: None,
            complex: None,
            symbol: None,
        };
        assert_eq!(measure.line_height_ratio(faces), 1.2, "{cloud}");
    }
    // a full name that is no cut's family is measured with the family's table; a weight's
    // own cut with its own (named-weights-2026-12-03)
    assert_eq!(width(&measure, "Poppins Bold"), width(&measure, "Poppins"));
    assert_ne!(width(&measure, "Poppins Light"), width(&measure, "Poppins"));
}

#[test]
fn word_keeps_the_heuristic_for_a_missing_family() {
    // unmeasured in Word: ooxml-common's rule kept
    let measure = TableMeasurer::for_rules(&WORD, repo_office_tables());
    assert_eq!(WORD.missing_face, MissingFace::Heuristic);
    assert_ne!(width(&measure, "Inter"), width(&measure, "Calibri"));
    assert_eq!(width(&measure, "Inter"), width(&measure, "Nosuchface Probe"));
    // nor does it reach the cloud tables (unmeasured): Word's output stays as it was
    assert_eq!(width(&measure, "DM Sans"), width(&measure, "Nosuchface Probe"));
}
