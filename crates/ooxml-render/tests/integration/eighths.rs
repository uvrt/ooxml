//! A slide's text, and its charts', drawn by our raster where the layout put it (decision text-eighths-2026-12-29):
//! each run on a line starts and ends where it was laid out and no letter between stands further
//! than 0.4 px from its place, kerned only where the layout kerned it; a line under text is as long
//! as the text was laid out. Text that states no such rule
//! (Word's) is drawn as before.

use ooxml_drawingml::drawable::{
    BodyProperties, Colour, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::metrics::setting;
use ooxml_drawingml::layout::{lay_out, Anchor, LineContent};
use ooxml_drawingml::text::Kern;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;
use ooxml_text::widths_on_line;
use std::path::PathBuf;

const PX: f64 = 4.0 / 3.0;
const PT: f64 = 12700.0;
/// The box's width, px.
const WIDTH: f64 = 700.0;
/// Pairs both faces kern, and rounding that adds up.
const TEXT: &str = "AVATo Wavy Tomato Yaks To Two";

type Pairs = Vec<(f64, f64)>;

/// Several lines at most sizes.
const PROSE: &str = "Every depot keeps its own list of open orders, and each evening the planners in Tolworth compare \
                     the lists, move Vans between Wavy Lane and Ayton; AVG 14.7% of 2,816 To follow.";

const UNKERNED: Kern = Kern::From(None);
const KERNED: Kern = Kern::From(Some(12.0));
/// A chart's title, and its axis' labels.
const CHART_KERNED: Kern = Kern::ExactFrom(Some(12.0));
const CHART_UNKERNED: Kern = Kern::ExactFrom(None);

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

/// Each glyph's x and y, blanks left out, and each underline's left and right end.
fn drawn(svg: &str) -> (Pairs, Pairs) {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    static FACES: std::sync::OnceLock<std::sync::Arc<usvg::fontdb::Database>> = std::sync::OnceLock::new();
    let faces = FACES.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        for name in [
            "Carlito-Regular.ttf",
            "Arimo[wght].ttf",
            "Tinos-Regular.ttf",
            "OpenSans-Regular.ttf",
        ] {
            db.load_font_file(files.join(name)).unwrap();
        }
        db.set_sans_serif_family("Carlito");
        std::sync::Arc::new(db)
    });
    let options = usvg::Options {
        fontdb: std::sync::Arc::clone(faces),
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

fn collect(group: &usvg::Group, glyphs: &mut Pairs, lines: &mut Pairs) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect(g, glyphs, lines),
            usvg::Node::Text(t) => {
                for span in t.layouted() {
                    let seen = span.positioned_glyphs.iter().filter(|g| !g.text.trim().is_empty());
                    glyphs.extend(seen.map(|g| (f64::from(g.transform().tx), f64::from(g.transform().ty))));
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

/// Where the layout put each letter of `text`'s lines but the blanks, px, and its line's number.
fn expected(text: &TextBody) -> Vec<(f64, usize)> {
    let measure = measure();
    let layout = lay_out(text, &frame(), POWERPOINT.layout(), &measure);
    let run = &text.paragraphs[0].runs[0].properties;
    let set = setting(run, run.font_size.unwrap());
    let mut out = Vec::new();
    for (n, line) in layout.columns[0].lines.iter().enumerate() {
        let LineContent::Text { segments, .. } = &line.content else {
            continue;
        };
        let words = &segments[0].text;
        let extra = |t: &str| line.spread.map_or(0.0, |s| s.extra(t));
        let left = match line.anchor {
            Anchor::Start => line.x,
            Anchor::Middle => line.x - line.width / 2.0,
            Anchor::End => line.x - line.width,
        };
        for (at, c) in words.char_indices().filter(|(_, c)| !c.is_whitespace()) {
            let end = at + c.len_utf8();
            let before = set.width(&words[..end], &measure) - set.width(&words[at..end], &measure);
            out.push((left + before + extra(&words[..at]), n));
        }
    }
    out
}

/// How far the furthest letter of `text` is drawn from its place, px; the first of each line stands
/// on its own.
fn furthest(text: &TextBody, case: &str) -> f64 {
    let (glyphs, _) = drawn(&svg(text));
    let want = expected(text);
    assert_eq!(glyphs.len(), want.len(), "{case}");
    let mut worst: f64 = 0.0;
    let mut line = usize::MAX;
    for ((x, _), (at, n)) in glyphs.iter().zip(&want) {
        let miss = (x - at).abs();
        assert!(*n == line || miss < 0.02, "{case}: line {n} starts {miss} off");
        (line, worst) = (*n, worst.max(miss));
    }
    worst
}

/// No letter stands more than 0.4 px from where it was laid out (the rest is the raster's own
/// single precision): four faces, 8 to 40 pt, kerned from 12 pt or never, left, centred, right-aligned
/// and justified, underlined or not. The first letter of each line, and where a line ends, are exact.
#[test]
fn letters_stand_where_they_were_laid_out() {
    let mut furthest_of_all: f64 = 0.0;
    for face in ["Calibri", "Arial", "Times New Roman", "Open Sans"] {
        for half_points in (16..=80).step_by(3) {
            let size = f64::from(half_points) / 2.0;
            for (alignment, underline) in [("l", false), ("just", false), ("l", true), ("ctr", false), ("r", true)] {
                for kern in [KERNED, UNKERNED, CHART_KERNED, CHART_UNKERNED] {
                    let mut text = body(PROSE, alignment, size, kern, underline);
                    text.paragraphs[0].runs[0].properties.font_family = Some(face.into());
                    let case = format!("{face} {size} {alignment} {underline} {kern:?}");
                    let worst = furthest(&text, &case);
                    assert!(worst < 0.42, "{case}: {worst}");
                    furthest_of_all = furthest_of_all.max(worst);
                }
            }
        }
    }
    assert!(furthest_of_all > 0.2, "the test sees letters move: {furthest_of_all}");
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

/// A line under a run is one from where the run starts on the line to where it ends, or its pieces meet.
#[test]
fn an_underline_runs_from_the_first_letter_to_the_last() {
    for (size, kern) in [(10.5, KERNED), (28.0, UNKERNED)] {
        for alignment in ["l", "ctr", "r"] {
            let text = body(TEXT, alignment, size, kern, true);
            let markup = svg(&text);
            assert!(markup.contains("font-kerning:none"), "{markup}");
            let (_, lines) = drawn(&markup);
            let (left, width) = laid(&text);
            let ends = (lines[0].0, lines[lines.len() - 1].1);
            assert!(
                (ends.0 - left).abs() < 0.05 && (ends.1 - left - width).abs() < 0.05,
                "{lines:?}"
            );
            assert!(
                lines.windows(2).all(|two| (two[0].1 - two[1].0).abs() < 0.05),
                "{lines:?}"
            );
        }
    }
}

/// A text with nothing kerned in it says so once; where a run is kerned, each that is not says it.
#[test]
fn unkerned_text_says_so_once() {
    let words = |kern| svg(&body(PROSE, "l", 18.0, kern, false));
    assert_eq!(words(UNKERNED).matches("font-kerning:none").count(), 1);
    assert_eq!(words(KERNED).matches("font-kerning:none").count(), 0);
    assert_eq!(words(CHART_KERNED).matches("font-kerning:none").count(), 0);
    let label = words(CHART_UNKERNED);
    assert_eq!(label.matches("font-kerning:none").count(), 1);
    assert!(
        !label.contains("letter-spacing"),
        "its letters stand where they flow: {label}"
    );
    let mut both = body("AVATo ", "l", 18.0, KERNED, false);
    let mut plain = both.paragraphs[0].runs[0].clone();
    plain.properties.kern = UNKERNED;
    both.paragraphs[0].runs.push(plain);
    let markup = svg(&both);
    let first = markup.find("AVATo ").unwrap();
    assert_eq!(markup.matches("font-kerning:none").count(), 1, "{markup}");
    assert!(!markup[..first].contains("font-kerning"), "{markup}");
}

/// Text of no slide flows in its face, one `x` a line.
#[test]
fn other_text_flows_as_before() {
    let markup = svg(&body(TEXT, "l", 28.0, Kern::Always, false));
    assert!(!markup.contains("font-kerning"), "{markup}");
    assert!(markup.contains(r#"<tspan x="0" "#), "{markup}");
}

/// A line whose runs differ in all that two kerned runs may: each starts at one place for the line's
/// width, its alignment, its highlight, the line under it and its letters, and the line under it ends
/// where the next starts (`kerning-edges.json`, as PowerPoint for Windows has it).
#[test]
fn a_run_starts_where_it_is_kerned_to_the_one_before() {
    type Look = fn(&mut RunProperties);
    let runs: [(&str, Look); 9] = [
        ("To A", |_| {}),
        ("VA", |p| p.underline = true),
        ("WAV", |p| p.highlight = Some(Colour::opaque("#FFFF00"))),
        ("AT", |p| p.strikethrough = true),
        ("o AV", |p| p.baseline = 30.0),
        ("A", |p| p.spacing = 2.0),
        ("V", |p| p.small = true),
        ("AV T", |p| {
            (p.underline, p.highlight) = (true, Some(Colour::opaque("#FFFF00")))
        }),
        ("o", |_| {}),
    ];
    let measure = measure();
    for alignment in ["l", "ctr", "r", "dist"] {
        let mut text = body("", alignment, 28.0, KERNED, false);
        let plain = text.paragraphs[0].runs.remove(0);
        for (words, look) in runs {
            let mut run = plain.clone();
            run.text = words.into();
            look(&mut run.properties);
            text.paragraphs[0].runs.push(run);
        }
        let layout = lay_out(&text, &frame(), POWERPOINT.layout(), &measure);
        let line = &layout.columns[0].lines[0];
        let set = text.paragraphs[0]
            .runs
            .iter()
            .map(|r| (setting(&r.properties, 28.0), r.text.as_str()));
        let widths = widths_on_line(set.clone(), &measure);
        let apart: f64 = set.map(|(set, text)| set.width(text, &measure)).sum();
        assert!((widths.iter().sum::<f64>() - line.width).abs() < 1e-9, "{alignment}");
        assert!(
            line.width < apart - 9.0,
            "{alignment}: eight pairs, {} of {apart}",
            line.width
        );

        let mut at = line.anchor.left(line.x, line.width);
        let mut starts = vec![at];
        for (width, (words, _)) in widths.iter().zip(&runs) {
            at += width + line.spread.map_or(0.0, |s| s.extra(words));
            starts.push(at);
        }
        let markup = svg(&text);
        let (glyphs, lines) = drawn(&markup);
        let mut glyph = 0;
        for (i, (words, _)) in runs.iter().enumerate() {
            let (drawn, start) = (glyphs[glyph].0, starts[i]);
            assert!(
                (drawn - start).abs() < 0.02,
                "{alignment} {words}: {drawn}, laid out at {start}"
            );
            glyph += words.chars().filter(|c| *c != ' ').count();
        }
        assert_eq!(glyph, glyphs.len());
        let near = |x: f64, y: f64| (x - y).abs() < 0.05;
        for run in [1, 7] {
            assert!(
                lines.iter().any(|l| near(l.0, starts[run])) && lines.iter().any(|l| near(l.1, starts[run + 1])),
                "{alignment}: {lines:?}, {starts:?}"
            );
        }
        let number = |tag: &str, name: &str| -> f64 {
            let from = tag.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
            tag[from..].split('"').next().unwrap().parse().unwrap()
        };
        let boxes: Vec<&str> = markup.split("<rect").skip(1).collect();
        assert_eq!(boxes.len(), 2, "{markup}");
        for (tag, run) in boxes.iter().zip([2, 7]) {
            let (x, width) = (number(tag, "x"), number(tag, "width"));
            assert!(
                near(x, starts[run]) && near(x + width, starts[run + 1]),
                "{alignment}: {tag}, {starts:?}"
            );
        }
    }
}
