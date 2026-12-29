#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::faces::{deck_measure, FaceMemo};
use crate::fields::Clock;
use crate::fit::fit_slide;
use crate::resolve::resolve_slide;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::sync::Arc;

/// pptx2svg's frozen sample: slide 1 a title and a subtitle.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

#[test]
fn a_line_is_as_wide_as_its_letters_eighths() {
    let deck = deck();
    let entry = &deck.slides()[0];
    let measure = deck_measure(
        &FaceMemo::default().resolver(&deck, ooxml_fonts::testing::repo_office()),
        ooxml_fonts::testing::repo_office(),
    );
    let fitting = Fitting::new(
        &deck,
        entry,
        Clock::from_unix(0),
        &measure,
        ooxml_fonts::testing::repo_office(),
    );
    let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry)
        .unwrap()
        .unwrap();
    let fits = fit_slide(&fitting, &slide);
    // The title (28 pt bold, en-US, its East Asian face the theme's empty +mj-ea): its kana in
    // the face Windows PowerPoint falls back to, Yu Gothic (`ooxml_fonts::fallback`,
    // fallback-follows-windows-2026-12-03), in its bold cut, each letter a whole number of eighths of a point
    // (text-eighths-2026-12-29; the faces' own advances: 289.625 px). The Mac falls back to MS
    // Gothic, synthetically bold: 217.77 pt (290.36 px)
    let title = &fits[0].layout.columns[0].lines[0];
    let subtitle = &fits[1].layout.columns[0].lines[0];
    let widths = [title.width, subtitle.width];
    // (the subtitle by the face's own advances, as ooxml-common 0.38 measured it: 483.4375 px)
    let near = |(width, want): (&f64, f64)| (width - want).abs() < 1e-9;
    assert!(
        widths.iter().zip([289.6875, 483.583_333_333_333_4]).all(near),
        "{widths:?}"
    );
}

#[test]
fn each_shape_is_measured_back_to_front_with_where_its_text_shows() {
    let deck = deck();
    let entry = &deck.slides()[0];
    let measure = deck_measure(
        &FaceMemo::default().resolver(&deck, ooxml_fonts::testing::repo_office()),
        ooxml_fonts::testing::repo_office(),
    );
    let fitting = Fitting::new(
        &deck,
        entry,
        Clock::from_unix(0),
        &measure,
        ooxml_fonts::testing::repo_office(),
    );
    let slide = resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry)
        .unwrap()
        .unwrap();
    let sheet = SheetContext::new(&deck, ooxml_fonts::testing::repo_office(), &entry.part)
        .unwrap()
        .unwrap();
    let items = measured_items(&fitting, &slide, &sheet);
    assert_eq!(items.iter().map(|i| i.order).collect::<Vec<_>>(), [0, 1]);
    for item in &items {
        assert_eq!(item.kind, ItemKind::Shape);
        assert!(item.text && !item.opaque && item.route.is_none());
        let (region, area, bounds) = (item.region.unwrap(), item.area.unwrap(), item.bounds);
        // text with neither fill nor outline shows its ink, inside its text area, inside its box
        assert!(region.0 >= area.0 && region.2 <= area.2 && region.1 >= area.1 && region.3 <= area.3);
        assert!(area.0 >= bounds.0 && area.2 <= bounds.2 && area.1 >= bounds.1 && area.3 <= bounds.3);
        assert!(region.2 - region.0 < bounds.2 - bounds.0);
        // its one line's box goes on below the ink by the fifth no letter reaches
        let (ink, line) = (item.ink.unwrap(), item.line_boxes.unwrap());
        assert_eq!((line.0, line.1, line.2), (ink.0, ink.1, ink.2));
        let foot = (line.3 - ink.3) / (line.3 - line.1);
        assert!((foot - 0.2).abs() < 1e-6, "{foot}");
    }
}
