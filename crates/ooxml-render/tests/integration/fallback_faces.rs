//! A character the run's face lacks, drawn in the face it is measured in
//! (`powerpoint/observations/symbol-fallback.json`): which spans a line has, their faces and
//! where they stand: a symbol no face of the drawing has the advance of in the middle of its own
//! (`symbols`), the others from their start.

use ooxml_drawingml::drawable::{BodyProperties, Paragraph, RunProperties, TextBody, TextRun, Transform};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;
use ooxml_text::{DrawingMeasure, Faces, Style};

fn svg(text: &str, align: &str, measure: &TableMeasurer) -> String {
    let body = TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: text.into(),
                properties: RunProperties {
                    font_size: Some(30.0),
                    font_family: Some("Open Sans".into()),
                    bold: true,
                    ..RunProperties::default()
                },
            }],
            properties: ooxml_drawingml::drawable::ParagraphProperties {
                alignment: Some(align.into()),
                ..Default::default()
            },
            ..Paragraph::default()
        }],
        properties: BodyProperties {
            margin_left: 0.0,
            margin_right: 0.0,
            ..BodyProperties::default()
        },
    };
    let frame = Transform {
        extent_width: 600.0 * 12_700.0,
        extent_height: 300.0 * 12_700.0,
        ..Transform::default()
    };
    let mut painter = Painter::new(POWERPOINT, measure, repo_office_tables());
    let mut svg = String::new();
    for element in render_text_body(&body, &frame, &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg
}

/// Each span: its x where it states one, its first face and its text.
fn spans(svg: &str) -> Vec<(Option<f64>, String, String)> {
    let value = |tag: &str, name: &str| -> Option<String> {
        let rest = tag.split_once(&format!(" {name}=\""))?.1;
        Some(rest.split('"').next()?.to_owned())
    };
    svg.split("<tspan")
        .skip(1)
        .map(|rest| {
            let (tag, text) = rest.split_once('>').unwrap();
            let family = value(tag, "font-family").unwrap();
            (
                value(tag, "x").map(|x| x.parse().unwrap()),
                family.split(',').next().unwrap().trim_matches('\'').to_owned(),
                text.split('<').next().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_missing_character_is_a_span_of_its_own_where_the_layout_put_it() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let faces = Faces {
        latin: Some("Open Sans"),
        ..Faces::default()
    };
    let width = |text: &str| measure.width(text, 30.0, Style::BOLD, faces);
    let total = width("AV → To ✓");
    for (align, left) in [("l", 0.0), ("ctr", (800.0 - total) / 2.0), ("r", 800.0 - total)] {
        let found = spans(&svg("AV → To ✓", align, &measure));
        let expected = [
            ("Open Sans", "AV ", 0.0),
            ("Times New Roman", "→", width("AV ")),
            ("Open Sans", " To ", width("AV →")),
            ("Segoe UI Symbol", "✓", width("AV → To ") + width("✓") / 2.0),
        ];
        assert_eq!(found.len(), expected.len(), "{found:?}");
        for ((x, face, text), (own, letters, at)) in found.iter().zip(expected) {
            assert_eq!((face.as_str(), text.as_str()), (own, letters));
            assert!((x.unwrap() - left - at).abs() < 0.001, "{align} {found:?}");
        }
    }
}

/// A line whose face has every character, or one ordered from right to left, is not cut.
#[test]
fn a_line_that_lacks_nothing_or_runs_right_to_left_is_one_span() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    for text in ["AV ≤ To", "жаба", "אבג → דה"] {
        let found = spans(&svg(text, "l", &measure));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].1, "Open Sans");
    }
}

/// PowerPoint draws the face's own hyphen for a no-break one (`powerpoint/observations/no-room.json`):
/// so does the drawing, in the run's span. A word joiner takes no room of the line.
#[test]
fn a_no_break_hyphen_is_drawn_as_the_hyphen() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let found = spans(&svg("non\u{2011}stop", "l", &measure));
    assert_eq!(found, spans(&svg("non-stop", "l", &measure)));
    assert_eq!(found[0].2, "non-stop");
    let starts = |text: &str| spans(&svg(text, "ctr", &measure))[0].0;
    assert_eq!(starts("0\u{2060}–\u{2060}3"), starts("0–3"));
}
