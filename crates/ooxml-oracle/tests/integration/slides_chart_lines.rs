//! How wide a chart's lines are drawn against PowerPoint for Windows
//! (`powerpoint/observations/windows/chart-lines.json`, decision chart-line-widths-2026-12-30): those that
//! state no width under every theme and chart style measured, and those of next to none.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_svg::deck_svgs;
use ooxml_slides::Deck;
use serde_json::{Map, Value};
use std::sync::Arc;

const DRAWN: &[u8] = include_bytes!("../../powerpoint/observations/windows/chart-lines.pptx");
/// The charts of the deck: the kind, its part and its slide.
const CHARTS: [(&str, u32); 7] = [
    ("combo", 10),
    ("scatter", 11),
    ("radar", 12),
    ("lines", 13),
    ("area", 14),
    ("pie", 15),
    ("stock", 20),
];
/// What ours does not draw: a line chart's up and down bars and its drop lines.
const NOT_DRAWN: [(&str, &str); 2] = [("lines", "804000"), ("lines", "00A0A0")];
/// An SVG's widths are pixels of three decimals, a PDF's points of three.
const NEAR: f64 = 0.002;

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/windows/chart-lines.json")).unwrap()
}

fn text(package: &Package, part: &str) -> String {
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

/// The deck with `change` made to each chart, under a theme whose lines are `lines` EMU wide.
fn deck(lines: &Value, change: impl Fn(String) -> String) -> Deck {
    let mut package = Package::open(Arc::from(DRAWN), &Limits::default()).unwrap();
    let theme = text(&package, "ppt/theme/theme1.xml");
    let (before, rest) = theme.split_once("<a:lnStyleLst>").unwrap();
    let (styles, after) = rest.split_once("</a:lnStyleLst>").unwrap();
    let mut styles = styles.to_owned();
    for (old, new) in ["7000", "20000", "31000"].iter().zip(lines.as_array().unwrap()) {
        let new = match new {
            Value::Null => String::new(),
            Value::String(text) => format!(r#" w="{text}""#),
            number => format!(r#" w="{number}""#),
        };
        styles = styles.replacen(&format!(r#" w="{old}""#), &new, 1);
    }
    let theme = format!("{before}<a:lnStyleLst>{styles}</a:lnStyleLst>{after}");
    package = package.with_bytes("ppt/theme/theme1.xml", Arc::from(theme.into_bytes()));
    for (_, number) in CHARTS {
        let part = format!("ppt/charts/chart{number}.xml");
        let chart = change(text(&package, &part));
        package = package.with_bytes(&part, Arc::from(chart.into_bytes()));
    }
    Deck::read(package).unwrap()
}

/// `chart` with the style `style`, as the observation names it.
fn styled(chart: &str, style: &str) -> String {
    let (first, second) = style.split_once('/').unwrap_or((style, ""));
    let stated = match first.parse::<i64>() {
        Err(_) => return chart.to_owned(),
        Ok(number) if number < 100 => format!(r#"<c:style val="{number}"/>"#),
        Ok(number) => {
            let second = second.parse().unwrap_or(number - 100);
            format!(
                r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="c14" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"><c14:style val="{number}"/></mc:Choice><mc:Fallback><c:style val="{second}"/></mc:Fallback></mc:AlternateContent>"#
            )
        }
    };
    chart.replacen("<c:chart>", &format!("{stated}<c:chart>"), 1)
}

/// The stock chart with its second day closing under its opening: ours draws no bar for a day that ends as it
/// began, where Windows draws a flat down bar, whose outline the observation holds.
fn falling(chart: &str) -> String {
    let (before, last) = chart.rsplit_once("<c:v>4</c:v>").unwrap();
    format!("{before}<c:v>3.5</c:v>{last}")
}

/// The widths, points, of the lines of `colour` in each chart of the deck, by its kind.
fn widths(deck: &Deck) -> Vec<(&'static str, Vec<(String, f64)>)> {
    let svgs = deck_svgs(deck).unwrap();
    let charts = svgs
        .iter()
        .flat_map(|svg| svg.split(r#"<g role="img" aria-label="Chart "#).skip(1));
    let value = |tag: &str, name: &str| {
        let (_, rest) = tag.split_once(&format!(r#" {name}=""#))?;
        Some(rest.split('"').next()?.to_owned())
    };
    let lines = charts.map(|chart| {
        let tags = chart.split('<').filter_map(|tag| {
            let colour = value(tag, "stroke")?.trim_start_matches('#').to_uppercase();
            Some((colour, value(tag, "stroke-width")?.parse::<f64>().ok()? * 0.75))
        });
        tags.collect()
    });
    CHARTS.iter().map(|(kind, _)| *kind).zip(lines).collect()
}

/// What `drawn` (kind, colour, points) says beside ours: every line that differs, and how many were held.
fn differ(ours: &[(&str, Vec<(String, f64)>)], drawn: &Map<String, Value>, case: &str) -> (Vec<String>, usize) {
    let (mut wrong, mut held) = (Vec::new(), 0);
    for (kind, lines) in ours {
        for (colour, points) in drawn.get(*kind).and_then(Value::as_object).into_iter().flatten() {
            // no line in the PDF: a marker of a style with effects, not measured
            let Some(points) = points.as_f64() else { continue };
            // the first series, its colour the first accent, beside its own markers' 1 x
            let accent = if colour == "automatic" {
                "156082"
            } else {
                colour.as_str()
            };
            let found: Vec<f64> = lines.iter().filter(|(c, _)| c == accent).map(|(_, w)| *w).collect();
            if NOT_DRAWN.contains(&(*kind, colour.as_str())) {
                assert!(found.is_empty(), "{kind} {colour} is drawn now: hold it");
                continue;
            }
            held += 1;
            if found.is_empty() || found.iter().any(|w| (w - points).abs() > NEAR) {
                wrong.push(format!("{case} {kind} {colour}: {found:?} for {points}"));
            }
        }
    }
    (wrong, held)
}

#[test]
fn a_line_without_a_width_takes_the_theme_s_first_line_by_the_chart_s_style() {
    let observed = observed();
    let (mut wrong, mut held) = (Vec::new(), 0);
    for theme in observed["themes"].as_array().unwrap() {
        let lines = &theme["theme_lines"];
        for group in theme["by_style"].as_array().unwrap() {
            for style in group["styles"].as_array().unwrap() {
                let style = style.as_str().unwrap();
                let ours = widths(&deck(lines, |chart| styled(&chart, style)));
                let (more, count) = differ(&ours, group["drawn"].as_object().unwrap(), &format!("{lines} {style}"));
                wrong.extend(more);
                held += count;
            }
        }
    }
    let first = &observed["themes"][0]["theme_lines"];
    for (style, drawn) in observed["stock"].as_object().unwrap() {
        let ours = widths(&deck(first, |chart| {
            let stock = chart.contains("<c:stockChart>");
            styled(&if stock { falling(&chart) } else { chart }, style)
        }));
        let drawn = Map::from_iter([("stock".to_owned(), drawn.clone())]);
        let (more, count) = differ(&ours, &drawn, style);
        wrong.extend(more);
        held += count;
    }
    assert!(wrong.is_empty(), "{} of {held}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(held > 2_000, "{held}");
}

#[test]
fn a_width_of_next_to_nothing_is_a_hairline() {
    let observed = observed();
    let first = &observed["themes"][0]["theme_lines"];
    for (width, points) in observed["stated"].as_object().unwrap() {
        // every line with a colour and no width of its own, the plot area's too
        let ours = widths(&deck(first, |chart| {
            chart.replace("<a:ln><a:solidFill>", &format!(r#"<a:ln w="{width}"><a:solidFill>"#))
        }));
        let mut held = 0;
        for (kind, lines) in &ours {
            for colour in [
                "C00000", "008000", "00A0A0", "C000C0", "FF0000", "800080", "FF8000", "A0A000",
            ] {
                for (_, found) in lines.iter().filter(|(c, _)| c == colour) {
                    held += 1;
                    assert!(
                        (found - points.as_f64().unwrap()).abs() < 0.006,
                        "{width} {kind} {colour}: {found}"
                    );
                }
            }
        }
        assert!(held > 60, "{held}");
    }
}

#[test]
fn a_width_without_a_colour_is_kept() {
    let ours = widths(&deck(&observed()["themes"][0]["theme_lines"], |chart| chart));
    let combo = &ours[0];
    // the sixth accent, whose a:ln states 41275 EMU alone
    assert!(
        combo.1.iter().any(|(c, w)| c == "4EA72E" && (w - 3.25).abs() < NEAR),
        "{combo:?}"
    );
}

/// A width no theme may state is the nearest it may, and what is no number is no width: ours, not measured.
#[test]
fn a_theme_line_out_of_bounds_is_the_nearest_in_them() {
    let drawn = |first: Value, style: &str| {
        let lines = serde_json::json!([first, 20000, 31000]);
        widths(&deck(&lines, |chart| styled(&chart, style)))
    };
    for style in ["none", "26"] {
        for (stated, as_if) in [
            ("-12700", Value::from(0)),
            ("20116801", Value::from(20_116_800)),
            ("1e300", Value::from(20_116_800)),
            ("1e308", Value::from(20_116_800)),
            ("NaN", Value::Null),
            ("inf", Value::Null),
        ] {
            assert_eq!(drawn(stated.into(), style), drawn(as_if, style), "{stated} {style}");
        }
    }
}
