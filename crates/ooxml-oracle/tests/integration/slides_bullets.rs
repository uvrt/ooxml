//! Bullets and the lines beside them as PowerPoint for Windows places them (`powerpoint/observations/
//! windows/bullets.json`, decision text-bullets-2026-12-30), in shapes and table cells.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_baselines::slide_texts;
use crate::slides_breaks::left;
use ooxml_drawingml::drawable::Transform;
use ooxml_drawingml::layout::{lay_out, Column, LineContent};
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::CLOCK;
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use ooxml_slides_layout::fit::{fit_table, Fitting};
use ooxml_slides_layout::resolve::resolve_slide;
use serde_json::{json, Value};
use std::sync::Arc;

const PX: f64 = 4.0 / 3.0;
/// The PDFs are on a grid of 0.12 pt, each box a part of a pixel off; the widths of a line's
/// letters and of its bullet add up in where it begins (0.33 pt at most here).
const NEAR: f64 = 0.35;
/// The boxes we do not lay out as PowerPoint does: right-to-left paragraphs, tabs in text that is not
/// left-aligned, `anchorCtr` on a table's cell, and a face we have no widths of (Yu Gothic). One that no longer differs leaves the list.
const MISSES: [&str; 9] = [
    "tab|ctr",
    "tab|r",
    "rtl|l",
    "rtl|ctr",
    "rtl|r",
    "cell char anchorCtr|l",
    "cell char anchorCtr|r",
    "Yu Gothic 28",
    "Yu Gothic 36",
];

/// How far below its box a line is still in the record, from the box's top, pt.
const SEEN: f64 = 74.0 + 12.0;

/// A column's lines as the record has them, and its first picture bullet: left, top, width, height.
fn drawn(column: &Column) -> (Vec<Value>, Option<[f64; 4]>) {
    let points = |px: f64| px / PX;
    let line = |line: &ooxml_drawingml::layout::LaidLine| {
        let (text, bullet) = match &line.content {
            LineContent::Text { segments, bullet } => (
                segments.iter().map(|s| s.text.as_str()).collect::<String>(),
                bullet.as_ref().map(|b| points(b.x)),
            ),
            LineContent::Blank => (String::new(), None),
        };
        let shows = !text.trim().is_empty();
        (shows || bullet.is_some()).then(|| {
            json!([
                text.trim(),
                shows.then(|| left(line)),
                points(column.y_start + line.baseline),
                bullet
            ])
        })
    };
    let picture = column.pictures.first().map(|p| {
        let top = column.y_start + p.baseline - p.shape.raised - p.shape.height;
        [p.x, top, p.shape.width, p.shape.height].map(points)
    });
    let seen = column.lines.iter();
    let seen = seen.filter(|l| points(column.y_start + l.baseline) < SEEN);
    (seen.filter_map(line).collect(), picture)
}

fn near(ours: &Value, theirs: &Value) -> bool {
    // (the PDF leaves out the spaces of a justified line)
    let letters = |text: &Value| Some(text.as_str()?.split_whitespace().collect::<String>());
    match (ours.as_f64(), theirs.as_f64()) {
        (Some(ours), Some(theirs)) => (ours - theirs).abs() < NEAR,
        _ => letters(ours) == letters(theirs) && ours.is_null() == theirs.is_null(),
    }
}

/// Whether the lines and the picture of `column` stand where the record's `case` has them.
fn same(case: &Value, (lines, picture): &(Vec<Value>, Option<[f64; 4]>)) -> bool {
    let alike = |ours: &Value, theirs: &Value| {
        let (ours, theirs) = (ours.as_array().unwrap(), theirs.as_array().unwrap());
        ours.iter().zip(theirs).all(|(ours, theirs)| near(ours, theirs))
    };
    let theirs = case[1].as_array().unwrap();
    let beside = match (picture, case.get(2)) {
        // (the PDF states a picture's size on a grid of its own, up to 0.95 pt off)
        (Some(ours), Some(theirs)) => ours
            .iter()
            .zip(theirs.as_array().unwrap())
            .all(|(ours, theirs)| (ours - theirs.as_f64().unwrap()).abs() < 0.95),
        (None, None) => true,
        _ => false,
    };
    beside && lines.len() == theirs.len() && lines.iter().zip(theirs).all(|(ours, theirs)| alike(ours, theirs))
}

#[test]
fn a_bullet_stands_beside_its_text_where_powerpoint_has_it() {
    let bytes = include_bytes!("../../powerpoint/observations/windows/bullets.pptx");
    let seen: Value = serde_json::from_str(include_str!("../../powerpoint/observations/windows/bullets.json")).unwrap();
    let deck = Deck::read(Package::open(Arc::from(&bytes[..]), &Limits::default()).unwrap()).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let slides = seen["slides"].as_array().unwrap();
    assert_eq!(slides.len(), deck.slides().len());
    let (mut wrong, mut checked, mut in_arial) = (Vec::new(), 0, 0);
    for ((boxes, texts), entry) in slides.iter().zip(slide_texts(&deck)).zip(deck.slides()) {
        let boxes = boxes.as_array().unwrap();
        let ours: Vec<_> = if texts.is_empty() {
            let fitting = Fitting::new(&deck, entry, CLOCK, &measure, repo_office());
            let slide = resolve_slide(&deck, repo_office(), entry).unwrap().unwrap();
            let table = fit_table(&fitting, &slide, &[0]).unwrap();
            let frame = Transform {
                extent_width: 150.0 * 12_700.0,
                extent_height: 60.0 * 12_700.0,
                ..Transform::default()
            };
            (0..boxes.len())
                .map(|at| table.text((at / 3, at % 3)).unwrap())
                .map(|text| drawn(&lay_out(text, &frame, POWERPOINT.layout(), &measure).columns[0]))
                .collect()
        } else {
            texts.iter().map(|fit| drawn_columns(&fit.layout.columns)).collect()
        };
        assert_eq!(boxes.len(), ours.len());
        for (case, ours) in boxes.iter().zip(&ours).filter(|(case, _)| !case[1].is_null()) {
            let same = same(case, ours);
            if let (Some(_), Some(theirs), Some(picture)) = (arial(case), case.get(2), ours.1) {
                // (by Arimo's win ascent it stands 0.46 pt too high at 28 pt)
                let above = |baseline: &Value, top: f64, height: f64| baseline.as_f64().unwrap() - top - height / 2.0;
                let theirs = above(&case[1][0][2], theirs[1].as_f64().unwrap(), theirs[3].as_f64().unwrap());
                let ours = above(&ours.0[0][2], picture[1], picture[3]);
                assert!((ours - theirs).abs() < 0.2, "{case}: {ours:.2} not {theirs:.2}");
                in_arial += 1;
            }
            if MISSES.iter().any(|name| case[0] == *name) {
                assert!(!same, "{case}: as PowerPoint's now, take it out");
            } else if !same {
                wrong.push(format!("{case}\n   ours {ours:.2?}"));
            }
            checked += 1;
        }
    }
    assert!(wrong.is_empty(), "{} of {checked}\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!((checked, in_arial), (320, 4));
}

/// The name of a `case` of a picture bullet beside Arial.
fn arial(case: &Value) -> Option<&str> {
    case[0].as_str().filter(|name| name.starts_with("Arial "))
}

/// The lines of all of a text's columns, in order.
fn drawn_columns(columns: &[Column]) -> (Vec<Value>, Option<[f64; 4]>) {
    let mut all: Vec<_> = columns.iter().map(drawn).collect();
    let picture = all.iter_mut().find_map(|(_, picture)| picture.take());
    (all.into_iter().flat_map(|(lines, _)| lines).collect(), picture)
}
