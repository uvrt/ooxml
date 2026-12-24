#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::faces::{deck_measure, FaceMemo};
use crate::fields::Clock;
use crate::resolve::resolve_slide;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::sync::Arc;

/// pptx2svg's frozen sample: slide 1 a title and a subtitle.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

fn report(deck: &Deck, at: usize) -> (SlideReport, Vec<EmptyPlaceholder>) {
    let entry = &deck.slides()[at];
    let measure = deck_measure(
        &FaceMemo::default().resolver(deck, ooxml_fonts::testing::repo_office()),
        ooxml_fonts::testing::repo_office(),
    );
    let fitting = Fitting::new(
        deck,
        entry,
        Clock::from_unix(0),
        &measure,
        ooxml_fonts::testing::repo_office(),
    );
    let slide = resolve_slide(deck, ooxml_fonts::testing::repo_office(), entry)
        .unwrap()
        .unwrap();
    let sheet = SheetContext::new(deck, ooxml_fonts::testing::repo_office(), &entry.part)
        .unwrap()
        .unwrap();
    let (w, h) = deck.size();
    (
        slide_report(&fitting, &slide, &sheet, (w as f64, h as f64)),
        empty_placeholders(&sheet),
    )
}

#[test]
fn each_shape_holding_text_has_its_fit_and_a_title_slide_has_no_problem() {
    let deck = deck();
    let (report, empty) = report(&deck, 0);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert!(empty.is_empty());
    assert_eq!(report.fits.len(), 2);
    for (_, fit) in &report.fits {
        assert_eq!(fit.lines, [1]);
        assert!(fit.needed > 0 && fit.needed <= fit.available);
        assert_eq!(fit.overflow, 0);
        assert!(fit.slack >= TOLERANCE as i64);
        assert!(!fit.overflows());
    }
}

fn item(path: usize, order: usize, bounds: Rect) -> Item {
    Item {
        path: vec![path],
        kind: ItemKind::Shape,
        order,
        bounds,
        opaque: false,
        outlined: false,
        text: true,
        region: Some(bounds),
        area: Some(bounds),
        ink: None,
        route: None,
        placeholder: false,
    }
}

#[test]
fn two_texts_that_overlap_collide_once_unless_one_sits_on_an_opaque_shape() {
    let a = item(0, 0, (0.0, 0.0, 200_000.0, 200_000.0));
    let b = item(1, 1, (100_000.0, 100_000.0, 300_000.0, 300_000.0));
    let found = collisions(&[a.clone(), b.clone()], false);
    assert_eq!(
        found,
        [Problem::Overlap {
            detail: Overlap::Text,
            shape: vec![1],
            other: vec![0],
            amount: 10_000_000_000,
        }]
    );
    // a label wholly on an opaque banner behind it is meant
    let banner = Item {
        opaque: true,
        bounds: (0.0, 0.0, 400_000.0, 400_000.0),
        ..a
    };
    assert!(collisions(&[banner, b], false).is_empty());
}

#[test]
fn with_boxes_two_text_boxes_whose_boxes_overlap_where_their_text_does_not_collide() {
    // side by side labels: the text keeps apart, the frames run into each other
    let a = Item {
        region: Some((0.0, 0.0, 100_000.0, 100_000.0)),
        ..item(0, 0, (0.0, 0.0, 300_000.0, 100_000.0))
    };
    let b = Item {
        region: Some((350_000.0, 0.0, 400_000.0, 100_000.0)),
        ..item(1, 1, (200_000.0, 0.0, 400_000.0, 100_000.0))
    };
    assert!(collisions(&[a.clone(), b.clone()], false).is_empty());
    assert_eq!(
        collisions(&[a, b], true),
        [Problem::Overlap {
            detail: Overlap::Box,
            shape: vec![1],
            other: vec![0],
            amount: 10_000_000_000,
        }]
    );
}

#[test]
fn a_shape_over_a_placeholder_holding_text_and_a_line_through_text_are_reported() {
    let title = Item {
        placeholder: true,
        ..item(0, 0, (0.0, 0.0, 400_000.0, 100_000.0))
    };
    let picture = Item {
        kind: ItemKind::Picture,
        text: false,
        region: None,
        area: None,
        ink: None,
        opaque: true,
        ..item(1, 1, (300_000.0, 50_000.0, 500_000.0, 200_000.0))
    };
    let line = Item {
        kind: ItemKind::Connector,
        text: false,
        region: None,
        area: None,
        ink: None,
        route: Some(vec![(50_000.0, -10_000.0), (50_000.0, 300_000.0)]),
        ..item(2, 2, (50_000.0, -10_000.0, 50_000.0, 300_000.0))
    };
    let found = collisions(&[title, picture, line], false);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        matches!(&found[0], Problem::Overlap { detail: Overlap::Placeholder, shape, other, .. }
        if *shape == [1] && *other == [0])
    );
    assert!(
        matches!(&found[1], Problem::Overlap { detail: Overlap::Line, shape, other, amount }
        if *shape == [2] && *other == [0] && *amount == 100_000)
    );
}

#[test]
fn a_fit_past_its_allowance_overflows_and_a_tight_line_is_near_its_wrap() {
    let fit = FitFacts {
        needed: 120_000,
        available: 100_000,
        overflow: 20_000,
        slack: 5_000,
        lines: vec![2],
        margin_to_wrap: Some(1_000),
        autofit: Autofit::None,
    };
    assert!(fit.overflows() && fit.near_wrap());
    let within = FitFacts {
        overflow: 4_000,
        margin_to_wrap: Some(WRAP_MARGIN),
        ..fit
    };
    assert!(!within.overflows() && !within.near_wrap());
}
