//! Where lines of many faces stand in PowerPoint for Windows (`powerpoint/observations/windows/
//! faces.json`, decision text-reaches-2026-12-30): one line and several, anchored top, middle and
//! bottom, spaced, two faces on a line, bold and italic, and in a table's cells. And where the bold,
//! italic and bold italic cuts with integers of their own do, alone and beside others
//! (`cuts.json`, decision text-reach-cuts-2027-01-01).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_drawingml::drawable::Transform;
use ooxml_drawingml::layout::{lay_out, Column, LineContent};
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::CLOCK;
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_slides::Deck;
use ooxml_slides_layout::fit::{fit_table, Fitting};
use ooxml_slides_layout::{fit_bodies_and_tables, resolve_slide, Layer};
use serde_json::Value;
use std::sync::Arc;

/// Points in a pixel.
const PT: f64 = 0.75;
/// EMU in a point.
const EMU: f64 = 12_700.0;
/// How far off a baseline may be: the PDF's own step.
const NEAR: f64 = 0.165;
/// The boxes, by slide and name, whose lines stand elsewhere: PowerPoint stands Bembo's bold by the
/// integers of its bold italic. One that no longer differs leaves the list.
const MISSES: [(&str, &str); 1] = [("cuts", "Bembo bold")];

/// The baselines of the lines with text of `columns`, points below the box's top.
fn baselines(columns: &[Column]) -> Vec<f64> {
    let shown = |content: &LineContent| match content {
        LineContent::Text { segments, .. } => segments.iter().any(|s| !s.text.trim().is_empty()),
        LineContent::Blank => false,
    };
    let lines = columns.iter().flat_map(|c| c.lines.iter().map(move |l| (c, l)));
    let lines = lines.filter(|(_, line)| shown(&line.content));
    lines
        .map(|(column, line)| (column.y_start + line.baseline) * PT)
        .collect()
}

#[test]
fn lines_of_every_face_stand_where_powerpoint_for_windows_stands_them() {
    let checked = compare(
        include_bytes!("../../powerpoint/observations/windows/faces.pptx"),
        include_str!("../../powerpoint/observations/windows/faces.json"),
    );
    assert!(checked > 1_500, "{checked}");
}

#[test]
fn lines_of_every_cut_stand_where_powerpoint_for_windows_stands_them() {
    let checked = compare(
        include_bytes!("../../powerpoint/observations/windows/cuts.pptx"),
        include_str!("../../powerpoint/observations/windows/cuts.json"),
    );
    assert!(checked > 400, "{checked}");
}

/// Holds our lines of the deck `bytes` to the baselines of `seen`; how many it compared.
fn compare(bytes: &[u8], seen: &str) -> usize {
    let seen: Value = serde_json::from_str(seen).unwrap();
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let slides = seen["slides"].as_array().unwrap();
    assert_eq!(slides.len(), deck.slides().len());
    let (mut wrong, mut checked) = (Vec::new(), 0);
    for (slide, entry) in slides.iter().zip(deck.slides()) {
        let fitting = Fitting::new(&deck, entry, CLOCK, &measure, repo_office());
        let resolved = resolve_slide(&deck, repo_office(), entry).unwrap().unwrap();
        let (bodies, tables) = fit_bodies_and_tables(&fitting, &resolved);
        let bodies = bodies.iter().filter(|f| f.layer == Layer::Slide);
        let mut ours: Vec<Vec<f64>> = bodies.map(|fit| baselines(&fit.layout.columns)).collect();
        for found in &tables {
            let table = fit_table(&fitting, &resolved, &found.path).unwrap();
            let (mut top, mut lines) = (0.0, Vec::new());
            for (row, height) in found.row_heights.iter().enumerate() {
                let frame = Transform {
                    extent_width: 180.0 * EMU,
                    extent_height: *height,
                    ..Transform::default()
                };
                let text = lay_out(table.text((row, 0)).unwrap(), &frame, POWERPOINT.layout(), &measure);
                lines.extend(baselines(&text.columns).iter().map(|b| top + b));
                top += height / EMU;
            }
            ours.push(lines);
        }
        let (face, boxes) = (slide[0].as_str().unwrap(), slide[1].as_array().unwrap());
        assert_eq!(boxes.len(), ours.len(), "{face}");
        for (case, ours) in boxes.iter().zip(&ours) {
            let (name, Some(theirs)) = (case[0].as_str().unwrap(), case[1].as_array()) else {
                continue;
            };
            let apart = |(ours, theirs): (&f64, &Value)| (ours - theirs.as_f64().unwrap()).abs() > NEAR;
            let differs = ours.len() != theirs.len() || ours.iter().zip(theirs).any(apart);
            checked += ours.len();
            if MISSES.contains(&(face, name)) {
                assert!(differs, "{face} {name}: as PowerPoint's now, take it out");
            } else if differs {
                wrong.push(format!("{face}, {name}: {ours:.2?}, not {theirs:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {checked}\n{}", wrong.len(), wrong.join("\n"));
    checked
}
