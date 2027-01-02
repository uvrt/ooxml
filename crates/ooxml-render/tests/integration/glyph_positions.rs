//! Text in a face the drawing has no copy of, drawn where the layout (PowerPoint's measured
//! widths) put each glyph (decision glyph-positions-absent-faces-2026-12-15): each body is
//! drawn by our raster (the patched usvg) in the open bundle's faces, standing in for faces it
//! lacks (Trebuchet MS, Gill Sans MT, Tahoma, Aptos), and each glyph's x is compared with the
//! advances the layout measured before it, within 0.01 px. A face whose substitute has its
//! very advances (Calibri, Arial), a face the drawing holds and Word's text flow as before.

#![allow(clippy::expect_used, clippy::indexing_slicing, clippy::unwrap_used)]

use ooxml_drawingml::drawable::{
    BodyProperties, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::{lay_out, Anchor, LineContent};
use ooxml_drawingml::text::TabStop;
use ooxml_fonts::testing::{office_with_own_open_sans, repo_office_tables};
use ooxml_fonts::FaceResolver;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{DrawingRules, GlyphPositions, Painter, TableMeasurer, POWERPOINT, WORD};
use ooxml_scene::markup::write_element;
use ooxml_text::{DrawingMeasure, Faces};
use std::path::PathBuf;
use std::sync::Arc;

const PT: f64 = 12700.0;
const PX: f64 = 4.0 / 3.0;
const SIZE: f64 = 18.0;
const ABSENT: [&str; 4] = ["Trebuchet MS", "Gill Sans MT", "Tahoma", "Aptos"];
const PROSE: &str = "The quick brown fox jumps over the lazy dog while seven bold zebras keep running far away.";

fn faces() -> usvg::fontdb::Database {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let mut db = usvg::fontdb::Database::new();
    for name in [
        "Arimo[wght].ttf",
        "Carlito-Regular.ttf",
        "NotoSansJP[wght].ttf",
        "OpenSans-Regular.ttf",
    ] {
        db.load_font_file(files.join(name)).expect("a bundled face");
    }
    db.set_sans_serif_family("Arimo");
    db
}

fn run(family: &str, text: &str) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            font_size: Some(SIZE),
            font_family: Some(family.into()),
            font_family_ea: Some("Yu Gothic".into()),
            ..RunProperties::default()
        },
    }
}

fn body(alignment: &str, stops: &[(f64, &str)], runs: Vec<TextRun>) -> TextBody {
    TextBody {
        paragraphs: vec![Paragraph {
            runs,
            properties: ParagraphProperties {
                alignment: Some(alignment.into()),
                tab_stops: stops
                    .iter()
                    .map(|(pt, align)| TabStop {
                        position: pt * PT,
                        align: (*align).into(),
                    })
                    .collect(),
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

/// The body's markup under `rules`, the deck embedding `held` (family keys).
fn svg(text: &TextBody, frame: &Transform, rules: DrawingRules, held: &[&str]) -> String {
    let measure = TableMeasurer::for_rules(&rules, office_with_own_open_sans());
    let mut painter = Painter::new(rules, &measure, office_with_own_open_sans());
    if !held.is_empty() {
        let office = repo_office_tables();
        let table = &office.bundle_faces()["lato"];
        let embedded = held.iter().map(|h| ((*h).to_owned(), Arc::clone(table))).collect();
        painter.faces = Some(Arc::new(FaceResolver::new(embedded, repo_office_tables())));
    }
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="600">"#);
    for element in render_text_body(text, frame, &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg.push_str("</svg>");
    svg
}

/// Each drawn glyph's x and its text, in drawing order (blanks left out).
fn glyphs(svg: &str) -> Vec<(f64, String)> {
    let options = usvg::Options {
        fontdb: std::sync::Arc::new(faces()),
        font_family: "Arimo".into(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).expect("the drawing parses");
    let mut out = Vec::new();
    collect(tree.root(), &mut out);
    out.retain(|(_, t)| !t.trim().is_empty());
    out
}

fn collect(group: &usvg::Group, out: &mut Vec<(f64, String)>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect(g, out),
            usvg::Node::Text(t) => {
                for span in t.layouted() {
                    for g in &span.positioned_glyphs {
                        out.push((f64::from(g.transform().tx), g.text.clone()));
                    }
                }
            }
            _ => {}
        }
    }
}

fn run_faces(p: &RunProperties) -> Faces<'_> {
    Faces {
        latin: p.font_family.as_deref(),
        east_asian: p.font_family_ea.as_deref(),
        complex: None,
        symbol: None,
    }
}

/// Where the layout puts each character of the body's lines, x and character, in order:
/// a line's left edge (its anchor less its measured width), then each character after the
/// width of the text before it in its run (measured whole, the kerning into it included) and what
/// the line's spread adds; after a tab, its chunk's left edge by the stop's alignment.
fn expected(text: &TextBody, frame: &Transform) -> Vec<(f64, char)> {
    let measure = TableMeasurer::for_rules(&POWERPOINT, office_with_own_open_sans());
    let layout = lay_out(text, frame, POWERPOINT.layout(), &measure);
    let paragraph = &text.paragraphs[0];
    let width = |s: &str, p: &RunProperties| measure.width(s, SIZE, p.style(), run_faces(p));
    let mut out = Vec::new();
    for line in &layout.columns[0].lines {
        let LineContent::Text { segments, .. } = &line.content else {
            continue;
        };
        // the line cut into chunks at its tabs: each chunk's pieces, (text, run)
        let mut chunks: Vec<Vec<(String, &RunProperties)>> = vec![Vec::new()];
        for s in segments {
            let p = &paragraph.runs[s.run].properties;
            for (k, part) in s.text.split('\t').enumerate() {
                if k > 0 {
                    chunks.push(Vec::new());
                }
                chunks.last_mut().unwrap().push((part.to_owned(), p));
            }
        }
        let last = chunks.len() - 1;
        let spread = line.spread.unwrap_or(ooxml_drawingml::layout::Spread {
            space: 0.0,
            letter: 0.0,
            added: 0.0,
        });
        let advance = |chunk: &[(String, &RunProperties)], spread_it: bool| -> f64 {
            chunk
                .iter()
                .map(|(t, p)| width(t, p) + if spread_it { spread.extra(t) } else { 0.0 })
                .sum()
        };
        let whole: f64 = chunks.iter().enumerate().map(|(i, c)| advance(c, i == last)).sum();
        let mut left = match line.anchor {
            Anchor::Start => line.x,
            Anchor::Middle => line.x - whole / 2.0,
            Anchor::End => line.x - whole,
        };
        let stops = &paragraph.properties.tab_stops;
        let mut stop = 0;
        for (i, chunk) in chunks.iter().enumerate() {
            let spread_it = i == last;
            if i > 0 {
                let tab = &stops[stop];
                stop += 1;
                let at = tab.position / PT * PX;
                let w = advance(chunk, spread_it);
                left = match tab.align.as_str() {
                    "ctr" => at - w / 2.0,
                    "r" => at - w,
                    _ => at,
                };
            }
            for (t, p) in chunk {
                let mut added = 0.0;
                for (k, ch) in t.char_indices() {
                    // the text up to and with it, less its own advance: the kerning before it
                    let through = &t[..k + ch.len_utf8()];
                    out.push((
                        left + width(through, p) - width(&t[k..k + ch.len_utf8()], p) + added,
                        ch,
                    ));
                    if spread_it {
                        added += spread.extra(ch.encode_utf8(&mut [0; 4]));
                    }
                }
                left += width(t, p) + if spread_it { spread.extra(t) } else { 0.0 };
            }
        }
    }
    out
}

/// The largest miss, px, between each drawn glyph and where the layout put it, over the
/// characters `checked` keeps.
fn worst(text: &TextBody, width_pt: f64, checked: impl Fn(char) -> bool) -> f64 {
    let frame = frame(width_pt);
    let drawn = glyphs(&svg(text, &frame, POWERPOINT, &[]));
    let want: Vec<(f64, char)> = expected(text, &frame)
        .into_iter()
        .filter(|(_, c)| !c.is_whitespace())
        .collect();
    assert_eq!(drawn.len(), want.len(), "one glyph a character");
    let mut worst: f64 = 0.0;
    let mut compared = 0;
    for ((x, t), (at, ch)) in drawn.iter().zip(&want) {
        assert!(t.starts_with(*ch), "{t} drawn for {ch}");
        if checked(*ch) {
            worst = worst.max((x - at).abs());
            compared += 1;
        }
    }
    assert!(compared > 10, "glyphs compared");
    worst
}

#[test]
fn powerpoint_positions_absent_faces_and_word_does_not() {
    assert_eq!(POWERPOINT.glyph_positions, GlyphPositions::AbsentFaces);
    assert_eq!(WORD.glyph_positions, GlyphPositions::Never);
}

#[test]
fn ragged_centred_right_and_justified_lines_land_where_laid_out() {
    for face in ABSENT {
        for alignment in ["l", "ctr", "r", "just"] {
            let text = body(alignment, &[], vec![run(face, PROSE)]);
            let miss = worst(&text, 300.0, |_| true);
            assert!(miss < 0.01, "{face} {alignment}: {miss}");
        }
    }
}

#[test]
fn chunks_after_centred_and_right_tabs_land_where_laid_out() {
    for face in ABSENT {
        let text = body(
            "l",
            &[(150.0, "ctr"), (400.0, "r")],
            vec![run(face, "Item\tCentred words here\tRight words")],
        );
        let miss = worst(&text, 500.0, |_| true);
        assert!(miss < 0.01, "{face}: {miss}");
    }
}

/// A line of three runs (Trebuchet MS, Arial, Japanese): the absent face's glyphs, and where
/// each run starts, as laid out; Arial flows in Arimo, measured to its advances.
#[test]
fn a_mixed_line_keeps_each_run_where_laid_out() {
    let runs = vec![
        run("Trebuchet MS", "Mixed faces: "),
        run("Arial", "then Arial "),
        run("Trebuchet MS", "日本語"),
    ];
    let text = body("l", &[], runs);
    let frame = frame(500.0);
    let drawn = glyphs(&svg(&text, &frame, POWERPOINT, &[]));
    let want: Vec<(f64, char)> = expected(&text, &frame)
        .into_iter()
        .filter(|(_, c)| !c.is_whitespace())
        .collect();
    assert_eq!(drawn.len(), want.len());
    // Trebuchet MS's glyphs ("Mixed faces:"), and the first of the other runs
    assert_eq!((want[11].1, want[20].1), ('t', '日'));
    let checked = [0..12, 20..21];
    for range in checked {
        for k in range {
            let miss = (drawn[k].0 - want[k].0).abs();
            assert!(miss < 0.01, "{} at {k}: {miss}", want[k].1);
        }
    }
}

/// A face measured to its substitute's very advances, a face the drawing holds and Word's text
/// draw as without the rule; an absent face's does not.
#[test]
fn exact_held_and_word_faces_flow_as_before() {
    let never = DrawingRules {
        glyph_positions: GlyphPositions::Never,
        ..POWERPOINT
    };
    let frame = frame(300.0);
    for face in ["Calibri", "Arial", "Lato"] {
        let text = body("just", &[], vec![run(face, PROSE)]);
        assert_eq!(
            svg(&text, &frame, POWERPOINT, &[]),
            svg(&text, &frame, never, &[]),
            "{face}"
        );
    }
    let text = body("ctr", &[], vec![run("Trebuchet MS", PROSE)]);
    assert_eq!(
        svg(&text, &frame, POWERPOINT, &["trebuchet ms"]),
        svg(&text, &frame, never, &["trebuchet ms"])
    );
    assert_ne!(svg(&text, &frame, POWERPOINT, &[]), svg(&text, &frame, never, &[]));
    let word = DrawingRules {
        glyph_positions: GlyphPositions::Never,
        ..WORD
    };
    assert_eq!(svg(&text, &frame, WORD, &[]), svg(&text, &frame, word, &[]));
}

/// An underlined or struck-through run, and a face measured by a stand-in's table (Google Sans,
/// in Calibri's), flow as before (decisions Q1, Q2 of the design).
#[test]
fn decorated_runs_and_stand_in_faces_flow_as_before() {
    let never = DrawingRules {
        glyph_positions: GlyphPositions::Never,
        ..POWERPOINT
    };
    let frame = frame(300.0);
    let mut underlined = run("Tahoma", PROSE);
    underlined.properties.underline = true;
    let mut struck = run("Tahoma", PROSE);
    struck.properties.strikethrough = true;
    for r in [underlined, struck, run("Google Sans", PROSE)] {
        let text = body("l", &[], vec![r]);
        assert_eq!(svg(&text, &frame, POWERPOINT, &[]), svg(&text, &frame, never, &[]));
    }
}

/// Open Sans in the 3.003 the bundle ships, here an application's own, is drawn as itself,
/// unpositioned, its glyphs landing where the layout put them: its table is the file's advances. (The
/// bundle's is set by those of Windows' version; `eighths.rs` has where its letters stand.)
#[test]
fn a_bundled_face_flows_where_laid_out() {
    for alignment in ["l", "ctr", "r", "just"] {
        let text = body(alignment, &[], vec![run("Open Sans", PROSE)]);
        let never = DrawingRules {
            glyph_positions: GlyphPositions::Never,
            ..POWERPOINT
        };
        assert_eq!(
            svg(&text, &frame(300.0), POWERPOINT, &[]),
            svg(&text, &frame(300.0), never, &[])
        );
        let miss = worst(&text, 300.0, |_| true);
        assert!(miss < 0.01, "Open Sans {alignment}: {miss}");
    }
}

/// A sheared italic (MS Gothic has no italic cut: drawn slanted; its Latin text measured with
/// its own table, drawn in Noto Sans JP) carries its positions.
#[test]
fn a_sheared_italic_carries_its_positions() {
    let mut r = run("MS Gothic", "Slanted words in a face with no italic");
    r.properties.italic = true;
    let text = body("l", &[], vec![r]);
    let markup = svg(&text, &frame(400.0), POWERPOINT, &[]);
    assert!(markup.contains("skewX"), "{markup}");
    let miss = worst(&text, 400.0, |_| true);
    assert!(miss < 0.01, "{miss}");
}
