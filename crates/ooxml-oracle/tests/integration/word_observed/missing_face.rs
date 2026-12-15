//! A run in a face the machine does not have, laid out and drawn as Word does (lane p5-w4:
//! probe `crates/ooxml-oracle/word/probes/missing_face_probe.py`,
//! `word/observations/missing-face-word.json`, decision word-missing-face-2026-12-15): Word
//! for Mac draws it in Calibri, or Cambria where the font table calls the face roman or does
//! not list it, or in its installed `w:altName` -- whatever the document's default face,
//! theme or styles; and a list's Symbol bullet is drawn, in a table cell as in the body.
//!
//! Each case Word drew glyph for glyph as its twin (the absent face replaced by the face
//! Word drew it in) must lay out as that twin, here with the repository's open faces
//! (Carlito for Calibri, Caladea for Cambria). The documents are the probe's own
//! (`--freeze`), in `tests/data/word-probes/missing_face_probe/<case>-<absent|twin>.docx`.

use super::glyphs::{laid_glyphs, Glyph};
use super::{engine, lay_out, observations_at, probe};
use std::sync::Arc;

/// The cases whose twin's face the repository's faces cannot stand in for, each with why.
const NOT_HERE: [(&str, &str); 1] = [(
    "alt_installed",
    "its altName Georgia is no repository face: absent too, Word passes it over (alt_absent); \
     ooxml-fonts' word_substitutes test holds an altName ahead of Calibri",
)];

/// A glyph as the twins are held to each other: page, character, pen and baseline to
/// 1/100 px, size.
type Drawn = (usize, char, i64, i64, i64);

fn drawn(name: &str) -> Vec<Drawn> {
    let laid = lay_out(name, probe("missing_face_probe", name));
    let hundredths = |v: f64| (v * 100.0).round() as i64;
    laid_glyphs(&laid.pages)
        .iter()
        .map(|g: &Glyph| (g.page, g.ch, hundredths(g.x), hundredths(g.y), hundredths(g.size_px)))
        .collect()
}

#[test]
fn an_absent_face_lays_out_as_the_face_word_draws_it_in() {
    let observed = observations_at("missing-face-word.json");
    let cases = observed["cases"]
        .as_object()
        .unwrap_or_else(|| panic!("no cases recorded"));
    assert!(cases.len() >= 45, "{} cases recorded", cases.len());
    let mut problems = Vec::new();
    let mut laid = 0;
    for (case, recorded) in cases {
        let twin = &recorded["twin"];
        if twin["same"].as_bool() != Some(true) || NOT_HERE.iter().any(|(name, _)| name == case) {
            continue;
        }
        laid += 1;
        if drawn(&format!("{case}-absent")) != drawn(&format!("{case}-twin")) {
            problems.push(format!("{case}: not laid out as its {} twin", twin["family"]));
        }
    }
    assert!(laid >= 30, "{laid} cases laid out");
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn a_symbol_bullet_is_drawn_without_the_symbol_face() {
    // The repository's faces have no Symbol: the layout measures the bullet from Symbol's
    // recorded advances, and the drawing writes the character it stands for.
    for case in ["body_bullet", "cell_bullet"] {
        let name = format!("{case}-absent");
        let mut engine = engine();
        let version = match engine.lay_out_bytes(Arc::from(probe("missing_face_probe", &name))) {
            Ok(Ok(version)) => version,
            other => panic!("{name}: not laid out: {:?}", other.err()),
        };
        let (svg, _) = engine
            .page_svg(&version, 0)
            .unwrap_or_else(|| panic!("{name}: no page"));
        assert_eq!(svg.matches('\u{2022}').count(), 2, "{name}: two bullets drawn");
        assert!(
            !svg.contains('\u{f0b7}'),
            "{name}: a private-use code left in the drawing"
        );
    }
}
