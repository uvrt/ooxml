//! Italic and bold-italic text laid out with the italic cuts' own advances (decisions
//! italic-advances-2026-12-16 and open-sans-italic-2026-12-16), against PowerPoint
//! (`powerpoint/probes/italic_cuts_probe.py`, `powerpoint/observations/italic-cuts.json`: two
//! made-up paragraphs in a 250 pt box at 18 pt, four styles, with each family's italic cuts
//! installed). Lato and Open Sans are laid out from the font bundle's own files, all four
//! cuts (decision from-file-faces-2026-12-17); Calibri, Cambria and Times New Roman from their
//! measured tables' italic cuts (decision italic-office-cuts-2026-12-17).

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{BodyProperties, Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_drawingml::layout::{lay_out, LineContent};
use ooxml_fonts::testing::{office_with_own_open_sans, repo_office_tables};
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{POWERPOINT, WORD};
use ooxml_text::{DrawingMeasure, Faces, Style};

const PT: f64 = 12700.0;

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

/// Each line's text as PowerPoint's rules lay it out, its trailing blanks left out, with the Open Sans
/// the observing Mac had: 3.003.
fn lines(text: &TextBody, width_pt: f64) -> Vec<String> {
    let measure = TableMeasurer::for_rules(&POWERPOINT, office_with_own_open_sans());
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

fn faces(family: &str) -> Faces<'_> {
    Faces {
        latin: Some(family),
        east_asian: None,
        complex: None,
        symbol: None,
    }
}

/// Every observed box breaks into PowerPoint's lines, in all four styles: Lato and Open Sans
/// from the bundle's files, Calibri and Times New Roman from their clones' cuts (Carlito,
/// Tinos), Cambria from its measured table, the italics from the italic cuts' rows (decision
/// italic-office-cuts-2026-12-17).
#[test]
fn every_observed_box_breaks_where_powerpoint_breaks_it() {
    let observed: serde_json::Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/italic-cuts.json")).expect("italic-cuts.json");
    let mut checked = 0;
    let mut misses = Vec::new();
    for (case, seen) in observed["cases"].as_object().expect("cases") {
        let family = seen["family"].as_str().expect("family");
        let text = observed["texts"][seen["text"].as_str().expect("text")]
            .as_str()
            .expect("a text");
        let style = seen["style"].as_str().expect("style");
        let powerpoint: Vec<String> = seen["lines"]
            .as_array()
            .expect("lines")
            .iter()
            .map(|l| l["text"].as_str().expect("line text").trim_end().to_owned())
            .collect();
        let size = seen["size"].as_f64().expect("size");
        let width = seen["width"].as_f64().expect("width");
        let body = body(family, text, size, style.starts_with("bold"), style.ends_with("italic"));
        if lines(&body, width) != powerpoint {
            misses.push(case.clone());
        }
        checked += 1;
    }
    assert_eq!(checked, 40, "every box");
    // (with advances that were not whole eighths of a point Cambria's mixed italic missed)
    assert!(
        misses.is_empty(),
        "boxes that break otherwise than PowerPoint: {misses:?}"
    );
}

/// The italic is measured with the italic cut's advances, PowerPoint's and Word's chart text
/// alike: other than the upright's and the bold's; for the families
/// that kern under neither (Lato, in Word Open Sans), exactly the sum of the italic cut's advances.
#[test]
fn italic_text_is_measured_with_the_italic_cut() {
    let text = "Wavy kites, jolly owls & 2,816 fizzy yaks.";
    let office = repo_office_tables();
    for family in ["Lato", "Open Sans", "Calibri", "Cambria", "Times New Roman"] {
        let table = office.metrics_for(family).expect("a measured family");
        for style in [Style::ITALIC, Style::BOLD_ITALIC] {
            assert!(table.has_cut(style), "{family} {style:?}");
        }
        for rules in [&POWERPOINT, &WORD] {
            let measure = TableMeasurer::for_rules(rules, repo_office_tables());
            let width = |style| measure.width(text, 20.0, style, faces(family));
            assert!((width(Style::ITALIC) - width(Style::REGULAR)).abs() > 0.1, "{family}");
            assert!((width(Style::BOLD_ITALIC) - width(Style::BOLD)).abs() > 0.1, "{family}");
            // (Windows' Open Sans, which a slide is set by, is kerned and has other advances)
            if family == "Lato" || (family == "Open Sans" && rules.kerning == WORD.kerning) {
                let em: f64 = text
                    .chars()
                    .map(|c| f64::from(table.advance(c, Style::ITALIC).expect("an italic advance")))
                    .sum::<f64>()
                    / f64::from(table.units_per_em);
                assert!((width(Style::ITALIC) - em * 20.0 * 4.0 / 3.0).abs() < 1e-6, "{family}");
            }
        }
    }
}
