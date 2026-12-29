//! Superscript and subscript (`a:rPr@baseline`) laid out and drawn where PowerPoint puts them
//! (`powerpoint/observations/text-superscript.json`, decision text-superscript-2026-12-25): two
//! thirds of the size, not rounded, raised by `baseline` times the size, on a line as tall as
//! its tallest run is set.

use ooxml_drawingml::drawable::{
    BodyProperties, Bullet, Colour, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::{lay_out, Column};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;

const PX: f64 = 4.0 / 3.0;

fn run(text: &str, size: f64, baseline: f64) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            font_size: Some(size),
            font_family: Some("Calibri".into()),
            baseline,
            ..RunProperties::default()
        },
    }
}

fn paragraph(runs: Vec<TextRun>) -> Paragraph {
    Paragraph {
        runs,
        ..Paragraph::default()
    }
}

fn body(paragraphs: Vec<Paragraph>) -> TextBody {
    TextBody {
        paragraphs,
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

fn frame() -> Transform {
    Transform {
        extent_width: 300.0 * 12_700.0,
        extent_height: 300.0 * 12_700.0,
        ..Transform::default()
    }
}

fn column(text: &TextBody) -> Column {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    lay_out(text, &frame(), POWERPOINT.layout(), &measure).columns.remove(0)
}

fn svg(text: &TextBody) -> String {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let mut svg = String::new();
    for element in render_text_body(text, &frame(), &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg
}

/// The numbers `name="..."` says, in order.
fn numbers(svg: &str, name: &str) -> Vec<f64> {
    svg.split(&format!(" {name}=\""))
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect()
}

/// size-14, shift-30000, shift--25000, shift-400, shift-600: the size and the shift the picture says.
#[test]
fn the_picture_says_the_size_and_the_shift() {
    let line = |size: f64, baseline: f64| svg(&body(vec![paragraph(vec![run("H", size, baseline)])]));
    for (size, baseline, set, rise) in [
        (14.0, 30.0, 14.0 * 2.0 / 3.0, 4.2),
        (80.0, 30.0, 160.0 / 3.0, 24.0),
        (80.0, -25.0, 160.0 / 3.0, -20.0),
        (80.0, 0.6, 160.0 / 3.0, 0.8),
    ] {
        let drawn = line(size, baseline);
        assert!((numbers(&drawn, "font-size")[0] - set * PX).abs() < 0.001, "{drawn}");
        assert!(
            (numbers(&drawn, "baseline-shift")[0] - rise * PX).abs() < 0.001,
            "{drawn}"
        );
    }
    assert_eq!(line(80.0, 0.4), line(80.0, 0.0));
}

/// alone-30000, size-24: a line of raised runs alone is as tall as their size and starts as high;
/// beside a run on the baseline nothing changes. bullet-30000: the bullet keeps the full size.
#[test]
fn a_line_is_as_tall_as_its_runs_are_set() {
    let two = |runs: Vec<TextRun>| {
        let of = column(&body(vec![paragraph(runs.clone()), paragraph(runs)]));
        (of.y_start / PX, of.lines[1].baseline / PX, of.text_height / PX)
    };
    let near = |a: (f64, f64, f64), b: (f64, f64, f64)| {
        assert!(
            (a.0 - b.0).abs() + (a.1 - b.1).abs() + (a.2 - b.2).abs() < 1e-6,
            "{a:?} {b:?}"
        );
    };
    let raised = two(vec![run("Hx", 30.0, 30.0)]);
    near(raised, two(vec![run("Hx", 20.0, 0.0)]));
    assert!((raised.1 - 24.0).abs() < 0.5, "{raised:?}");
    near(
        two(vec![run("1", 30.0, 30.0), run("Hx", 30.0, 0.0)]),
        two(vec![run("1Hx", 30.0, 0.0)]),
    );
    let mut listed = paragraph(vec![run("HH", 36.0, 30.0)]);
    listed.properties = ParagraphProperties {
        bullet: Some(Bullet::Char("•".into())),
        ..ParagraphProperties::default()
    };
    let sizes = numbers(&svg(&body(vec![listed])), "font-size");
    assert_eq!(sizes, [48.0, 32.0]);
}

/// mark-highlight-30000, mark-highlight-alone-30000: as high as the line, not raised.
#[test]
fn a_highlight_is_as_high_as_the_line() {
    let marked = |parts: &[(f64, f64)]| {
        let mut runs: Vec<TextRun> = parts.iter().map(|(size, base)| run("HH", *size, *base)).collect();
        runs.last_mut().unwrap().properties.highlight = Some(Colour {
            hex: "#FFFF00".into(),
            alpha: 1.0,
        });
        let drawn = svg(&body(vec![paragraph(runs)]));
        let rect = &drawn[drawn.find("<rect").unwrap()..];
        (numbers(rect, "y")[0], numbers(rect, "height")[0])
    };
    let line = marked(&[(60.0, 0.0), (60.0, 0.0)]);
    assert_eq!(marked(&[(60.0, 0.0), (60.0, 30.0)]), line);
    assert_eq!(marked(&[(60.0, 0.0), (60.0, -25.0)]), line);
    assert_eq!(marked(&[(60.0, 30.0)]), marked(&[(40.0, 0.0)]));
}

/// dist-30000: a space of a distributed line widens to half an em of the size it is set at.
#[test]
fn a_distributed_line_spreads_as_text_of_its_size() {
    let spread = |size: f64, baseline: f64| {
        let mut one = paragraph(vec![run("a b c d", size, baseline)]);
        one.properties.alignment = Some("dist".into());
        column(&body(vec![one])).lines[0].spread.unwrap()
    };
    let (raised, small) = (spread(24.0, 30.0), spread(16.0, 0.0));
    assert!((raised.space - small.space).abs() + (raised.letter - small.letter).abs() < 1e-9);
}

/// stacked-30000, stacked--25000: letters stacked upright stand right of the middle, or left.
#[test]
fn stacked_letters_stand_aside() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let glyphs = |baseline: f64| {
        let mut text = body(vec![paragraph(vec![run("H", 36.0, baseline)])]);
        text.properties.vert = "wordArtVert".into();
        let drawn = svg(&text);
        let stacked = lay_out(&text, &frame(), POWERPOINT.layout(), &measure).stacked.unwrap();
        let glyph = stacked.lines[0].glyphs[0].clone();
        assert!(!drawn.contains("baseline-shift"));
        (glyph.size, glyph.aside / PX, numbers(&drawn, "font-size"))
    };
    assert_eq!(glyphs(0.0), (36.0, 0.0, vec![48.0]));
    let (size, aside, drawn) = glyphs(30.0);
    assert!((size - 24.0).abs() + (aside - 10.8).abs() < 1e-9 && drawn == [32.0]);
    assert!((glyphs(-25.0).1 + 9.0).abs() < 1e-9);
}

/// A sheared italic is drawn as a text of its own, at its raised baseline, sheared about it: 12 pt
/// above the line's, which its face moves less at two thirds of the size.
#[test]
fn a_sheared_superscript_stands_on_its_own_baseline() {
    let rise = |baseline: f64| {
        let mut one = run("H", 40.0, baseline);
        one.properties.italic = true;
        one.properties.font_family = Some("Meiryo".into());
        let drawn = svg(&body(vec![paragraph(vec![run("H", 40.0, 0.0), one])]));
        let at = drawn.find("skewX").expect("sheared");
        let start = drawn[..at].rfind("<text").unwrap();
        assert!(!drawn[start..].contains("baseline-shift"));
        // (a slide's text begins with its line's baseline)
        numbers(&drawn, "y")[0] - numbers(&drawn[start..], "y")[0]
    };
    assert!(rise(0.0).abs() < 0.01 && (rise(30.0) - 12.0 * PX).abs() < 0.01);
}
