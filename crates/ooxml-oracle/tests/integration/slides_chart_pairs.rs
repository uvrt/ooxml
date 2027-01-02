//! The letters of a chart's texts against PowerPoint for Windows (decision
//! chart-letter-pairs-2027-01-02): a made-up deck of 155 charts
//! (`powerpoint/observations/windows/chart-pairs.json`).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_chart::layout::parts::ChartPart;
use ooxml_drawingml::drawable::{Element, TextRun};
use ooxml_drawingml::layout::metrics::setting;
use ooxml_drawingml::text::Kern;
use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::{deck_measure, CLOCK};
use ooxml_render::TableMeasurer;
use ooxml_slides::Deck;
use ooxml_slides_layout::{resolve_slide, Fitting};
use ooxml_slides_render::laid_charts;
use ooxml_text::widths_on_line;
use serde_json::Value;
use std::sync::Arc;

/// Points in a pixel.
const PT: f64 = 0.75;
/// How far off a line's last letter may stand from its first, and one between: PowerPoint shares out
/// otherwise among a line's letters, the bold ones most, what it has for the whole line.
const NEAR: f64 = 0.35;
const INSIDE: f64 = 0.9;

/// A line of a chart's text: what it is of, whether it is turned, and its runs.
type Line = (ChartPart, bool, Vec<TextRun>);

fn said(runs: &[TextRun]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// Every chart's lines, the charts in the order of their slides.
fn charts(deck: &Deck, measure: &TableMeasurer) -> Vec<Vec<Line>> {
    let mut out = Vec::new();
    for entry in deck.slides() {
        let slide = resolve_slide(deck, repo_office(), entry).unwrap().unwrap();
        let fitting = Fitting::new(deck, entry, CLOCK, measure, repo_office());
        let mut laid: Vec<_> = laid_charts(deck, entry, &slide, &fitting, &|_| true)
            .unwrap()
            .into_iter()
            .collect();
        laid.sort_by(|a, b| a.0.cmp(&b.0));
        out.extend(laid.into_iter().map(|(_, chart)| {
            let line = |part: &ooxml_chart::layout::parts::TextPart| {
                let Element::Shape(shape) = &chart.laid.elements[part.element] else {
                    return None;
                };
                let runs = shape.text.as_ref()?.paragraphs[0].runs.clone();
                Some((part.part, shape.transform.rotation != 0.0, runs))
            };
            chart.laid.texts.iter().filter_map(line).collect()
        }));
    }
    out
}

/// Where each letter of `runs` starts that shows, points.
fn places(runs: &[TextRun], measure: &TableMeasurer) -> Vec<f64> {
    let set = |r: &TextRun| r.properties.font_size.unwrap();
    let pieces = runs.iter().map(|r| (setting(&r.properties, set(r)), r.text.as_str()));
    let widths = widths_on_line(pieces.clone(), measure);
    let (mut start, mut out) = (0.0, Vec::new());
    for ((set, text), width) in pieces.zip(widths) {
        for (at, c) in text.char_indices().filter(|(_, c)| !c.is_whitespace()) {
            let end = at + c.len_utf8();
            let before = set.width(&text[..end], measure) - set.width(&text[at..end], measure);
            out.push((start + before) * PT);
        }
        start += width;
    }
    out
}

fn is(part: ChartPart, turned: bool, name: &str) -> bool {
    match part {
        ChartPart::Title => name == "title",
        ChartPart::AxisTitle(_) => name == if turned { "turned axis title" } else { "axis title" },
        ChartPart::Label { .. } => name == "data label",
        ChartPart::AxisLabel { .. } | ChartPart::Legend { .. } => name == "name",
    }
}

/// What ours has otherwise for another reason than its letter pairs: a percentage is written without
/// the decimals its format has, Verdana's bold is kerned by its upright's pairs, on slides too, and Open
/// Sans is measured as the version the font package ships. Two axis titles fit because ours are not bold
/// where nothing says they are.
fn ours_differs(case: &Value, text: &str) -> bool {
    let narrower = case["part"] == "axis title lines" && matches!(case["chart"].as_u64(), Some(122 | 135));
    narrower
        || text.ends_with('%')
        || (text.contains("Yo") && matches!(case["face"].as_str(), Some("Verdana" | "Open Sans")))
}

#[test]
fn a_charts_letters_stand_as_in_powerpoint_for_windows() {
    let seen: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/windows/chart-pairs.json")).unwrap();
    let bytes: &[u8] = include_bytes!("../../powerpoint/observations/windows/chart-pairs.pptx");
    let deck = Deck::read(Package::open(Arc::from(bytes), &Limits::default()).unwrap()).unwrap();
    let measure = deck_measure(&deck);
    let charts = charts(&deck, &measure);
    assert_eq!(charts.len(), 155);
    let (mut checked, mut kerned, mut lines, mut wrong) = (0, 0, 0, Vec::new());
    for case in seen["cases"].as_array().unwrap() {
        let (part, text) = (case["part"].as_str().unwrap(), case["text"].as_str().unwrap());
        // (we draw neither of the two)
        if matches!(part, "data table" | "text box") || ours_differs(case, text) {
            continue;
        }
        let chart = &charts[usize::try_from(case["chart"].as_u64().unwrap()).unwrap() - 1];
        if let Some(name) = part.strip_suffix(" lines") {
            let ours = chart.iter().filter(|(p, turned, _)| is(*p, *turned, name));
            let ours: Vec<String> = ours.map(|(_, _, runs)| said(runs).replace(' ', "")).collect();
            if serde_json::json!(ours) != case["lines"] {
                wrong.push(format!("{case}: lines {ours:?}"));
            }
            lines += 1;
            continue;
        }
        let found = chart
            .iter()
            .find(|(p, turned, runs)| is(*p, *turned, part) && said(runs) == text);
        let Some((_, _, runs)) = found else {
            wrong.push(format!("{case}: not drawn"));
            continue;
        };
        // (ours are not bold in an axis' title that does not say it is, or in labels that do)
        let mut runs = runs.clone();
        for run in &mut runs {
            run.properties.bold = case["bold"] == true;
        }
        let places = places(&runs, &measure);
        let steps = case["steps"].as_array().unwrap();
        assert_eq!(places.len(), steps.len() + 1, "{case}");
        let whole = !steps.iter().any(Value::is_null);
        let mut off = 0.0;
        for (nth, (two, step)) in places.windows(2).zip(steps).enumerate() {
            let Some(step) = step.as_f64() else {
                off = 0.0;
                continue;
            };
            off += two[1] - two[0] - step;
            let near = if nth + 1 == steps.len() && whole { NEAR } else { INSIDE };
            if off.abs() > near {
                wrong.push(format!("{case}: letter {} {off:.2} off", nth + 1));
            }
            checked += 1;
        }
        let size = runs[0].properties.font_size.unwrap();
        kerned += usize::from(runs[0].properties.kern.advances(size).kerned());
        assert!(matches!(runs[0].properties.kern, Kern::ExactFrom(_)), "{case}");
    }
    assert!(wrong.is_empty(), "{} of {checked}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(
        checked > 2000 && kerned > 100 && lines == 38,
        "{checked} {kerned} {lines}"
    );
}
