//! Symbols a slide's text lacks, and the narrow no-break space, as wide and as large as PowerPoint for
//! Windows draws them (`powerpoint/observations/windows/symbols.json`, decision
//! fallback-symbols-2027-01-01).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_fonts::symbols::fallback_ink;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{DrawingRules, TableMeasurer, POWERPOINT, WORD};
use ooxml_text::{DrawingMeasure, Faces, Style};
use serde_json::Value;

/// The PDF's grid, twice: an advance reads up to 0.005 em low.
const NEAR: f64 = 0.006;

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/windows/symbols.json")).unwrap()
}

fn measure(rules: &DrawingRules) -> TableMeasurer {
    TableMeasurer::for_rules(rules, repo_office_tables())
}

fn latin(name: &str) -> Faces<'_> {
    Faces {
        latin: Some(name),
        ..Faces::default()
    }
}

/// `text`'s width in ems.
fn em(text: &str, face: &str, style: Style, measure: &TableMeasurer) -> f64 {
    measure.width(text, 0.75, style, latin(face))
}

/// Every symbol of twelve text faces that Cambria Math, MS Gothic or Yu Gothic draws there, and the
/// curving arrows as wide as Cambria Math's whose face is not known.
#[test]
fn a_symbol_the_face_lacks_is_as_wide_as_powerpoints() {
    let (seen, measure) = (observed(), measure(&POWERPOINT));
    let (mut checked, mut wrong) = (0, Vec::new());
    for (face, given) in seen["by_text_face"].as_object().unwrap() {
        for (stand_in, ours) in [
            ("Cambria Math", "Cambria Math"),
            ("MS Gothic", "MS Gothic"),
            ("Yu Gothic", "MS Gothic"),
            ("not named (picture-like)", "Cambria Math"),
        ] {
            for ch in given[stand_in]
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(|c| *c != '№' && (!stand_in.starts_with("not") || "↩↪⤴⤵".contains(*c)))
            {
                let text = ch.to_string();
                if face == "Georgia" && "℃℉⋅".contains(ch) {
                    // the Mac's Georgia has them, Windows' has not, and our tables are the Mac's
                    assert_eq!(measure.fallback_face(&text, latin(face)), None, "take it out: {ch}");
                    continue;
                }
                assert_eq!(measure.fallback_face(&text, latin(face)), Some(ours), "{face} {ch}");
                let theirs = seen["stand_ins"][stand_in][&text]["R"]["advance"].as_f64().unwrap();
                for style in [Style::REGULAR, Style::ITALIC] {
                    let drawn = em(&text, face, style, &measure);
                    if (drawn - theirs).abs() > NEAR {
                        wrong.push(format!("{face} {ch}: {drawn:.4}, PowerPoint {theirs}"));
                    }
                }
                checked += 1;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(checked > 460, "{checked}");
}

/// In every cut measured, also of a face with one of its own, and not in Word's drawn text.
#[test]
fn the_narrow_no_break_space_is_as_wide_in_every_face() {
    let (seen, powerpoint, word) = (observed(), measure(&POWERPOINT), measure(&WORD));
    for (cut, theirs) in seen["nnbsp"].as_object().unwrap() {
        let (face, weight) = cut.split_once('|').unwrap();
        let style = Style::new(weight == "B", false);
        let ours = em("\u{202F}", face, style, &powerpoint);
        assert!((ours - theirs.as_f64().unwrap()).abs() < NEAR, "{cut}: {ours}");
    }
    assert!(em("\u{202F}", "Open Sans", Style::REGULAR, &word) > 0.5);
    for ch in ["⇒", "①", "℃", "│"] {
        assert_eq!(word.fallback_face(ch, latin("Open Sans")), None, "{ch}");
    }
}

/// The boxes our raster draws them in are the ones read off PowerPoint's slides.
#[test]
fn a_symbols_box_is_the_one_read_from_the_slide() {
    let seen = observed();
    let mut checked = 0;
    let unnamed = &seen["stand_ins"]["not named (picture-like)"];
    let hooked = ["↩", "↪"].map(|ch| (ch, &unnamed[ch]));
    let named = seen["stand_ins"]["Cambria Math"].as_object().unwrap();
    for (ch, drawn) in named.iter().map(|(ch, drawn)| (ch.as_str(), drawn)).chain(hooked) {
        let wanted = &drawn["R"];
        if wanted["from"] == "PDF" || wanted["ink"].is_null() {
            continue;
        }
        let ours = fallback_ink("Cambria Math", ch.chars().next().unwrap()).expect(ch);
        for (ours, theirs) in [ours.left, ours.bottom, ours.right, ours.top]
            .iter()
            .zip(wanted["ink"].as_array().unwrap())
        {
            assert!((ours - theirs.as_f64().unwrap()).abs() < 0.0006, "{ch}");
        }
        checked += 1;
    }
    assert_eq!(checked, 28);
    assert_eq!(fallback_ink("Cambria Math", '⊕'), None, "not measured");
    assert_eq!(fallback_ink("Segoe UI Symbol", '①'), None);
}
