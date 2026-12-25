//! Justified slide text drawn by our raster (the patched usvg's text layout) exactly where the
//! layout spread it (`ooxml_drawingml::layout::justify`; decisions justify-just-2026-12-09,
//! justify-dist-2026-12-09): each body is drawn twice, under PowerPoint's rules and under the
//! same rules with justification off, and each glyph's move between the two is what the
//! layout's [`Spread`] adds before it, within 0.01 px. The faces are the open bundle's
//! (Carlito for Calibri, Noto Sans JP for the East Asian text); the move does not depend on
//! them.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::{
    BodyProperties, Colour, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::{lay_out, Justify, LineContent, Spread};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{DrawingRules, Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;
use std::path::PathBuf;

const PT: f64 = 12700.0;

fn faces() -> usvg::fontdb::Database {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let mut db = usvg::fontdb::Database::new();
    for name in ["Carlito-Regular.ttf", "NotoSansJP[wght].ttf"] {
        db.load_font_file(files.join(name)).expect("a bundled face");
    }
    db.set_sans_serif_family("Carlito");
    db
}

fn run(text: &str, highlight: bool, underline: bool) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            font_size: Some(18.0),
            font_family: Some("Calibri".into()),
            font_family_ea: Some("Yu Gothic".into()),
            highlight: highlight.then(|| Colour {
                hex: "#FFFF00".into(),
                alpha: 1.0,
            }),
            underline,
            ..RunProperties::default()
        },
    }
}

fn body(alignment: &str, runs: Vec<TextRun>) -> TextBody {
    TextBody {
        paragraphs: vec![Paragraph {
            runs,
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

fn frame(width_pt: f64) -> Transform {
    Transform {
        extent_width: width_pt * PT,
        extent_height: 300.0 * PT,
        ..Transform::default()
    }
}

/// Each glyph's x and its text, in drawing order, and each decoration's right end.
fn glyphs(
    text: &TextBody,
    frame: &Transform,
    rules: DrawingRules,
    db: &usvg::fontdb::Database,
) -> (Vec<(f64, String)>, Vec<f64>) {
    let options = usvg::Options {
        fontdb: std::sync::Arc::new(db.clone()),
        font_family: "Carlito".into(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(&svg(text, frame, rules), &options).expect("the drawing parses");
    let (mut out, mut decorations) = (Vec::new(), Vec::new());
    collect(tree.root(), &mut out, &mut decorations);
    (out, decorations)
}

/// The body's markup under `rules`.
fn svg(text: &TextBody, frame: &Transform, rules: DrawingRules) -> String {
    let measure = TableMeasurer::for_rules(&rules, repo_office_tables());
    let mut painter = Painter::new(rules, &measure, repo_office_tables());
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="600">"#);
    for element in render_text_body(text, frame, &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg.push_str("</svg>");
    svg
}

fn collect(group: &usvg::Group, out: &mut Vec<(f64, String)>, decorations: &mut Vec<f64>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect(g, out, decorations),
            // a highlight: its right edge, negative (apart from the decorations')
            usvg::Node::Path(path)
                if path.fill().is_some_and(
                    |f| matches!(f.paint(), usvg::Paint::Color(c) if c.red == 255 && c.green == 255 && c.blue == 0),
                ) =>
            {
                decorations.push(-f64::from(path.data().bounds().right()));
            }
            usvg::Node::Text(t) => {
                for span in t.layouted() {
                    for g in &span.positioned_glyphs {
                        out.push((f64::from(g.transform().tx), g.text.clone()));
                    }
                    if let Some(line) = &span.underline {
                        decorations.push(f64::from(line.data().bounds().right()));
                    }
                }
            }
            _ => {}
        }
    }
}

/// What each line's spread adds before each of its characters, in drawing order: nothing
/// before the line's last tab; after it, `letter` a character passed and `space` more a space.
fn expected(text: &TextBody, frame: &Transform) -> Vec<(f64, char)> {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let layout = lay_out(text, frame, POWERPOINT.layout(), &measure);
    let mut out = Vec::new();
    for line in &layout.columns[0].lines {
        let LineContent::Text { segments, .. } = &line.content else {
            continue;
        };
        let whole: String = segments.iter().map(|s| s.text.as_str()).collect();
        let tab = whole.rfind('\t').map_or(0, |k| k + 1);
        let spread = line.spread.unwrap_or(Spread {
            space: 0.0,
            letter: 0.0,
            added: 0.0,
        });
        let mut added = 0.0;
        for (k, ch) in whole.char_indices() {
            if ch == '\t' {
                continue;
            }
            out.push((added, ch));
            if k >= tab {
                added += spread.extra(ch.encode_utf8(&mut [0; 4]));
            }
        }
    }
    out
}

/// The body drawn spread and ragged: each glyph's move against what the layout added before
/// it; returns the largest miss, px, and the decorations' right ends.
fn misses(text: &TextBody, width_pt: f64) -> (f64, Vec<f64>) {
    let db = faces();
    let frame = frame(width_pt);
    let ragged = DrawingRules {
        justify: Justify::Ragged,
        ..POWERPOINT
    };
    let (spread, decorations) = glyphs(text, &frame, POWERPOINT, &db);
    let (plain, _) = glyphs(text, &frame, ragged, &db);
    let want: Vec<(f64, char)> = expected(text, &frame)
        .into_iter()
        .filter(|(_, c)| !c.is_whitespace())
        .collect();
    let drawn = |g: &[(f64, String)]| -> Vec<(f64, String)> {
        g.iter().filter(|(_, t)| !t.trim().is_empty()).cloned().collect()
    };
    let (spread, plain) = (drawn(&spread), drawn(&plain));
    assert_eq!(spread.len(), plain.len());
    assert_eq!(spread.len(), want.len(), "one glyph a character");
    let mut worst: f64 = 0.0;
    for ((s, p), (added, ch)) in spread.iter().zip(&plain).zip(&want) {
        assert!(s.1.starts_with(*ch), "{} drawn for {ch}", s.1);
        worst = worst.max((s.0 - p.0 - added).abs());
    }
    assert!(want.iter().any(|(a, _)| *a > 1.0), "the body is spread");
    (worst, decorations)
}

const PROSE: &str = "The quick brown fox jumps over the lazy dog while seven bold zebras keep running far away.";

#[test]
fn just_spreads_the_spaces_where_the_layout_says() {
    let (worst, _) = misses(&body("just", vec![run(PROSE, false, false)]), 300.0);
    assert!(worst < 0.01, "{worst}");
}

#[test]
fn an_east_asian_line_spreads_its_gaps() {
    let text = "日本語の文章を両端揃えで配置すると行末がそろいます。これは二つ目の文です。";
    let (worst, _) = misses(&body("just", vec![run(text, false, false)]), 300.0);
    assert!(worst < 0.01, "{worst}");
}

#[test]
fn dist_spreads_spaces_and_letters() {
    // its last line ("away.") spread letter by letter too
    let (worst, _) = misses(&body("dist", vec![run(PROSE, false, false)]), 300.0);
    assert!(worst < 0.01, "{worst}");
}

#[test]
fn only_the_text_after_the_last_tab_is_spread() {
    let text = "Intro\tThe quick brown fox jumps over the lazy dog\tand seven bold zebras keep running far away.";
    let (worst, _) = misses(&body("just", vec![run(text, false, false)]), 400.0);
    assert!(worst < 0.01, "{worst}");
}

/// just-highlight (text-justify.json): a highlight covers its run's stretched text; one that
/// ends a line ends at its last glyph, not the letter gap after it.
#[test]
fn a_highlighted_run_keeps_its_glyphs_in_place() {
    let runs = vec![
        run("The quick ", false, false),
        run("brown fox jumps", true, false),
        run(
            " over the lazy dog while seven bold zebras keep running far ",
            false,
            false,
        ),
        run("away.", true, false),
    ];
    let text = body("dist", runs);
    let (worst, edges) = misses(&text, 300.0);
    assert!(worst < 0.01, "{worst}");
    let db = faces();
    let (drawn, _) = glyphs(&text, &frame(300.0), POWERPOINT, &db);
    let highlights: Vec<f64> = edges.iter().filter(|e| **e < 0.0).map(|e| -e).collect();
    assert_eq!(highlights.len(), 2);
    // the first ends where the space after "jumps" starts
    let after = drawn
        .iter()
        .position(|(_, t)| t == "s")
        .map(|k| drawn[k + 1].0)
        .unwrap_or_default();
    assert!((highlights[0] - after).abs() < 0.01, "{} {after}", highlights[0]);
    // the last ends the paragraph's last line at the box's edge (300 pt, 400 px)
    assert!((highlights[1] - 400.0).abs() < 0.01, "{}", highlights[1]);
}

/// just-underline (text-justify.json): an underline ends with the stretched line's last glyph,
/// not the letter gap after it: the last letter is a span of its own, without the gap, as the
/// line is drawn on under a letter's spacing (text-spacing.json).
#[test]
fn an_underline_ends_at_the_last_glyph() {
    let text = body("dist", vec![run("Word", false, true)]);
    let (worst, decorations) = misses(&text, 300.0);
    assert!(worst < 0.01, "{worst}");
    let markup = svg(&text, &frame(300.0), POWERPOINT);
    let last = &markup[markup.rfind("<tspan").expect("a span")..];
    assert!(
        last.contains(">d</tspan>") && !last.contains("letter-spacing"),
        "{last}"
    );
    assert_eq!(markup.matches("letter-spacing").count(), 1, "{markup}");
    // a letter's marks stay on it; joined letters are not cut apart
    let marked = svg(
        &body("dist", vec![run("Worde\u{301}", false, true)]),
        &frame(300.0),
        POWERPOINT,
    );
    assert!(marked.contains(">e\u{301}</tspan>"), "{marked}");
    let joined = svg(
        &body("dist", vec![run("مرحبا", false, true)]),
        &frame(300.0),
        POWERPOINT,
    );
    assert!(joined.contains(">مرحبا</tspan>"), "{joined}");
    // the box is 400 px wide: the line ends there
    let end = decorations.iter().copied().fold(0.0, f64::max);
    assert_eq!(decorations.len(), 2);
    assert!((end - 400.0).abs() < 0.5, "{end}");
}
