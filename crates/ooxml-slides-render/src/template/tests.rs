#![allow(clippy::unwrap_used)]

//! pptx2svg 0.3.10's template views (`tests/test_templates.py`) on its frozen sample: layout
//! L2 "Title and Content" and master M0, unnamed (its theme "Office Theme").

use super::*;
use crate::document::RenderOptions;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Sheet;
use ooxml_slides_layout::fields::Clock;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

fn view(key: Sheet) -> String {
    let deck = Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap();
    let template = deck.template(&key).unwrap().unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    let options = RenderOptions::at(Clock::from_unix(1_769_850_000));
    render_template(&deck, &template, &fonts, &options)
        .unwrap()
        .unwrap()
        .svg
}

/// A layout: its root marked, each placeholder outlined in the grey dash with its tag, the
/// banner naming it.
#[test]
fn a_layout_s_placeholders_are_outlined_and_tagged() {
    let svg = view(Sheet::Layout(2));
    assert!(svg.contains(concat!(
        r#"data-template="layout" data-template-part="ppt/slideLayouts/slideLayout2.xml" "#,
        r#"data-template-name="Title and Content" viewBox"#
    )));
    assert_eq!(
        svg.matches(r##"stroke="#7F7F7F" stroke-dasharray="5.333 4""##).count(),
        5
    );
    for tag in ["title", "content 1", "dt 10", "ftr 11", "sldNum 12"] {
        assert!(svg.contains(&format!(">{tag}</tspan>")), "{tag}");
    }
    assert!(svg.contains("Layout \u{201c}Title and Content\u{201d} \u{b7} placeholders outlined"));
    assert_eq!(svg.matches(r#"aria-label="template view tag""#).count(), 6);
    // the slide number shows its own text: the view is of no slide
    assert!(svg.contains("\u{2039}#\u{203a}"));
}

/// An unnamed master: its root's name empty, its banner its theme's name.
#[test]
fn an_unnamed_master_shows_its_theme_s_name() {
    let svg = view(Sheet::Master(0));
    assert!(svg.contains(concat!(
        r#"data-template="master" data-template-part="ppt/slideMasters/slideMaster1.xml" "#,
        r#"data-template-name="" "#
    )));
    assert!(svg.contains("Master \u{201c}Office Theme\u{201d} \u{b7} placeholders outlined"));
}

/// The tag's size, a ninety-sixth of the slide's width at 8 pt least; its width estimate.
#[test]
fn the_tag_size_and_width() {
    assert!((tag_size(12_192_000.0) - 10.0).abs() < 1e-9);
    assert!((tag_size(9_144_000.0) - 8.0).abs() < 1e-9);
    assert!((tag_size(24_384_000.0) - 20.0).abs() < 1e-9);
    assert!((text_width("title", 10.0) - 40.0 * PT).abs() < 1e-6);
}
