//! A text that says the advance it was laid out with (`data-advance`; third_party/PATCHES.md):
//! where its glyph stands and how large it is, in whatever face it is drawn; and what fills its
//! advance (`textLength`), with the bundle's faces.

use crate::budget::Ledger;
use crate::fallback_tests::fonts;
use crate::outlines::outline_text;
use crate::raster::parse;
use crate::RasterOptions;
use usvg::tiny_skia_path::Rect;

/// Each glyph run drawn: its text, its ink and the line under it.
#[derive(Debug, Clone)]
struct Drawn {
    text: String,
    ink: Rect,
    under: Option<Rect>,
}

/// What `spans`, on a baseline at 60 px, draw at 40 px.
fn drawn(spans: &str) -> Vec<Drawn> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="100"><text x="0" y="60" xml:space="preserve" font-size="40" font-family="'Noto Sans Symbols 2'">{spans}</text></svg>"#
    );
    let tree = parse(&svg, None, &Ledger::default(), fonts(), &RasterOptions::default()).unwrap();
    let mut out = Vec::new();
    for node in tree.root().children() {
        let usvg::Node::Text(text) = node else { continue };
        let paths = text.flattened().children().iter().filter_map(|node| match node {
            usvg::Node::Path(path) => Some(path.data().bounds()),
            _ => None,
        });
        // the line under a glyph is drawn before it
        let mut paths = paths;
        for span in text.layouted() {
            let under = span.underline.as_ref().map(|_| paths.next().unwrap());
            out.push(Drawn {
                text: span.positioned_glyphs.iter().map(|g| g.text.as_str()).collect(),
                ink: paths.next().unwrap(),
                under,
            });
        }
    }
    out
}

fn one(spans: &str) -> Drawn {
    let mut found = drawn(spans);
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn middle(rect: Rect) -> (f32, f32) {
    ((rect.left() + rect.right()) / 2.0, (rect.top() + rect.bottom()) / 2.0)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

/// The bundle's ■ is 0.732 em of ink on an advance of 0.834. On Wingdings' 0.747 em it is drawn
/// smaller, a tenth of an em left beside it, about its own middle; on a wider advance it keeps its
/// size; on both it stands in the middle of it, where a viewer without the attribute puts it.
#[test]
fn a_symbol_wider_than_its_advance_is_drawn_smaller() {
    let own = one(r#"<tspan x="100">■</tspan>"#).ink;
    let on = |advance: f32| {
        one(&format!(
            r#"<tspan x="100" text-anchor="middle" data-advance="{advance}">■</tspan>"#
        ))
        .ink
    };
    let narrow = on(29.88);
    assert!(
        near(narrow.width(), own.width() * 29.88 / (own.width() + 4.0)),
        "{narrow:?}"
    );
    assert!(near(narrow.width(), narrow.height()), "a square stays one: {narrow:?}");
    assert!(near(middle(narrow).0, 100.0), "{narrow:?}");
    assert!(near(middle(narrow).1, middle(own).1), "{narrow:?} {own:?}");
    let wide = on(60.0);
    assert!(
        near(wide.width(), own.width()) && near(middle(wide).0, 100.0),
        "{wide:?}"
    );
    let plain = one(r#"<tspan x="100" text-anchor="middle">■</tspan>"#).ink;
    assert!(near(middle(plain).0, 100.0) && near(plain.width(), own.width()));
}

/// The room beside a glyph counts up to a tenth of an em: ↑, 0.46 em of ink in an advance of one
/// in the face that draws it here, is drawn at nine tenths of its size on half its advance.
#[test]
fn wide_sides_do_not_make_a_symbol_smaller() {
    let jp = r#"font-family="'Noto Sans JP'""#;
    let own = one(&format!(r#"<tspan x="100" {jp}>↑</tspan>"#)).ink;
    let held = one(&format!(
        r#"<tspan x="100" {jp} text-anchor="middle" data-advance="20">↑</tspan>"#
    ))
    .ink;
    assert!(
        near(held.width(), own.width() * 20.0 / (own.width() + 4.0)),
        "{held:?} {own:?}"
    );
    assert!(held.width() < own.width() && held.width() > own.width() * 0.85);
    assert!(near(middle(held).0, 100.0));
}

/// Each character of a span with a place of its own has an advance of its own, the last one's
/// where fewer are stated; the symbols of a row do not touch, and the line under them has no gap.
#[test]
fn a_row_keeps_its_advances_and_its_line() {
    let row = drawn(
        r#"<tspan x="20 55 85" text-anchor="middle" text-decoration="underline" data-advance="40 30">■■✓</tspan>"#,
    );
    let texts: Vec<&str> = row.iter().map(|d| d.text.as_str()).collect();
    assert_eq!(texts, ["■", "■", "✓"]);
    for (glyph, (left, right)) in row.iter().zip([(0.0, 40.0), (40.0, 70.0), (70.0, 100.0)]) {
        assert!(glyph.ink.left() > left && glyph.ink.right() < right, "{glyph:?}");
        let line = glyph.under.unwrap();
        assert!(near(line.left(), left) && near(line.right(), right), "{glyph:?}");
    }
    assert!(row[1].ink.right() + 1.0 < row[2].ink.left(), "{row:?}");
}

/// What is drawn as several glyphs (a sequence no face joins) shares the one advance.
#[test]
fn a_sequence_shares_one_advance() {
    let pair = "▶\u{200D}■";
    let own = one(&format!(r#"<tspan x="100">{pair}</tspan>"#)).ink;
    let held = one(&format!(
        r#"<tspan x="100" text-anchor="middle" data-advance="40">{pair}</tspan>"#
    ))
    .ink;
    assert!(own.width() > 50.0 && held.width() < 40.0, "{own:?} {held:?}");
    assert!((middle(held).0 - 100.0).abs() < 1.0, "{held:?}");
}

/// A picture from outside can state anything: what is no advance a text can have been laid out
/// with leaves the text as it is without the attribute, and stops nothing. A list may be longer than
/// the text, or shorter: the last one's holds for the rest.
#[test]
fn only_an_advance_a_text_can_have_is_taken() {
    let row = |attribute: &str| {
        drawn(&format!(
            r#"<tspan x="60 160" text-anchor="middle" text-decoration="underline"{attribute}>■✓</tspan>"#
        ))
    };
    let same = |a: &[Drawn], b: &[Drawn]| {
        let parts = |d: &Drawn| (d.text.clone(), d.ink, d.under);
        a.iter().map(parts).eq(b.iter().map(parts))
    };
    let plain = row("");
    for value in [
        "1e39",
        "-1e39",
        "1e38",
        "1e-40",
        "1e-3",
        "nan",
        "inf",
        "-5",
        "0",
        "",
        " ",
        "x",
        "20 x",
        "1e39 1e-40",
    ] {
        assert!(same(&row(&format!(r#" data-advance="{value}""#)), &plain), "{value:?}");
    }
    let told = |value: &str| row(&format!(r#" data-advance="{value}""#));
    let pair = told("20 30");
    assert!(!same(&pair, &plain));
    assert!(same(&told("20 30 40 50"), &pair), "a longer list");
    assert!(same(&told("20"), &told("20 20")), "a shorter one");
    // one that is taken beside one that is not
    let half = told("20 1e39");
    assert!(
        same(&half[..1], &pair[..1]) && same(&half[1..], &plain[1..]),
        "{half:?}"
    );
}

/// The advance is of a character with a place of its own: text that flows is drawn as without it.
#[test]
fn an_advance_without_a_place_changes_nothing() {
    let after = |attribute: &str| drawn(&format!(r#"<tspan x="20">a</tspan><tspan{attribute}>■■</tspan>"#));
    let (plain, told) = (after(""), after(r#" data-advance="10""#));
    assert_eq!(plain.len(), told.len());
    for (a, b) in plain.iter().zip(&told) {
        assert_eq!((&a.text, a.ink), (&b.text, b.ink));
    }
}

/// Lines and blocks stretched over their advance meet, wider or narrower than their face draws
/// them, at the height it does.
#[test]
fn what_fills_its_advance_meets_the_next() {
    let jp = r#"font-family="'Noto Sans JP'""#;
    let own = one(&format!(r#"<tspan x="0" {jp}>━━━</tspan>"#)).ink;
    for length in [60.0, 300.0] {
        let filled = one(&format!(
            r#"<tspan x="0" {jp} textLength="{length}" lengthAdjust="spacingAndGlyphs">━━━</tspan>"#
        ))
        .ink;
        assert!(near(filled.left(), 0.0) && near(filled.right(), length), "{filled:?}");
        assert!(near(filled.top(), own.top()) && near(filled.bottom(), own.bottom()));
    }
}

/// The outlines of a text are where, and as large as, the raster draws it.
#[test]
fn outlines_are_drawn_on_the_advance_too() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text y="60" font-size="40" font-family="'Noto Sans Symbols 2'"><tspan x="100" text-anchor="middle" data-advance="20">■</tspan></text></svg>"#;
    let out = outline_text(svg, fonts(), None, false, None).unwrap();
    assert!(out.kept.is_empty() && !out.svg.contains("data-advance"), "{}", out.svg);
    let tree = parse(&out.svg, None, &Ledger::default(), fonts(), &RasterOptions::default()).unwrap();
    let ink = tree.root().abs_bounding_box();
    let text = one(r#"<tspan x="100" text-anchor="middle" data-advance="20">■</tspan>"#).ink;
    assert!(text.width() < 20.0, "{text:?}");
    assert!(
        near(ink.left(), text.left()) && near(ink.right(), text.right()),
        "{ink:?} {text:?}"
    );
}
