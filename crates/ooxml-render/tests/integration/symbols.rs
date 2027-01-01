//! Symbols drawn by another face than the one they were measured in (decision
//! symbol-widths-2026-12-29, `powerpoint/observations/symbol-widths.json`): where each stands,
//! what our raster is told of it, and that text without them is written as before. The drawing
//! has the open bundle's faces: no Wingdings, no Segoe UI Symbol, no emoji.

use ooxml_drawingml::drawable::{
    BodyProperties, Bullet, Paragraph, ParagraphProperties, RunProperties, TextBody, TextRun, Transform,
};
use ooxml_drawingml::text::TabStop;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_fonts::FaceResolver;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{DrawingRules, GlyphPositions, Painter, TableMeasurer, POWERPOINT, WORD};
use ooxml_scene::markup::write_element;
use std::sync::Arc;

const PT: f64 = 12_700.0;
const PX: f64 = 4.0 / 3.0;
/// The box's width, px.
const WIDTH: f64 = 800.0;
/// The advances measured, ems: Wingdings' square (its code 6E) and arrow (E8), and what Cambria Math
/// gives ⇒ and Segoe UI Symbol ★.
const SQUARE: f64 = 1529.0 / 2048.0;
const ARROW: f64 = 2186.0 / 2048.0;
const IMPLIES: f64 = 1773.0 / 2048.0;
const STAR: f64 = 1706.0 / 2048.0;

fn run(text: &str, size: f64) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            font_size: Some(size),
            font_family: Some("Calibri".into()),
            ..RunProperties::default()
        },
    }
}

/// `count` runs of one symbol, as the tools write each: U+F0xx in the run's `a:sym`.
fn marks(code: u32, count: usize, size: f64) -> Vec<TextRun> {
    let text = char::from_u32(0xF000 + code).unwrap().to_string();
    let mut one = run(&text, size);
    one.properties.font_family_sym = Some("Wingdings".into());
    vec![one; count]
}

fn paragraph(alignment: &str, runs: Vec<TextRun>) -> Paragraph {
    Paragraph {
        runs,
        properties: ParagraphProperties {
            alignment: Some(alignment.into()),
            ..ParagraphProperties::default()
        },
        ..Paragraph::default()
    }
}

/// How a body is drawn: under `rules`, the deck holding the faces `held`.
struct Drawing<'a> {
    rules: DrawingRules,
    held: &'a [&'a str],
}

const SLIDE: Drawing<'_> = Drawing {
    rules: POWERPOINT,
    held: &[],
};

impl Drawing<'_> {
    fn svg(&self, paragraph: Paragraph) -> String {
        let body = TextBody {
            paragraphs: vec![paragraph],
            properties: BodyProperties {
                margin_left: 0.0,
                margin_right: 0.0,
                auto_fit: "noAutofit".into(),
                ..BodyProperties::default()
            },
        };
        let frame = Transform {
            extent_width: WIDTH / PX * PT,
            extent_height: 300.0 * PT,
            ..Transform::default()
        };
        let office = repo_office_tables();
        let table = &office.bundle_faces()["lato"];
        let embedded = self.held.iter().map(|h| ((*h).to_owned(), Arc::clone(table))).collect();
        let faces = Arc::new(FaceResolver::new(embedded, Arc::clone(&office)));
        let measure = TableMeasurer::for_rules(&self.rules, Arc::clone(&office)).with_faces(Arc::clone(&faces));
        let mut painter = Painter::new(self.rules, &measure, Arc::clone(&office));
        painter.faces = Some(faces);
        if !self.held.contains(&"wingdings") {
            painter.mapped_symbol_faces = ["wingdings".to_owned()].into();
        }
        let mut svg = String::new();
        for element in render_text_body(&body, &frame, &mut painter, None, 0.0) {
            write_element(&mut svg, &element);
        }
        svg
    }
}

/// A span as written.
#[derive(Debug, Clone, PartialEq)]
struct Span {
    x: Vec<f64>,
    anchor: Option<String>,
    /// `data-advance`.
    advance: Vec<f64>,
    /// `textLength`.
    length: Option<f64>,
    family: String,
    text: String,
}

fn spans(svg: &str) -> Vec<Span> {
    let value = |tag: &str, name: &str| -> Option<String> {
        let rest = tag.split_once(&format!(" {name}=\""))?.1;
        Some(rest.split('"').next()?.to_owned())
    };
    let numbers = |text: Option<String>| -> Vec<f64> {
        let text = text.unwrap_or_default();
        text.split_whitespace().map(|n| n.parse().unwrap()).collect()
    };
    svg.split("<tspan")
        .skip(1)
        .map(|rest| {
            let (tag, text) = rest.split_once('>').unwrap();
            let family = value(tag, "font-family").unwrap_or_default();
            Span {
                x: numbers(value(tag, "x")),
                anchor: value(tag, "text-anchor"),
                advance: numbers(value(tag, "data-advance")),
                length: value(tag, "textLength").map(|n| n.parse().unwrap()),
                family: family.split(',').next().unwrap().trim_matches('\'').to_owned(),
                text: text.split('<').next().unwrap().to_owned(),
            }
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.002
}

/// The symbols' middles, each with the advance it is told, in order.
fn middles(spans: &[Span]) -> Vec<(f64, f64)> {
    let marks = spans.iter().filter(|s| !s.advance.is_empty());
    marks
        .flat_map(|s| {
            assert_eq!(s.anchor.as_deref(), Some("middle"), "{s:?}");
            let last = *s.advance.last().unwrap();
            let advances = s.advance.iter().copied().chain(std::iter::repeat(last));
            s.x.iter().copied().zip(advances)
        })
        .collect()
}

/// Counts shown as squares (the production case: a run each, then "  18 vans"): the squares
/// stand on the advances of Wingdings' own, whatever draws them, and the text after the last.
#[test]
fn a_row_of_symbols_is_as_long_as_it_was_measured() {
    for size in [12.0, 20.0] {
        let advance = SQUARE * size * PX;
        for count in [1_u32, 4, 9, 18] {
            let mut runs = marks(0x6E, count as usize, size);
            runs.push(run("  18 vans", size));
            let found = spans(&SLIDE.svg(paragraph("l", runs)));
            let drawn = middles(&found);
            assert_eq!(drawn.len(), count as usize);
            for (k, (middle, told)) in (0..count).zip(&drawn) {
                assert!(
                    near(*middle, (f64::from(k) + 0.5) * advance),
                    "{size} {count}: {drawn:?}"
                );
                assert!(near(*told, advance));
            }
            let text = found.last().unwrap();
            assert_eq!((text.text.as_str(), text.advance.len()), ("  18 vans", 0));
            assert!(near(text.x[0], f64::from(count) * advance), "{text:?}");
        }
    }
}

/// One run of many symbols is one span with a place for each, and one advance where they are
/// alike; else one for each. A character past U+FFFF is a span of its own, as viewers do not
/// agree on how many places it takes.
#[test]
fn a_run_of_symbols_is_one_span() {
    let row = |codes: &[u32]| {
        let text: String = codes.iter().map(|c| char::from_u32(0xF000 + c).unwrap()).collect();
        let mut one = marks(0x6E, 1, 30.0);
        one[0].text = text;
        spans(&SLIDE.svg(paragraph("l", one)))
    };
    let alike = row(&[0x6E; 5]);
    assert_eq!((alike.len(), alike[0].text.as_str()), (1, "■■■■■"));
    assert_eq!((alike[0].x.len(), alike[0].advance.len()), (5, 1));
    let mixed = row(&[0x6E, 0xE8, 0x6E]);
    assert_eq!((mixed.len(), mixed[0].text.as_str()), (1, "■➔■"));
    let (square, arrow) = (SQUARE * 40.0, ARROW * 40.0);
    for (told, own) in mixed[0].advance.iter().zip([square, arrow, square]) {
        assert!(near(*told, own), "{mixed:?}");
    }
    for (x, own) in mixed[0]
        .x
        .iter()
        .zip([square / 2.0, square + arrow / 2.0, square * 1.5 + arrow])
    {
        assert!(near(*x, own), "{mixed:?}");
    }
    // Wingdings' FB is U+1F5F6
    let crosses = row(&[0xFB, 0xFB]);
    let texts: Vec<&str> = crosses.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["\u{1F5F6}", "\u{1F5F6}"]);
}

/// Each symbol of a symbol face says the box Wingdings' own glyph fills, from the start of its
/// advance on the baseline, y down, at its size: once for a row of one symbol, else for each.
/// Of the symbols its text's font lacks an upright one of Cambria Math says the box PowerPoint fills
/// (fallback-symbols-2027-01-01), and no other; a deck that holds the face says none.
#[test]
fn a_symbol_says_the_box_its_own_face_fills() {
    let boxes = |svg: &str| -> Vec<Vec<f64>> {
        svg.split(" data-ink=\"")
            .skip(1)
            .map(|rest| {
                rest.split('"')
                    .next()
                    .unwrap()
                    .split(' ')
                    .map(|n| n.parse().unwrap())
                    .collect()
            })
            .collect()
    };
    let em = 20.0 * PX;
    let square = [0.084, -0.65, 0.663, -0.072].map(|v| v * em);
    let same = |found: &[f64], wanted: &[f64]| {
        assert_eq!(found.len(), wanted.len(), "{found:?}");
        assert!(
            found.iter().zip(wanted).all(|(a, b)| near(*a, *b)),
            "{found:?} {wanted:?}"
        );
    };
    let mut row = marks(0x6E, 1, 20.0);
    row[0].text = "\u{F06E}\u{F06E}".into();
    let found = boxes(&SLIDE.svg(paragraph("l", row.clone())));
    assert_eq!(found.len(), 1);
    same(&found[0], &square);
    row[0].text = "\u{F06E}\u{F0A7}".into();
    let found = boxes(&SLIDE.svg(paragraph("l", row.clone())));
    let small = ooxml_fonts::symbols::ink("wingdings", '\u{F0A7}').unwrap();
    let small = [small.left, -small.top, small.right, -small.bottom].map(|v| v * em);
    same(&found[0], &[square, small].concat());
    let mut lacked = run("a⇒★⊕", 20.0);
    let found = boxes(&SLIDE.svg(paragraph("l", vec![lacked.clone()])));
    assert_eq!(found.len(), 1);
    same(&found[0], &[0.055, -0.539, 0.805, -0.033].map(|v| v * em));
    lacked.properties.italic = true;
    assert!(boxes(&SLIDE.svg(paragraph("l", vec![lacked]))).is_empty());
    let held = Drawing {
        rules: POWERPOINT,
        held: &["wingdings"],
    };
    assert!(boxes(&held.svg(paragraph("l", row))).is_empty());
}

/// Right-aligned and centred lines start where the measured widths put them, in every size.
#[test]
fn aligned_lines_and_mixed_sizes_stand_as_measured() {
    let sizes = [10.0, 14.0, 28.0];
    let total: f64 = sizes.iter().map(|s| SQUARE * s * PX).sum();
    for (alignment, left) in [("l", 0.0), ("ctr", (WIDTH - total) / 2.0), ("r", WIDTH - total)] {
        let runs = sizes.iter().flat_map(|s| marks(0x6E, 1, *s)).collect();
        let drawn = middles(&spans(&SLIDE.svg(paragraph(alignment, runs))));
        assert_eq!(drawn.len(), sizes.len());
        let mut at = left;
        for ((middle, told), size) in drawn.iter().zip(sizes) {
            assert!(near(*told, SQUARE * size * PX), "{alignment} {drawn:?}");
            assert!(near(*middle, at + told / 2.0), "{alignment} {drawn:?}");
            at += told;
        }
    }
}

/// Character spacing stands between the symbols, not in the advance one is drawn on, and the
/// text after them follows it.
#[test]
fn letter_spacing_is_between_the_symbols() {
    let mut runs = marks(0x6E, 3, 18.0);
    runs.push(run("six", 18.0));
    for r in &mut runs {
        r.properties.spacing = 3.0;
    }
    let svg = SLIDE.svg(paragraph("l", runs));
    let found = spans(&svg);
    let (advance, spaced) = (SQUARE * 24.0, SQUARE * 24.0 + 4.0);
    for (k, (middle, told)) in (0..3).zip(middles(&found)) {
        assert!(near(told, advance));
        assert!(near(middle, f64::from(k) * spaced + advance / 2.0), "{svg}");
    }
    assert!(near(found[3].x[0], 3.0 * spaced));
    assert_eq!(svg.matches("letter-spacing").count(), 1, "the letters' own: {svg}");
}

/// After a tab to a left, a centred and a right stop, the symbols and the text beside them stand
/// where the stop puts them together.
#[test]
fn symbols_after_a_tab_stand_with_their_text() {
    let square = SQUARE * 16.0 * PX;
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let faces = ooxml_text::Faces {
        latin: Some("Calibri"),
        ..ooxml_text::Faces::default()
    };
    let after = ooxml_text::DrawingMeasure::width(&measure, " x", 16.0, ooxml_text::Style::REGULAR, faces);
    for (align, share) in [("l", 0.0), ("ctr", 0.5), ("r", 1.0)] {
        let mut runs = vec![run("One\t", 16.0)];
        runs.extend(marks(0x6E, 3, 16.0));
        runs.push(run(" x", 16.0));
        let mut p = paragraph("l", runs);
        p.properties.tab_stops = vec![TabStop {
            position: 200.0 * PT,
            align: align.into(),
        }];
        let found = spans(&SLIDE.svg(p));
        let left = 200.0 * PX - share * (3.0 * square + after);
        for (k, (middle, _)) in (0..3).zip(middles(&found)) {
            assert!(near(middle, left + (f64::from(k) + 0.5) * square), "{align} {found:?}");
        }
        let text = found.last().unwrap();
        assert_eq!((text.text.as_str(), text.anchor.as_deref()), (" x", Some("start")));
        assert!(near(text.x[0], left + 3.0 * square), "{align} {found:?}");
    }
}

/// A list marker in a symbol face, and one its own face lacks, stand on their measured advance;
/// a marker its face has is written as before.
#[test]
fn a_marker_stands_on_its_own_advance() {
    let listed = |mark: &str, font: &str| {
        let mut p = paragraph("l", vec![run("Load the van", 18.0)]);
        p.properties.margin_left = Some(27.0 * PT);
        p.properties.indent = Some(-27.0 * PT);
        p.properties.bullet = Some(Bullet::Char(mark.into()));
        p.properties.bullet_font = Some(font.into());
        spans(&SLIDE.svg(p))
    };
    let square = listed("n", "Wingdings");
    assert_eq!(
        (square[0].text.as_str(), square[0].family.as_str()),
        ("■", "Segoe UI Symbol")
    );
    let marker = middles(&square);
    assert_eq!(marker.len(), 1);
    assert!(
        near(marker[0].0, SQUARE * 12.0) && near(marker[0].1, SQUARE * 24.0),
        "{square:?}"
    );
    assert!(near(square[1].x[0], 36.0) && square[1].text == "Load the van");
    let arrow = listed("⇒", "Arial");
    assert_eq!(
        (arrow[0].text.as_str(), arrow[0].family.as_str()),
        ("⇒", "Cambria Math")
    );
    assert!(near(arrow[0].x[0], IMPLIES * 12.0), "{arrow:?}");
    let dot = listed("•", "Arial");
    assert_eq!(
        (dot[0].x.as_slice(), dot[0].anchor.as_deref()),
        (&[0.0][..], Some("start"))
    );
    assert!(dot[0].advance.is_empty() && dot[0].family == "Arial");
}

/// Symbols the run's own face lacks, in ordinary text: the same, in the face they are measured
/// in, the words around them where and as before. Those Times New Roman draws flow: the bundle's
/// Tinos has its advances.
#[test]
fn symbols_the_face_lacks_stand_as_measured() {
    let found = spans(&SLIDE.svg(paragraph("l", vec![run("a⇒⇒★ b→■ c", 30.0)])));
    let parts: Vec<(&str, &str, usize)> = found
        .iter()
        .map(|s| (s.family.as_str(), s.text.as_str(), s.advance.len()))
        .collect();
    let (own, times, math, symbols) = ("Calibri", "Times New Roman", "Cambria Math", "Segoe UI Symbol");
    // Calibri has → of its own; Open Sans neither → nor ■
    let expected = [
        (own, "a", 0),
        (math, "⇒⇒", 1),
        (symbols, "★", 1),
        (own, " b→", 0),
        (times, "■", 0),
        (own, " c", 0),
    ];
    assert_eq!(parts, expected, "{found:?}");
    for (told, own) in [(found[1].advance[0], IMPLIES), (found[2].advance[0], STAR)] {
        assert!((told - own * 40.0).abs() < 0.03, "{found:?}");
    }
    let mut sans = run("a→■ b", 30.0);
    sans.properties.font_family = Some("Open Sans".into());
    let flowing = spans(&SLIDE.svg(paragraph("l", vec![sans])));
    let row = flowing.iter().find(|s| s.text == "→■").unwrap();
    assert_eq!((row.family.as_str(), row.x.len(), row.advance.len()), (times, 1, 0));
    assert_eq!(row.anchor.as_deref(), Some("start"));
}

/// A symbol an absent face has of its own (Aptos' →, 0.6 em, drawn by Carlito's of 0.905) stands on
/// that face's advance, and the words beside it where Aptos' letters stand. In a font nothing is
/// known of (Inter) symbols stand as in Calibri, which stands in for it: → flows, Carlito's is as
/// wide, and ★ stands on Segoe UI Symbol's advance.
#[test]
fn a_symbol_of_an_absent_face_stands_on_its_advance() {
    let set = |family: &str| {
        let mut text = run("go → on", 30.0);
        text.properties.font_family = Some(family.into());
        spans(&SLIDE.svg(paragraph("l", vec![text])))
    };
    let aptos = set("Aptos");
    let texts: Vec<&str> = aptos.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["go ", "→", " on"]);
    let arrow = &aptos[1];
    assert_eq!(arrow.family, "Aptos");
    assert!((arrow.advance[0] - 0.6 * 40.0).abs() < 0.01, "{aptos:?}");
    assert_eq!((aptos[0].x.len(), aptos[2].x.len()), (3, 3), "a place for each letter");
    let start = arrow.x[0] - arrow.advance[0] / 2.0;
    assert!(
        aptos[0].x[2] < start && near(aptos[2].x[0], start + arrow.advance[0]),
        "{aptos:?}"
    );
    let inter = set("Inter");
    assert_eq!((inter.len(), inter[0].text.as_str()), (1, "go → on"));
    let mut stars = run("★★", 30.0);
    stars.properties.font_family = Some("Inter".into());
    let drawn = middles(&spans(&SLIDE.svg(paragraph("l", vec![stars, run(" 5", 30.0)]))));
    assert!((drawn[1].0 - 1.5 * STAR * 40.0).abs() < 0.03, "{drawn:?}");
}

/// An italic run in a face without an italic is drawn slanted, a text of its own for each piece: a
/// symbol in it (MS Gothic's ★, one em) on its advance.
#[test]
fn a_slanted_symbol_keeps_its_place() {
    let mut text = run("a★b", 30.0);
    text.properties.font_family = Some("MS Gothic".into());
    text.properties.italic = true;
    let svg = SLIDE.svg(paragraph("l", vec![text]));
    assert_eq!(svg.matches("skewX").count(), 3, "{svg}");
    let found = spans(&svg);
    let star = found.iter().find(|s| s.text == "★").unwrap();
    assert!(near(star.x[0], 20.0 + 20.0) && near(star.advance[0], 40.0), "{svg}");
    assert_eq!(star.anchor.as_deref(), Some("middle"));
}

/// An emoji and what modifies it, a keycap, a flag and joined emoji each have one place, and
/// their text stays whole.
#[test]
fn a_sequence_is_one_symbol() {
    let whole = [
        "😀",
        "❤\u{FE0F}",
        "👍\u{1F3FD}",
        "1\u{FE0F}\u{20E3}",
        "🇳🇱",
        "👨\u{200D}👩\u{200D}👧",
    ];
    let line: String = whole.concat();
    let found = spans(&SLIDE.svg(paragraph("l", vec![run(&format!("{line} b"), 30.0)])));
    let texts: Vec<&str> = found.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts[..6], whole);
    assert_eq!(texts[6], " b");
    let mut at = 0.0;
    for (span, em) in found.iter().zip([1.375, 1.375, 1.375, 1.375, 0.975, 1.25625]) {
        assert_eq!((span.x.len(), span.advance.len()), (1, 1), "{span:?}");
        assert!(near(span.advance[0], em * 40.0), "{span:?}");
        assert!(near(span.x[0], at + em * 20.0), "{span:?}");
        at += em * 40.0;
    }
    assert!(near(found[6].x[0], at));
}

/// Bars and rules: what fills its advance is stretched over it, so that each meets the next,
/// wider or narrower than its own face draws it; those Times New Roman draws flow as before.
#[test]
fn blocks_and_lines_fill_their_advance() {
    let mut text = run("━━━ ┼┼ ▅▆▇ █░─", 30.0);
    text.properties.font_family = Some("Open Sans".into());
    let found = spans(&SLIDE.svg(paragraph("l", vec![text.clone()])));
    let filled: Vec<&Span> = found.iter().filter(|s| s.length.is_some()).collect();
    let texts: Vec<&str> = filled.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["━━━", "┼┼", "▅▆▇"]);
    for (span, em) in filled.iter().zip([3.0, 2.0, 3.0 * 1921.0 / 2048.0]) {
        assert!((span.length.unwrap() - em * 40.0).abs() < 0.05, "{span:?}");
        assert_eq!((span.x.len(), span.anchor.as_deref()), (1, Some("start")), "{span:?}");
        assert!(span.advance.is_empty());
        let next = found
            .iter()
            .find(|s| s.x.first().is_some_and(|x| *x > span.x[0]))
            .unwrap();
        assert!(near(next.x[0], span.x[0] + span.length.unwrap()), "{found:?}");
    }
    let bar = found.iter().find(|s| s.text.contains('█')).unwrap();
    assert_eq!((bar.text.as_str(), bar.length, bar.advance.len()), ("█░─", None, 0));
    // spaced, each fills its own advance alone
    text.text = "━━".into();
    text.properties.spacing = 3.0;
    let spaced = spans(&SLIDE.svg(paragraph("l", vec![text])));
    assert_eq!(spaced.len(), 2);
    assert!(
        near(spaced[1].x[0], 44.0) && near(spaced[1].length.unwrap(), 40.0),
        "{spaced:?}"
    );
}

/// The text a reader or a copy takes of a line is what it was: every character, in order.
#[test]
fn the_text_of_a_line_is_unchanged() {
    let text = "Plan ⇒ go ✓ 👍\u{1F3FD} ━━ → ★ end";
    let line: String = spans(&SLIDE.svg(paragraph("ctr", vec![run(text, 18.0)])))
        .into_iter()
        .map(|s| s.text)
        .collect();
    assert_eq!(line, text);
}

/// A drawing that has the face draws text in it; Word's text, and a line ordered from right to
/// left, stay as they were; and so does a line with no symbol.
#[test]
fn nothing_else_is_placed() {
    let marked = |drawing: &Drawing<'_>, runs| {
        let svg = drawing.svg(paragraph("l", runs));
        svg.contains("data-advance") || svg.contains("textLength")
    };
    let held = Drawing {
        rules: POWERPOINT,
        held: &["wingdings", "cambria math"],
    };
    let symbols = || {
        vec![run("a ⇒ ", 18.0)]
            .into_iter()
            .chain(marks(0x6E, 2, 18.0))
            .collect::<Vec<_>>()
    };
    assert!(marked(&SLIDE, symbols()));
    assert!(!marked(&held, symbols()));
    let word = Drawing { rules: WORD, held: &[] };
    assert_eq!(WORD.glyph_positions, GlyphPositions::Never);
    assert!(!marked(&word, vec![run("a ⇒ ★", 18.0)]));
    let hebrew = vec![run("אבג ", 18.0)]
        .into_iter()
        .chain(marks(0x6E, 2, 18.0))
        .collect();
    assert!(!marked(&SLIDE, hebrew));
    for plain in [
        "The quick brown fox — 2,816 ≤ 3",
        "жаба αβγ",
        "日本語の文章",
        "a → b ■ ●",
    ] {
        assert!(!marked(&SLIDE, vec![run(plain, 18.0)]), "{plain}");
    }
}
