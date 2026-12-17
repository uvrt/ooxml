#![allow(clippy::unwrap_used)]

//! The agent view against pptx2svg 0.3.10's on the frozen streams' made-up deck
//! (pptx-agent's `tests/test_read_svg.py`: three titled slides, the second with a rounded
//! rectangle styled by the theme), and its number and quoting rules.

use super::*;
use crate::fonts::SlideFonts;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides_layout::fields::Clock;
use std::sync::Arc;

const DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ddd8ff5ed52d8a3f176ea2cd43c4cc125c949599ff4ff300ef6aff1a0735a527.pptx"
);

fn views() -> Vec<String> {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    deck.slides()
        .iter()
        .map(|entry| {
            let fitting = Fitting::new(
                &deck,
                entry,
                Clock::from_unix(1_769_850_000),
                &fonts.measure,
                repo_office(),
            );
            let address = pptx2svg_address(entry.id);
            let view = AgentView {
                attribute: "data-pptx-id",
                address: &address,
            };
            let slide = ooxml_slides_layout::resolve_slide(&deck, repo_office(), entry)
                .unwrap()
                .unwrap();
            agent_slide(&deck, entry, &slide, &fitting, &view).unwrap()
        })
        .collect()
}

/// 0.3.10's view of each slide, byte for byte (as the frozen stream records it).
#[test]
fn each_slide_is_written_as_pptx2svg_wrote_it() {
    let title = |slide: u32, text: &str| {
        format!(
            concat!(
                r##"<g data-pptx-id="{slide}.2"><rect x="66" y="28.8" width="828" height="104.4" "##,
                r##"data-placeholder="title" fill="none"/><text x="73.2" y="32.4" data-anchor="middle">"##,
                r##"<tspan x="73.2" dy="44" font-size="44" fill="#000000" data-fill="tx1">{text}</tspan></text></g>"##
            ),
            slide = slide,
            text = text
        )
    };
    let root = |n: u32| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540" data-slide="{n}" font-family="Aptos Display">"##
        )
    };
    let views = views();
    assert_eq!(views[0], format!("{}{}</svg>", root(1), title(256, "One")));
    assert_eq!(
        views[1],
        format!(
            concat!(
                "{}{}",
                r##"<g data-pptx-id="257.3"><rect x="100" y="200" width="120" height="40" rx="6.7" "##,
                r##"data-preset="roundRect" fill="#E97132" data-fill="accent2" stroke="#042433" "##,
                r##"data-stroke="accent1 shade=15%" stroke-width="1.5"/><text x="107.2" y="203.6" "##,
                r##"data-anchor="middle"><tspan x="160" dy="18" text-anchor="middle" font-size="18" "##,
                r##"font-family="Aptos" fill="#FFFFFF" data-fill="lt1">Discover</tspan></text></g></svg>"##
            ),
            root(2),
            title(257, "Two")
        )
    );
    assert_eq!(views[2], format!("{}{}</svg>", root(3), title(258, "Three")));
}

/// Numbers to a tenth, ties to even on the exact value, no `-0`.
/// The deck's titles are Aptos Display, a face the render holds no copy of: its slides draw
/// each title glyph at the layout's advance (decision glyph-positions-absent-faces-2026-12-15),
/// and the agent view stays as 0.3.10 wrote it, one `x` a span (above).
#[test]
fn the_agent_view_does_not_position_glyphs() {
    let deck = Deck::read(Package::open(Arc::from(DECK), &Limits::default()).unwrap()).unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    let options = crate::RenderOptions::at(Clock::from_unix(1_769_850_000));
    let drawn = crate::render_slide(&deck, &deck.slides()[0], &fonts, &options)
        .unwrap()
        .unwrap();
    let xs = |svg: &str| -> Vec<String> {
        svg.split(r#" x=""#)
            .skip(1)
            .filter_map(|rest| rest.split('"').next().map(str::to_owned))
            .collect()
    };
    // "One": an x for each glyph
    assert!(
        xs(&drawn.svg).iter().any(|x| x.split(' ').count() == 3),
        "{}",
        drawn.svg
    );
    assert!(views().iter().all(|v| xs(v).iter().all(|x| !x.contains(' '))));
}

#[test]
fn numbers_are_written_to_a_tenth() {
    assert_eq!(n(66.0), "66");
    assert_eq!(n(6.6667), "6.7");
    assert_eq!(n(0.25), "0.2");
    assert_eq!(n(0.35), "0.3");
    assert_eq!(n(-0.04), "0");
    assert_eq!(n(-1.25), "-1.2");
    assert_eq!(n(100.0), "100");
}

/// Values quoted as Python's `quoteattr` quotes them.
#[test]
fn values_are_quoted_as_python_quotes_them() {
    assert_eq!(quoteattr("a&b<c>"), r#""a&amp;b&lt;c&gt;""#);
    assert_eq!(quoteattr(r#"say "hi""#), r#"'say "hi"'"#);
    assert_eq!(quoteattr(r#"it's "x""#), r#""it's &quot;x&quot;""#);
    assert_eq!(quoteattr("a\nb\tc"), r##""a&#10;b&#9;c""##);
    assert!(blank(" \u{b}\n\u{1f}"));
    assert!(!blank(" x "));
}
