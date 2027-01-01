//! Letters on either side of a run's edge, against PowerPoint for Windows (decision
//! text-kerning-run-edges-2027-01-01): a made-up deck of boxes whose runs differ in one thing each
//! (`powerpoint/observations/windows/kerning-edges.json`).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_baselines::slide_texts;
use ooxml_drawingml::layout::metrics::setting;
use ooxml_drawingml::layout::LineContent;
use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::deck_measure;
use ooxml_render::TableMeasurer;
use ooxml_slides::Deck;
use ooxml_slides_layout::TextFit;
use ooxml_text::widths_on_line;
use serde_json::Value;
use std::sync::Arc;

/// Points in a pixel.
const PT: f64 = 0.75;
/// How far off a run's start may be: what the PDF's own places are off, twice.
const NEAR: f64 = 0.5;

/// Where each run of the one line of `fit` starts that begins with a letter, points, and that letter's
/// number among the letters of the line.
fn starts(fit: &TextFit, measure: &TableMeasurer) -> Vec<(usize, f64)> {
    let line = &fit.layout.columns[0].lines[0];
    let LineContent::Text { segments, .. } = &line.content else {
        return Vec::new();
    };
    let pieces = segments.iter().map(|s| {
        let p = &fit.layout.run(line.paragraph, s.run).unwrap();
        (setting(p, p.font_size.unwrap()), s.text.as_str())
    });
    let widths = widths_on_line(pieces, measure);
    assert!((widths.iter().sum::<f64>() - line.width).abs() < 1e-9);
    let (mut at, mut letters, mut out) = (0.0, 0, Vec::new());
    for (segment, width) in segments.iter().zip(widths) {
        if segment.text.starts_with(char::is_alphanumeric) {
            out.push((letters, at * PT));
        }
        let shown = |c: &char| !c.is_whitespace() && *c != '\u{ad}';
        letters += segment.text.chars().filter(shown).count();
        at += width;
    }
    out
}

/// Each run starts where PowerPoint starts it: 184 boxes, in four faces; the eight whose text has a tab or a soft
/// hyphen beside the edge are not held against it.
#[test]
fn runs_start_where_powerpoint_for_windows_starts_them() {
    let seen: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/windows/kerning-edges.json")).unwrap();
    let bytes: &[u8] = include_bytes!("../../powerpoint/observations/windows/kerning-edges.pptx");
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    let measure = deck_measure(&deck);
    let fits: Vec<TextFit> = slide_texts(&deck).into_iter().flatten().collect();
    let cases = seen["cases"].as_array().unwrap();
    assert_eq!(fits.len(), cases.len());
    let (mut checked, mut wrong) = (0, Vec::new());
    for (case, fit) in cases.iter().zip(&fits) {
        let [name, face] = [0, 1].map(|i| case[i].as_str().unwrap());
        if matches!(name, "tab" | "soft") {
            continue;
        }
        for (letter, ours) in starts(fit, &measure) {
            let theirs = case[3][letter].as_f64().unwrap();
            if (ours - theirs).abs() > NEAR {
                wrong.push(format!(
                    "{name}, {face}: run at letter {letter} starts at {ours:.2}, there {theirs}"
                ));
            }
            checked += 1;
        }
    }
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(checked > 650, "{checked}");
}
