#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::faces::{deck_measure, FaceMemo};
use crate::fields::Clock;
use crate::resolve::resolve_slide;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use std::sync::Arc;

/// pptx2svg's frozen sample: slide 1 a title and a subtitle.
pub(super) const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

fn deck() -> Deck {
    Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap()
}

/// What `of` finds of the first slide, its bodies and tables fitted.
pub(super) fn report_of<T>(
    deck: &Deck,
    of: impl Fn(&Fitting<'_>, &ResolvedSlide, &SheetContext<'_>, &[TextFit], &[TableFit]) -> T,
) -> T {
    let entry = &deck.slides()[0];
    let office = ooxml_fonts::testing::repo_office();
    let measure = deck_measure(&FaceMemo::default().resolver(deck, office), office);
    let fitting = Fitting::new(deck, entry, Clock::from_unix(0), &measure, office);
    let slide = resolve_slide(deck, office, entry).unwrap().unwrap();
    let sheet = SheetContext::new(deck, office, &entry.part).unwrap().unwrap();
    let (texts, tables) = fit_bodies_and_tables(&fitting, &slide);
    of(&fitting, &slide, &sheet, &texts, &tables)
}

pub(super) fn report(deck: &Deck, at: usize) -> (SlideReport, Vec<EmptyPlaceholder>) {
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
        line_boxes: None,
        route: None,
        placeholder: false,
    }
}

#[test]
fn two_texts_that_overlap_collide_once_unless_one_sits_on_an_opaque_shape() {
    let a = item(0, 0, (0.0, 0.0, 200_000.0, 200_000.0));
    let b = item(1, 1, (100_000.0, 100_000.0, 300_000.0, 300_000.0));
    let found = collisions(&[a.clone(), b.clone()], false, None);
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
    assert!(collisions(&[banner, b], false, None).is_empty());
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
    assert!(collisions(&[a.clone(), b.clone()], false, None).is_empty());
    assert_eq!(
        collisions(&[a, b], true, None),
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
        opaque: true,
        ..item(1, 1, (300_000.0, 50_000.0, 500_000.0, 200_000.0))
    };
    let line = Item {
        kind: ItemKind::Connector,
        text: false,
        region: None,
        area: None,
        route: Some(vec![(50_000.0, -10_000.0), (50_000.0, 300_000.0)]),
        ..item(2, 2, (50_000.0, -10_000.0, 50_000.0, 300_000.0))
    };
    let found = collisions(&[title, picture, line], false, None);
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
        margin_to_break: Some(1_000),
        broken: Vec::new(),
        autofit: Autofit::None,
        room: None,
    };
    assert!(fit.overflows() && fit.near_wrap());
    let within = FitFacts {
        overflow: 4_000,
        margin_to_break: Some(WRAP_MARGIN),
        ..fit
    };
    assert!(!within.overflows() && !within.near_wrap());
}

/// The sample with slide 1's shapes replaced by a text box `width` by 55 points holding `runs`
/// (Calibri, 20 points, the odd ones red).
fn deck_with_box(width: i64, runs: &[&str]) -> Deck {
    deck_with_paragraph(width, "", runs)
}

/// [`deck_with_box`], its paragraph with `properties`.
fn deck_with_paragraph(width: i64, properties: &str, runs: &[&str]) -> Deck {
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let runs: String = runs
        .iter()
        .enumerate()
        .map(|(k, text)| {
            let red = if k % 2 == 1 { "C00000" } else { "000000" };
            format!(
                "<a:r><a:rPr lang=\"en-US\" sz=\"2000\"><a:solidFill><a:srgbClr val=\"{red}\"/></a:solidFill>\
                 <a:latin typeface=\"Calibri\"/></a:rPr><a:t>{text}</a:t></a:r>"
            )
        })
        .collect();
    let slide = format!(
        "<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:cSld><p:spTree><p:nvGrpSpPr>\
         <p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"box\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>\
         <a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"698500\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
         </p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/><a:lstStyle/><a:p>{properties}{runs}</a:p>\
         </p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>",
        width * 12_700
    );
    Deck::read(package.with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))).unwrap()
}

/// `powerpoint/observations/text-word-across-runs.json`, `plain` at 150 points: the word stays
/// whole, so the text takes three lines, one more than the box holds, however its runs are cut.
#[test]
fn a_word_over_two_runs_counts_the_lines_powerpoint_gives_it() {
    for runs in [&["Several climbershouse and"][..], &["Several climbers", "house and"]] {
        let fit = &report(&deck_with_box(150, runs), 0).0.fits[0].1;
        assert_eq!((fit.lines.as_slice(), fit.overflows()), (&[3][..], true), "{runs:?}");
    }
    let fit = &report(&deck_with_box(190, &["Several climbers", "house and"]), 0)
        .0
        .fits[0]
        .1;
    assert_eq!((fit.lines.as_slice(), fit.overflows()), (&[2][..], false));
}

/// `one-after` at 120 points: a word too wide for the box takes two lines of its own, so the text
/// takes one more than the box holds.
#[test]
fn a_word_too_wide_for_its_box_counts_the_lines_it_is_broken_over() {
    for runs in [&["An incomprehensibilities"][..], &["An incomprehen", "sibilities"]] {
        let fit = &report(&deck_with_box(120, runs), 0).0.fits[0].1;
        assert_eq!((fit.lines.as_slice(), fit.overflows()), (&[3][..], true), "{runs:?}");
        assert!(fit.margin_to_wrap.unwrap() >= 0, "{runs:?}");
    }
}

/// `powerpoint/observations/windows/bullets.json`, `roman wraps`: a number wider than its hang leaves
/// the first line less room, in the lines counted, the height needed and how near a line is to its wrap.
#[test]
fn a_number_wider_than_its_hang_leaves_the_first_line_less_room() {
    let fit = |width: i64, start: u32| {
        let number = format!(
            "<a:pPr marL=\"254000\" indent=\"-254000\"><a:buFont typeface=\"+mj-lt\"/>\
             <a:buAutoNum type=\"romanUcPeriod\" startAt=\"{start}\"/></a:pPr>"
        );
        let deck = deck_with_paragraph(width, &number, &["Barge and kiln under"]);
        report(&deck, 0).0.fits[0].1.clone()
    };
    // I. and XXXVIII.
    let (narrow, wide) = (fit(215, 1), fit(215, 38));
    assert_eq!((narrow.lines.as_slice(), wide.lines.as_slice()), (&[1][..], &[2][..]));
    assert_eq!(wide.needed, 2 * narrow.needed);
    let least = |start| fit(300, start).margin_to_wrap.unwrap();
    assert!(least(1) - least(38) > 40 * 12_700, "{} {}", least(1), least(38));
}
