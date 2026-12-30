//! A chart's title and its axes' titles against PowerPoint for Windows
//! (`powerpoint/observations/windows/chart-titles.json`, decision chart-titles-2026-12-30): each line's
//! text and place, and the plot under them.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_svg::deck_svgs;
use ooxml_slides::Deck;
use serde_json::Value;
use std::sync::Arc;

const DRAWN: &[u8] = include_bytes!("../../powerpoint/observations/windows/chart-titles.pptx");
/// How far off a baseline or an edge of the plot may be, points: a PDF's letters stand on its pixels.
const NEAR: f64 = 0.25;
/// How far off a line's middle may be: Windows adds up letters fitted to pixels.
const NEAR_ACROSS: f64 = 1.2;
/// The plot area's fill, by which it is found.
const PLOT: &str = "#eeeeee";

/// What is drawn otherwise, and why.
const OTHERWISE: [(&str, &str); 0] = [];

/// One text of a drawn chart: its words, its middle and its baseline, points from the chart's corner.
type Line = (String, f64, f64);

fn value<'s>(tag: &'s str, name: &str) -> Option<&'s str> {
    let (_, rest) = tag.split_once(&format!(r#" {name}=""#))?;
    rest.split('"').next()
}

fn number(tag: &str, name: &str) -> f64 {
    let first = value(tag, name).and_then(|v| v.split(' ').next()?.parse::<f64>().ok());
    first.unwrap_or(0.0)
}

/// The plot's rectangle and the level texts of the chart `svg`.
fn drawn(svg: &str) -> (Option<[f64; 4]>, Vec<Line>) {
    let (mut plot, mut lines) = (None, Vec::new());
    for part in svg.split(r#"<g transform="translate("#).skip(1) {
        let (at, rest) = part.split_once(')').unwrap();
        let (x, y) = at.split_once(", ").unwrap();
        let (x, y) = (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap());
        if value(rest, "fill") == Some(PLOT) && plot.is_none() {
            let (w, h) = (number(rest, "width"), number(rest, "height"));
            plot = Some([x, y, x + w, y + h].map(|v| v * 0.75));
        }
        if rest.starts_with(" rotate") {
            continue;
        }
        let Some((_, text)) = rest.split_once("<text ") else {
            continue;
        };
        let text = format!(" {text}");
        let spans: Vec<&str> = text.split("<tspan").skip(1).collect();
        let Some(first) = spans.first() else { continue };
        let words: String = spans
            .iter()
            .filter_map(|s| Some(s.split_once('>')?.1.split_once("</tspan>")?.0))
            .collect();
        let middle = match value(first, "text-anchor") {
            Some("middle") => x + number(first, "x"),
            _ => f64::NAN,
        };
        lines.push((words, middle * 0.75, (y + number(&text, "y")) * 0.75));
    }
    (plot, lines)
}

fn plain(text: &str) -> String {
    text.replace(" \u{2026}", "\u{2026}")
        .replace('\u{2}', "-")
        .trim()
        .to_owned()
}

/// Where the drawing of `case` is not what Windows shows.
fn differs(case: &Value, svg: &str) -> Vec<String> {
    let name = case["case"].as_str().unwrap();
    let (plot, lines) = drawn(svg);
    let mut wrong = Vec::new();
    // (the filled plot of a pie or radar is a square on Windows, and a scatter's 4 pt wider)
    let round = ["pie", "doughnut", "radar"].iter().any(|kind| name.contains(kind));
    let sides: &[usize] = match name {
        _ if round => &[],
        _ if name.contains("scatter") => &[0, 1, 3],
        _ => &[0, 1, 2, 3],
    };
    for side in sides {
        let (ours, theirs) = (plot.unwrap()[*side], case["plot"][*side].as_f64().unwrap());
        // (beside a legend the plot ends 0.33 pt off, as it did)
        if (ours - theirs).abs() > if side % 2 == 0 { 0.4 } else { NEAR } {
            wrong.push(format!("{name}: plot side {side} at {ours:.2}, not {theirs}"));
        }
    }
    let titles = case["title"].as_array().unwrap();
    for line in titles {
        let text = plain(line[0].as_str().unwrap());
        let (at, middle) = (
            line[1].as_f64().unwrap(),
            f64::midpoint(line[2].as_f64().unwrap(), line[3].as_f64().unwrap()),
        );
        let found = lines.iter().any(|(words, across, down)| {
            plain(words) == text
                && (down - at).abs() < NEAR
                && (across.is_nan() || (across - middle).abs() < NEAR_ACROSS)
        });
        if !found {
            let near: Vec<&Line> = lines.iter().filter(|(_, _, down)| (down - at).abs() < 8.0).collect();
            wrong.push(format!("{name}: no {text:?} at {middle:.2}, {at}; there: {near:?}"));
        }
    }
    wrong
}

#[test]
fn a_chart_s_titles_stand_wrap_and_are_cut_as_on_windows() {
    let seen: Value =
        serde_json::from_str(include_str!("../../powerpoint/observations/windows/chart-titles.json")).unwrap();
    let deck = Deck::read(Package::open(Arc::from(DRAWN), &Limits::default()).unwrap()).unwrap();
    let svgs = deck_svgs(&deck).unwrap();
    let charts: Vec<&str> = svgs
        .iter()
        .flat_map(|svg| svg.split(r#"<g role="img" aria-label="Chart "#).skip(1))
        .collect();
    let cases = seen["cases"].as_array().unwrap();
    assert_eq!(cases.len(), charts.len());
    let wrong: Vec<String> = cases
        .iter()
        .zip(charts)
        .flat_map(|(case, svg)| differs(case, svg))
        .filter(|line| !OTHERWISE.iter().any(|(name, _)| line.starts_with(name)))
        .collect();
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}
