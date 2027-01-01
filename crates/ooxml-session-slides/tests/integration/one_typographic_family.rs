//! Cuts of one typographic family (name ID 16), weight and style -- a regular beside its Display and
//! Small -- each drawn as itself, as wide as it is laid out, whichever file is first in the
//! application's folder (decision laid-out-face-drawn-2026-12-31): in a text box, a table and a
//! chart, and beside the font package's own. Every letter of the made-up faces is a box of the
//! face's own height.

use crate::application_fonts::chart_deck;
use crate::named_weights::{deck, drawn, laid_out, opened_with, slide, table, Box};
use ooxml_fonts::testing::{font_folder, BoxFace};
use ooxml_session::{CallContext, DocKind, Session};
use serde_json::json;
use std::sync::Arc;

/// A face: its family, its typographic subfamily (`None`: it names no typographic family), its
/// weight and width class, and its letters' height and advance.
type Cut = (&'static str, Option<&'static str>, (u16, u16), i16, i16);

static HARBOUR: [Cut; 5] = [
    ("Harbour", None, (400, 5), 1400, 1200),
    ("Harbour Display", Some("Display"), (400, 5), 300, 900),
    ("Harbour Small", Some("Small"), (400, 5), 800, 1000),
    ("Harbour Light", Some("Light"), (300, 5), 500, 800),
    ("Harbour Condensed", Some("Condensed"), (400, 3), 1100, 700),
];

fn file(cut: &Cut, typographic: &str) -> Vec<u8> {
    let (family, sub, class, height, advance) = *cut;
    let face = BoxFace {
        family,
        typographic: sub.map(|sub| (typographic, sub)),
        class,
        height,
        advance,
        kern: None,
    };
    face.file()
}

/// A font folder of `cuts`, their files named in this order or in the other.
fn folder(name: &str, cuts: &[Cut], typographic: &str, turned: bool) -> String {
    let at = |n: usize| if turned { cuts.len() - n } else { n };
    let files: Vec<(String, Vec<u8>)> = cuts
        .iter()
        .enumerate()
        .map(|(n, cut)| (format!("{}.ttf", at(n)), file(cut, typographic)))
        .collect();
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, f)| (n.as_str(), f.clone())).collect();
    font_folder(&format!("{name}-{turned}"), &files)
}

fn picture(s: &Session, bytes: Arc<[u8]>) -> Vec<u8> {
    let doc = s.open(bytes, DocKind::Pptx, "deck.pptx").unwrap().to_string();
    let ask = json!({"doc": doc, "slides": [1], "width": 1600});
    let result = s.call("render", ask, &CallContext::default());
    result.app.files.first().expect("one image").bytes.to_vec()
}

/// The height in points of the ink in each of `boxes`, one line each.
fn heights(png: &[u8], boxes: &[Box]) -> Vec<f64> {
    let picture = tiny_skia::Pixmap::decode_png(png).unwrap();
    let (width, scale) = (picture.width() as usize, f64::from(picture.width()) / 720.0);
    let inked = |y: usize| (0..width).any(|x| picture.pixels()[y * width + x].red() < 160);
    let rows = |top: i64, height: i64| (top as f64 * scale) as usize..((top + height) as f64 * scale) as usize;
    let ink = |(_, _, [_, top, _, height]): &Box| rows(*top, *height).filter(|y| inked(*y)).count();
    boxes.iter().map(|b| ink(b) as f64 / scale).collect()
}

fn boxes(faces: &[&'static str]) -> Vec<Box> {
    let at = |n: i64| [20, 10 + 35 * n, 690, 30];
    faces.iter().zip(0..).map(|(face, n)| (*face, false, at(n))).collect()
}

/// `height` of 2048 units at the texts' 14 pt.
fn points(height: i16) -> f64 {
    f64::from(height) / 2048.0 * 14.0
}

#[test]
fn each_cut_of_a_typographic_family_is_drawn_as_itself() {
    let faces = HARBOUR.map(|cut| cut.0);
    // as a deck may write a name, too
    let boxes = boxes(&[&faces[..], &["harbour display"]].concat());
    let expected = HARBOUR.iter().chain([&HARBOUR[1]]);
    let mut pictures = Vec::new();
    for turned in [false, true] {
        let (s, resolver) = opened_with(&folder("one-family", &HARBOUR, "Harbour", turned));
        let bytes = deck(&boxes, "none");
        let id = s.open(Arc::clone(&bytes), DocKind::Pptx, "deck.pptx").unwrap();
        let widths = drawn(&s, &id.to_string(), &boxes);
        let png = picture(&s, bytes);
        for (((asked, ..), cut), ((_, ink), high)) in boxes
            .iter()
            .zip(expected.clone())
            .zip(widths.into_iter().zip(heights(&png, &boxes)))
        {
            let laid = laid_out(&resolver, asked, false);
            println!("{turned} {asked}: laid out {laid:.2}, ink {ink:.2}, {high:.2} high");
            assert!(
                (high - points(cut.3)).abs() < 1.0,
                "{turned} {asked}: {high:.2} pt high"
            );
            // (letters advance by whole eighths of a point)
            assert!((laid - ink).abs() < laid / 50.0, "{turned} {asked}: {laid:.2} {ink:.2}");
        }
        // (in "No Style, No Grid": a table without a style has lines, which are ink too)
        let bare = "<a:tblPr><a:tableStyleId>{2D5ABB26-0587-4C30-8999-92F81FD0307C}</a:tableStyleId></a:tblPr>";
        let cell = picture(&s, slide(&table("Harbour").replace("<a:tblPr/>", bare)));
        // (its first line)
        let high = heights(&cell, &[("Harbour", false, [20, 382, 515, 18])]);
        assert!(
            (high[0] - points(1400)).abs() < 1.0,
            "{turned}: a table's text is {high:?} pt high"
        );
        pictures.push([png, cell, picture(&s, chart_deck("Harbour"))]);
    }
    assert!(pictures[0] == pictures[1], "the order of the files changes no picture");
}

/// A family no file has as its name ID 1: one of its cuts, the same laid out and drawn.
#[test]
fn a_typographic_name_alone_is_drawn_as_it_is_laid_out() {
    let quay: [Cut; 2] = [
        ("Quay Text", Some("Text"), (400, 5), 1400, 1200),
        ("Quay Display", Some("Display"), (400, 5), 300, 900),
    ];
    let boxes = boxes(&["Quay", "Quay Text", "Quay Display"]);
    for turned in [false, true] {
        let (s, resolver) = opened_with(&folder("typographic-alone", &quay, "Quay", turned));
        let advance = |face: &str| laid_out(&resolver, face, false);
        let taken = quay
            .iter()
            .find(|cut| (advance(cut.0) - advance("Quay")).abs() < 0.01)
            .unwrap();
        let found = heights(&picture(&s, deck(&boxes, "none")), &boxes);
        for (high, cut) in found.iter().zip([taken, &quay[0], &quay[1]]) {
            assert!((high - points(cut.3)).abs() < 1.0, "{turned} {}: {found:?}", cut.0);
        }
    }
}

/// A Display cut the application adds to a family of the font package's: the package's own is drawn
/// as before.
#[test]
fn a_cut_beside_the_packages_family_leaves_it_as_it_is() {
    let display: [Cut; 1] = [("Open Sans Display", Some("Display"), (400, 5), 300, 900)];
    let own = boxes(&["Open Sans"]);
    let (with, _) = opened_with(&folder("beside", &display, "Open Sans", false));
    let (without, _) = opened_with(&font_folder("beside-none", &[]));
    assert!(picture(&with, deck(&own, "none")) == picture(&without, deck(&own, "none")));
    let both = boxes(&["Open Sans", "Open Sans Display"]);
    let found = heights(&picture(&with, deck(&both, "none")), &both);
    assert!((found[1] - points(300)).abs() < 1.0 && found[0] > 8.0, "{found:?}");
}
