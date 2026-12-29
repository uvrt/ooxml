//! A slide's text drawn by our raster where the layout put it (decision text-eighths-2026-12-29):
//! each letter by its rounded advance, kerned only where the layout kerned it, whatever the face
//! says; a line under text as long as the text was laid out. Text that states no such rule
//! (Word's, a chart's) is drawn as before.

use ooxml_drawingml::drawable::{
    BodyProperties, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::{lay_out, Anchor};
use ooxml_drawingml::text::Kern;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;
use ooxml_text::{DrawingMeasure, Faces, Style};
use std::path::PathBuf;

const PX: f64 = 4.0 / 3.0;
const PT: f64 = 12700.0;
/// The box's width, px.
const WIDTH: f64 = 700.0;
/// Pairs both faces kern, and rounding that adds up.
const TEXT: &str = "AVATo Wavy Tomato Yaks To Two";

const UNKERNED: Kern = Kern::From(None);
const KERNED: Kern = Kern::From(Some(12.0));

fn body(text: &str, alignment: &str, size: f64, kern: Kern, underline: bool) -> TextBody {
    TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: text.into(),
                properties: RunProperties {
                    font_size: Some(size),
                    font_family: Some("Calibri".into()),
                    kern,
                    underline,
                    ..RunProperties::default()
                },
            }],
            properties: ParagraphProperties {
                alignment: Some(alignment.into()),
                ..ParagraphProperties::default()
            },
            ..Paragraph::default()
        }],
        properties: BodyProperties {
            margin_left: 0.0,
            margin_right: 0.0,
            auto_fit: "noAutofit".into(),
            ..BodyProperties::default()
        },
    }
}

fn frame() -> Transform {
    Transform {
        extent_width: WIDTH / PX * PT,
        extent_height: 300.0 * PT,
        ..Transform::default()
    }
}

fn measure() -> TableMeasurer {
    TableMeasurer::for_rules(&POWERPOINT, repo_office_tables())
}

fn svg(text: &TextBody) -> String {
    let measure = measure();
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="600">"#);
    for element in render_text_body(text, &frame(), &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg.push_str("</svg>");
    svg
}

/// Each glyph's x, blanks left out, and each underline's left and right end.
fn drawn(svg: &str) -> (Vec<f64>, Vec<(f64, f64)>) {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let mut db = usvg::fontdb::Database::new();
    db.load_font_file(files.join("Carlito-Regular.ttf")).unwrap();
    db.set_sans_serif_family("Carlito");
    let options = usvg::Options {
        fontdb: std::sync::Arc::new(db),
        font_family: "Carlito".into(),
        ..usvg::Options::default()
    };
    let (mut glyphs, mut lines) = (Vec::new(), Vec::new());
    collect(
        usvg::Tree::from_str(svg, &options).unwrap().root(),
        &mut glyphs,
        &mut lines,
    );
    (glyphs, lines)
}

fn collect(group: &usvg::Group, glyphs: &mut Vec<f64>, lines: &mut Vec<(f64, f64)>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect(g, glyphs, lines),
            usvg::Node::Text(t) => {
                for span in t.layouted() {
                    let seen = span.positioned_glyphs.iter().filter(|g| !g.text.trim().is_empty());
                    glyphs.extend(seen.map(|g| f64::from(g.transform().tx)));
                    lines.extend(span.underline.iter().map(|l| {
                        let b = l.data().bounds();
                        (f64::from(b.left()), f64::from(b.right()))
                    }));
                }
            }
            _ => {}
        }
    }
}

/// Where the one line of `text` starts and how wide it is laid out, px.
fn laid(text: &TextBody) -> (f64, f64) {
    let measure = measure();
    let layout = lay_out(text, &frame(), POWERPOINT.layout(), &measure);
    let line = &layout.columns[0].lines[0];
    let left = match line.anchor {
        Anchor::Start => line.x,
        Anchor::Middle => line.x - line.width / 2.0,
        Anchor::End => line.x - line.width,
    };
    (left, line.width)
}

/// Where the layout put each letter of `text` but the blanks, px.
fn expected(text: &TextBody, size: f64, kerned: bool) -> Vec<f64> {
    let measure = measure();
    let faces = Faces {
        latin: Some("Calibri"),
        ..Faces::default()
    };
    let width = |t: &str| measure.width_in_eighths(t, size, Style::REGULAR, faces, kerned);
    let (left, _) = laid(text);
    let whole = &text.paragraphs[0].runs[0].text;
    let letters = whole.char_indices().filter(|(_, c)| !c.is_whitespace());
    letters
        .map(|(at, c)| {
            let end = at + c.len_utf8();
            left + width(&whole[..end]) - width(&whole[at..end])
        })
        .collect()
}

#[test]
fn every_letter_stands_where_it_was_laid_out() {
    for text in [TEXT, "Жук та їжак, Ωμέγα"] {
        for (size, advances, kerned) in [
            (10.5, KERNED, false),
            (9.0, UNKERNED, false),
            (28.0, KERNED, true),
            (28.0, UNKERNED, false),
        ] {
            for alignment in ["l", "ctr", "r"] {
                let body = body(text, alignment, size, advances, false);
                let (glyphs, _) = drawn(&svg(&body));
                let want = expected(&body, size, kerned);
                assert_eq!(glyphs.len(), want.len());
                for (i, (x, at)) in glyphs.iter().zip(&want).enumerate() {
                    assert!((x - at).abs() < 0.01, "{text} {size} {alignment} {i}: {x} {at}");
                }
            }
        }
    }
}

/// A line under a text is one, from where the text is laid out to its end, and the letters over it
/// stand within a quarter of a pixel of their places, not kerned where the layout does not.
#[test]
fn underlined_text_starts_and_ends_where_it_was_laid_out() {
    for (size, advances, kerned) in [(10.5, KERNED, false), (28.0, UNKERNED, false)] {
        for alignment in ["l", "ctr", "r"] {
            let body = body(TEXT, alignment, size, advances, true);
            let markup = svg(&body);
            assert!(markup.contains("font-kerning:none"), "{markup}");
            let (glyphs, lines) = drawn(&markup);
            let (left, width) = laid(&body);
            assert_eq!(lines.len(), 1, "one line: {lines:?}");
            assert!((lines[0].0 - left).abs() < 0.05 && (lines[0].1 - left - width).abs() < 0.05);
            for (x, at) in glyphs.iter().zip(expected(&body, size, kerned)) {
                assert!((x - at).abs() < 0.25, "{size} {alignment}: {x} {at}");
            }
        }
    }
}

/// The run's size says whether a superscript is kerned, not the two thirds it is set at (lines-a:
/// `kern-super|Calibri|14|1200`): at 14 pt from 12 on it is.
#[test]
fn a_superscript_is_kerned_by_its_runs_size() {
    let width = |size, baseline| {
        let mut text = body("AVA", "l", size, KERNED, false);
        text.paragraphs[0].runs[0].properties.baseline = baseline;
        laid(&text).1 / PX
    };
    // PowerPoint for Mac: the third letter starts at 9.778 pt; an A at 9.33 pt is 5.375 wide
    assert!(
        (width(14.0, 30.0) - 9.778 - 5.375).abs() < 0.01,
        "{}",
        width(14.0, 30.0)
    );
    assert!(
        (width(11.0, 0.0) - 2.0 * 6.375 - 6.25).abs() < 0.01,
        "{}",
        width(11.0, 0.0)
    );
}

/// Text of no slide flows in its face, one `x` a line.
#[test]
fn other_text_flows_as_before() {
    let markup = svg(&body(TEXT, "l", 28.0, Kern::Always, false));
    assert!(!markup.contains("font-kerning"), "{markup}");
    assert!(markup.contains(r#"<tspan x="0" "#), "{markup}");
}
