//! Open Sans, shipped in the font bundle and laid out with its own advances (decision
//! open-sans-bundled-2026-12-16), against PowerPoint (`powerpoint/probes/open_sans_probe.py`,
//! `powerpoint/observations/open-sans.json`: made-up paragraphs in boxes of two widths, four
//! styles and three sizes, laid out by PowerPoint with Open Sans 3.003's Regular and Bold
//! installed; its italic boxes, laid out where no italic was installed, are not the bundle's
//! case: `italic_cuts.rs` holds those).

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{BodyProperties, Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LineContent};
use ooxml_fonts::metrics_from_faces;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{POWERPOINT, WORD};
use ooxml_text::{DrawingMeasure, Faces, Style};
use std::path::PathBuf;

const PT: f64 = 12700.0;

fn bundled(name: &str) -> Vec<u8> {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    std::fs::read(files.join(name)).expect("a bundled Open Sans face")
}

fn open_sans() -> Faces<'static> {
    Faces {
        latin: Some("Open Sans"),
        east_asian: None,
        complex: None,
        symbol: None,
    }
}

fn body(family: &str, text: &str, size: f64, bold: bool, italic: bool) -> TextBody {
    TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: text.into(),
                properties: RunProperties {
                    // as the probes' deck states it: kern 1200
                    kern: ooxml_drawingml::text::Kern::From(Some(12.0)),
                    font_size: Some(size),
                    font_family: Some(family.into()),
                    bold,
                    italic,
                    ..RunProperties::default()
                },
            }],
            ..Paragraph::default()
        }],
        properties: BodyProperties {
            margin_left: 0.0,
            margin_right: 0.0,
            margin_top: 0.0,
            margin_bottom: 0.0,
            auto_fit: "noAutofit".into(),
            ..BodyProperties::default()
        },
    }
}

/// Each line's text as laid out, its trailing blanks left out.
fn lines(text: &TextBody, width_pt: f64) -> Vec<String> {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let frame = Transform {
        extent_width: width_pt * PT,
        extent_height: 400.0 * PT,
        ..Transform::default()
    };
    let layout = lay_out(text, &frame, POWERPOINT.layout(), &measure);
    layout.columns[0]
        .lines
        .iter()
        .filter_map(|line| match &line.content {
            LineContent::Text { segments, .. } => Some(
                segments
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
                    .trim_end()
                    .to_owned(),
            ),
            LineContent::Blank => None,
        })
        .collect()
}

/// Every observed upright and bold box breaks into PowerPoint's lines, at each size and width.
#[test]
fn open_sans_breaks_where_powerpoint_breaks_it() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/open-sans.json")).expect("open-sans.json");
    assert_eq!(
        observed["open_sans"].as_str(),
        Some("Version 3.003"),
        "the bundle's release"
    );
    let mut checked = 0;
    for (case, seen) in observed["cases"].as_object().expect("cases") {
        let text = observed["texts"][seen["text"].as_str().expect("text")]
            .as_str()
            .expect("a text");
        let style = seen["style"].as_str().expect("style");
        if style.ends_with("italic") {
            continue;
        }
        let size = seen["size"].as_f64().expect("size");
        let width = seen["width"].as_f64().expect("width");
        let powerpoint: Vec<String> = seen["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|l| l["text"].as_str().expect("line text").trim_end().to_owned())
            .collect();
        let body = body(
            "Open Sans",
            text,
            size,
            style.starts_with("bold"),
            style.ends_with("italic"),
        );
        assert_eq!(lines(&body, width), powerpoint, "{case}");
        checked += 1;
    }
    assert_eq!(checked, 24, "every observed upright and bold box");
}

/// Open Sans Light and SemiBold, the bundle's own cuts, set bold or not, break into PowerPoint's
/// lines but for one near tie (decision open-sans-weights-2026-12-24, `powerpoint/probes/open_sans_weights_probe.py`);
/// each upright line that ends in a blank is as wide as PowerPoint's, a bold one within a point.
#[test]
fn open_sans_weights_break_where_powerpoint_breaks_them() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/open-sans-weights.json"))
            .expect("open-sans-weights.json");
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let (mut checked, mut misses) = (0, Vec::new());
    for (case, seen) in observed["cases"].as_object().expect("cases") {
        let family = seen["family"].as_str().expect("family");
        let text = observed["texts"][seen["text"].as_str().expect("text")]
            .as_str()
            .expect("a text");
        let bold = seen["style"] == "bold";
        let size = seen["size"].as_f64().expect("size");
        let powerpoint: Vec<&str> = seen["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|l| l["text"].as_str().expect("line text").trim_end())
            .collect();
        let ours = lines(
            &body(family, text, size, bold, false),
            seen["width"].as_f64().expect("width"),
        );
        if ours != powerpoint {
            misses.push(case.clone());
        }
        let faces = Faces {
            latin: Some(family),
            ..open_sans()
        };
        for line in seen["lines"].as_array().expect("lines") {
            // the line's last blank included
            let text = line["text"].as_str().expect("line text");
            let set = ooxml_text::Advances::Eighths {
                kerned: true,
                stated: size,
            };
            let ours = measure.width_set(text, size, Style::new(bold, false), faces, set) * 0.75;
            let theirs = line["width"].as_f64().expect("line width");
            let miss = if bold || !text.ends_with(' ') { 1.0 } else { 0.02 };
            assert!((ours - theirs).abs() < miss, "{case} {text}: {ours:.2} {theirs:.2}");
        }
        checked += 1;
    }
    assert_eq!(checked, 32, "every box");
    // PowerPoint does not widen the bold of a face that is heavy enough already; ours widens it
    // as a light one's (1.0013 times), by 0.6 pt in this line.
    assert_eq!(
        misses,
        ["Open Sans SemiBold|mixed-bold-14@190"],
        "boxes that break otherwise than PowerPoint"
    );
}

/// The table is the bundled faces' own: a string's width is the sum of the Regular file's
/// advances (Bold's for bold), with no kerning (a static face with no legacy `kern` table), and
/// the line box is PowerPoint's 1.2 em.
#[test]
fn open_sans_is_measured_with_the_bundled_faces_advances() {
    let regular = bundled("OpenSans-Regular.ttf");
    let bold = bundled("OpenSans-Bold.ttf");
    let own = metrics_from_faces(
        "Open Sans",
        &[((false, false), &regular[..]), ((true, false), &bold[..])],
    )
    .expect("the bundled faces read");
    let text = "Wavy kites, jolly owls & 2,816 fizzy yaks.";
    let em = |advances: &std::collections::HashMap<char, u32>| -> f64 {
        text.chars().map(|c| f64::from(advances[&c])).sum::<f64>() / f64::from(own.units_per_em)
    };
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let size = 20.0;
    // the measure answers CSS pixels: em x size (pt) x 4/3
    let px = |em: f64| em * size * 4.0 / 3.0;
    assert!((measure.width(text, size, Style::REGULAR, open_sans()) - px(em(own.widths(Style::REGULAR)))).abs() < 1e-6);
    assert!((measure.width(text, size, Style::BOLD, open_sans()) - px(em(own.widths(Style::BOLD)))).abs() < 1e-6);
    assert!(own.legacy_pairs().is_none(), "no legacy kern table");
    assert_eq!(measure.line_height_ratio(open_sans()), 1.2);
    // Word measures Open Sans with the same table
    let word = TableMeasurer::for_rules(&WORD, repo_office_tables());
    assert_eq!(
        word.width(text, size, Style::REGULAR, open_sans()),
        measure.width(text, size, Style::REGULAR, open_sans())
    );
}

/// Open Sans is drawn as itself: its substitution row draws the face it is measured with, so
/// its glyphs are not positioned (decision glyph-positions-absent-faces-2026-12-15), and its
/// italic is drawn with the bundle's italic cuts, not slanted (decision
/// open-sans-italic-2026-12-16).
#[test]
fn open_sans_draws_itself_and_its_italic_cuts() {
    let row = ooxml_fonts::substitutes::substitution_for("Open Sans").expect("a row");
    assert_eq!(row.substitute, "Open Sans");
    assert!(row.same_metrics && row.has_italic_cut);
    let faces = ooxml_fonts::FaceResolver::new([].into(), repo_office_tables());
    assert!(!faces.face("Open Sans").apart);
}
