//! Character spacing (`a:rPr@spc`) drawn by our raster where PowerPoint draws it
//! (`powerpoint/observations/text-spacing.json`, decision text-spacing-2026-12-25): every
//! letter gains it, a line's last too, so a right-aligned line ends that far before the edge
//! and an underline runs on under it; the drawing's glyphs stand where the layout counts them.
//! The faces are the open bundle's (Carlito for Calibri).

use ooxml_drawingml::drawable::{
    BodyProperties, Bullet, Colour, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::layout::lay_out;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;
use std::path::PathBuf;

const PT: f64 = 12700.0;
const PX: f64 = 4.0 / 3.0;
/// The box's width, px.
const WIDTH: f64 = 400.0;

fn run(text: &str, spacing: f64) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            font_size: Some(18.0),
            font_family: Some("Calibri".into()),
            spacing,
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

fn frame() -> Transform {
    Transform {
        extent_width: WIDTH / PX * PT,
        extent_height: 300.0 * PT,
        ..Transform::default()
    }
}

fn svg(text: &TextBody) -> String {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="600">"#);
    for element in render_text_body(text, &frame(), &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg.push_str("</svg>");
    svg
}

#[derive(Default)]
struct Drawn {
    /// Each glyph's x and text, blanks left out.
    glyphs: Vec<(f64, String)>,
    /// Each underline's right end.
    lines: Vec<f64>,
    /// Each yellow highlight's left and right edge.
    marks: Vec<(f64, f64)>,
}

fn drawn(svg: &str) -> Drawn {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    let mut db = usvg::fontdb::Database::new();
    db.load_font_file(files.join("Carlito-Regular.ttf")).unwrap();
    db.set_sans_serif_family("Carlito");
    let options = usvg::Options {
        fontdb: std::sync::Arc::new(db),
        font_family: "Carlito".into(),
        ..usvg::Options::default()
    };
    let mut out = Drawn::default();
    collect(usvg::Tree::from_str(svg, &options).unwrap().root(), &mut out);
    out
}

fn collect(group: &usvg::Group, out: &mut Drawn) {
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect(g, out),
            usvg::Node::Path(path) => {
                let b = path.data().bounds();
                out.marks.push((b.left().into(), b.right().into()));
            }
            usvg::Node::Text(t) => {
                for span in t.layouted() {
                    let glyphs = span.positioned_glyphs.iter().filter(|g| !g.text.trim().is_empty());
                    out.glyphs
                        .extend(glyphs.map(|g| (f64::from(g.transform().tx), g.text.clone())));
                    out.lines
                        .extend(span.underline.iter().map(|l| f64::from(l.data().bounds().right())));
                }
            }
            usvg::Node::Image(_) => {}
        }
    }
}

fn xs(text: &TextBody) -> Vec<f64> {
    drawn(&svg(text)).glyphs.into_iter().map(|g| g.0).collect()
}

fn near(found: &[f64], want: &[f64]) {
    assert_eq!(found.len(), want.len(), "{found:?} {want:?}");
    for (f, w) in found.iter().zip(want) {
        assert!((f - w).abs() < 0.02, "{found:?} {want:?}");
    }
}

/// end-l-plain, end-ctr-plain, end-r-plain @600 pt/100: glyph k moves by k spacings; the line
/// as a whole by none, half of what it gained and all of it.
#[test]
fn letters_stand_a_spacing_apart_and_the_line_by_its_whole_width() {
    let gap = 6.0 * PX;
    for (alignment, share) in [("l", 0.0), ("ctr", 0.5), ("r", 1.0)] {
        let plain = xs(&body(alignment, vec![run("HAVEN", 0.0)]));
        let spaced = xs(&body(alignment, vec![run("HAVEN", 6.0)]));
        let want: Vec<f64> = (0u8..)
            .zip(&plain)
            .map(|(k, x)| x - share * 5.0 * gap + f64::from(k) * gap)
            .collect();
        near(&spaced, &want);
    }
}

/// join-6-0, join-0-6: the left letter's run says what lies between two runs.
#[test]
fn a_run_spaces_its_own_letters() {
    let plain = xs(&body("r", vec![run("HH", 0.0), run("HH", 0.0)]));
    let spaced = xs(&body("r", vec![run("HH", 6.0), run("HH", 0.0)]));
    let gap = 6.0 * PX;
    near(&spaced, &[plain[0] - 2.0 * gap, plain[1] - gap, plain[2], plain[3]]);
}

/// end-l-underline, end-l-highlight @600: both run on under the last letter's space.
#[test]
fn an_underline_and_a_highlight_cover_the_last_space() {
    let line = |alignment: &str, spacing: f64| {
        let mut one = run("HIH", spacing);
        one.properties.underline = true;
        one.properties.highlight = Some(Colour {
            hex: "#FFFF00".into(),
            alpha: 1.0,
        });
        drawn(&svg(&body(alignment, vec![one])))
    };
    let (plain, spaced) = (line("l", 0.0), line("l", 6.0));
    let gained = 3.0 * 6.0 * PX;
    near(&spaced.lines, &[plain.lines[0] + gained]);
    near(&[spaced.marks[0].1], &[plain.marks[0].1 + gained]);
    let right = line("r", 6.0);
    assert!((right.lines[0] - WIDTH).abs() < 0.5, "{:?}", right.lines);
    near(&[right.marks[0].1], &[WIDTH]);
}

/// prose-dist@200, prose-just@200: the line fills its box, its last letter's space in it.
#[test]
fn a_justified_line_keeps_its_letters_spacing() {
    let prose = "The quick brown fox jumps over the lazy dog while seven bold zebras keep running far away.";
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    for alignment in ["just", "dist"] {
        let text = body(alignment, vec![run(prose, 2.0)]);
        let layout = lay_out(&text, &frame(), POWERPOINT.layout(), &measure);
        let line = &layout.columns[0].lines[0];
        let spread = line.spread.unwrap();
        assert!((line.width + spread.added - WIDTH).abs() < 0.01, "{alignment}");
        let first: Vec<f64> = xs(&text);
        // "The": its letters stand their advance, their spacing and the spread's apart
        let plain = xs(&body("l", vec![run(prose, 0.0)]));
        near(
            &[first[1] - first[0]],
            &[plain[1] - plain[0] + 2.0 * PX + spread.letter],
        );
    }
}

/// tiny@-600: a letter's advance stops at none; the drawing stops with the layout.
#[test]
fn a_negative_spacing_stops_at_no_advance() {
    let plain = xs(&body("l", vec![run("HIH", 0.0)]));
    near(
        &xs(&body("l", vec![run("HIH", -1.0)])),
        &[plain[0], plain[1] - PX, plain[2] - 2.0 * PX],
    );
    near(&xs(&body("l", vec![run("HIH", -90.0)])), &[plain[0]; 3]);
}

/// baseline-30000@600: two thirds of it. autofit-50@600: whatever the scale.
#[test]
fn a_superscript_has_two_thirds() {
    let line = |spacing: f64, baseline: f64| {
        let mut one = run("HH", spacing);
        one.properties.baseline = baseline;
        let x = xs(&body("l", vec![one]));
        x[1] - x[0]
    };
    near(&[line(6.0, 30.0) - line(0.0, 30.0)], &[4.0 * PX]);
    near(&[line(6.0, 0.0) - line(0.0, 0.0)], &[6.0 * PX]);
}

/// arabic@300: the layout counts the space, the picture keeps the letters joined and the line
/// its own anchor (a limit).
#[test]
fn joined_letters_keep_their_anchor() {
    let markup = |text: &str, spacing: f64| svg(&body("r", vec![run(text, spacing)]));
    assert!(markup("مرحبا", 3.0).contains(r#"text-anchor="end""#));
    assert!(!markup("Hello", 3.0).contains(r#"text-anchor="end""#));
    assert!(markup("Hello", 0.0).contains(r#"text-anchor="end""#));
    assert!(!markup("Hello", 0.0).contains("letter-spacing"));
}

/// bullet-short@600, bullet-glyph@600: a number takes the first run's spacing.
#[test]
fn a_number_is_spaced_as_its_first_run() {
    let line = |bullet: &str, spacing: f64| {
        let mut text = body("l", vec![run("HH", spacing)]);
        text.paragraphs[0].properties.margin_left = Some(40.0 * PT);
        text.paragraphs[0].properties.indent = Some(-40.0 * PT);
        text.paragraphs[0].properties.bullet = Some(Bullet::Char(bullet.into()));
        xs(&text)
    };
    let (plain, spaced) = (line("1.", 0.0), line("1.", 3.0));
    near(&[spaced[1] - plain[1]], &[3.0 * PX]);
    near(&line("•", 3.0)[..1], &line("•", 0.0)[..1]);
}

/// The raster's patch (third_party/PATCHES.md): a decoration goes on under the spacing after a
/// chunk's last letter, which upstream ends it before; nothing else of the chunk moves.
#[test]
fn the_raster_draws_a_line_on_under_the_last_spacing() {
    let line = |anchor: &str, spacing: u32| {
        drawn(&format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="90"><text x="400" y="50" font-size="20" text-decoration="underline" text-anchor="{anchor}" letter-spacing="{spacing}">HIH</text></svg>"#
        ))
    };
    let (plain, spaced, end) = (line("start", 0), line("start", 7), line("end", 7));
    near(&spaced.lines, &[plain.lines[0] + 21.0]);
    near(&[spaced.glyphs[2].0], &[plain.glyphs[2].0 + 14.0]);
    // (upstream's anchor leaves the last one out)
    near(&end.lines, &[407.0]);
}

/// `no-room.json`, `soft_hyphen`: the hyphen a line ends in after a soft hyphen is drawn; elsewhere
/// the soft hyphen is no hyphen.
#[test]
fn a_soft_hyphen_is_drawn_where_a_line_ends_after_it() {
    let picture = svg(&body("l", vec![run(&"Wide\u{ad}".repeat(40), 0.0)]));
    let lines = picture.matches(" dy=").count();
    assert!(lines > 2, "{picture}");
    // every line but the last ends in one, and it stands nowhere else
    assert_eq!(picture.matches("Wide-</tspan>").count(), lines - 1, "{picture}");
    assert!(
        !picture.contains("-Wide") && picture.contains("\u{ad}Wide"),
        "{picture}"
    );
}
