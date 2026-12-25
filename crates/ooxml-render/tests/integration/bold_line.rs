//! Bold text in a face that has no bold of its own (decision bold-without-cut-2026-12-25): the
//! line round its letters, in the text's colour, as wide as PowerPoint's
//! (`crates/ooxml-oracle/powerpoint/observations/bold-without-cut.json`).

use ooxml_drawingml::drawable::{
    BodyProperties, Colour, Paragraph, RunProperties, TextBody, TextOutline, TextRun, Transform,
};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT, WORD};
use ooxml_scene::markup::write_element;

const PT: f64 = 12700.0;

fn colour(hex: &str, alpha: f64) -> Colour {
    Colour { hex: hex.into(), alpha }
}

/// Text of 30 pt, whose line is 0.72 pt (0.96 px) wide.
fn run(family: &str, bold: bool) -> RunProperties {
    RunProperties {
        font_size: Some(30.0),
        font_family: Some(family.into()),
        bold,
        colour: Some(colour("#336699", 1.0)),
        ..RunProperties::default()
    }
}

fn drawn(properties: RunProperties, word: bool) -> String {
    let rules = if word { WORD } else { POWERPOINT };
    let text = TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: "Harbour".into(),
                properties,
            }],
            ..Paragraph::default()
        }],
        properties: BodyProperties {
            auto_fit: "noAutofit".into(),
            ..BodyProperties::default()
        },
    };
    let frame = Transform {
        extent_width: 500.0 * PT,
        extent_height: 100.0 * PT,
        ..Transform::default()
    };
    let measure = TableMeasurer::for_rules(&rules, repo_office_tables());
    let mut painter = Painter::new(rules, &measure, repo_office_tables());
    let mut svg = String::new();
    for element in render_text_body(&text, &frame, &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg
}

const LINE: &str = r##"stroke="#336699" stroke-width="0.96" stroke-miterlimit="10""##;

/// The cut is asked for as itself, not as bold, which a viewer would thicken again.
#[test]
fn a_light_face_s_bold_has_a_line_of_its_colour_round_it() {
    let bold = drawn(run("Open Sans Light", true), false);
    assert!(bold.contains(LINE), "{bold}");
    assert!(
        bold.contains(r#"font-weight="300""#) && !bold.contains("bold"),
        "{bold}"
    );
    // but for the line it is the plain text, at the same places
    let plain = drawn(run("Open Sans Light", false), false);
    assert_eq!(bold.replace(&format!(" {LINE}"), ""), plain);
}

#[test]
fn text_that_is_bold_enough_or_has_a_bold_has_no_line() {
    for family in ["Open Sans SemiBold", "Open Sans", "Arial", "Courier New"] {
        assert!(!drawn(run(family, true), false).contains("stroke"), "{family}");
    }
    let word = drawn(run("Open Sans Light", true), true);
    assert!(!word.contains("stroke"), "{word}");
}

#[test]
fn a_see_through_bold_has_a_see_through_line() {
    let mut half = run("Open Sans Light", true);
    half.colour = Some(colour("#336699", 0.5));
    let svg = drawn(half, false);
    assert!(svg.contains(&format!(r#"{LINE} stroke-opacity="0.5""#)), "{svg}");
}

/// An outline of the text's own goes round the thickened letters: wider by their line. Letters
/// with no fill keep the outline they state.
#[test]
fn an_outline_of_the_text_goes_round_the_line() {
    let mut outlined = run("Open Sans Light", true);
    outlined.outline = Some(TextOutline {
        width: PT * 0.75,
        colour: colour("#FF0000", 1.0),
    });
    let svg = drawn(outlined.clone(), false);
    assert!(svg.contains(r##"stroke="#FF0000" stroke-width="1.96""##), "{svg}");
    assert_eq!(svg.matches("stroke-width").count(), 1);
    outlined.colour = None;
    let svg = drawn(outlined, false);
    assert!(svg.contains(r#"stroke-width="1""#), "{svg}");
}
