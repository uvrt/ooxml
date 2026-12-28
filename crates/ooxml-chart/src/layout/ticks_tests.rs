//! A value axis' numbers, tick marks and gridlines against every chart measured in PowerPoint
//! (`powerpoint/observations/chart-ticks.json`, chart-ticks-2026-12-28) and Word
//! (`word/observations/chart-ticks-word.json`): ends stated and left automatic, whole steps
//! apart and not.

use super::point_look_tests::laid_sized;
use super::Laid;
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_drawingml::drawable::{Element, Fill, Outline, Transform};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const POWERPOINTS: &str = include_str!("../../../ooxml-oracle/powerpoint/observations/chart-ticks.json");
const WORDS: &str = include_str!("../../../ooxml-oracle/word/observations/chart-ticks-word.json");
pub(super) const EMU: f64 = 12_700.0;
/// A value axis' colours: its line and tick marks, major and minor gridlines; a scatter's x axis has the second.
pub(super) const COLOURS: [[&str; 3]; 2] = [["0000FF", "FF0000", "00AA00"], ["000080", "FF00FF", "00AAAA"]];
/// The charts' width, points.
const WIDE: f64 = 2_900_000.0 / EMU;
/// How far apart two lines may be, of the axis' length, and two numbers' middles, points.
const NEAR: f64 = 0.01;
pub(super) const NUMBER_NEAR: f64 = 3.0;
/// The cases drawn otherwise, and why.
const NOT_FOLLOWED: [(&str, &str); 6] = [
    (
        "noise-ends",
        "whole steps in decimals whose last is over by 3 units in the last place: PowerPoint leaves it out",
    ),
    ("noise-near-0", "as noise-ends"),
    (
        "percent-0.9-0.2",
        "an axis of shares does not take its stated ends and unit yet",
    ),
    ("percent-0.75-0.1", "as percent-0.9-0.2"),
    ("percent-1-0.3", "as percent-0.9-0.2"),
    (
        "min-over",
        "a minimum over all the data: PowerPoint's maximum was not explained",
    ),
];

pub(super) fn literal(kind: &str, values: &[String]) -> String {
    let points: String = (0..)
        .zip(values)
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    format!(r#"<c:{kind}><c:ptCount val="{}"/>{points}</c:{kind}>"#, values.len())
}

pub(super) fn line(colour: &str) -> String {
    format!(r#"<c:spPr><a:ln w="6350"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill></a:ln></c:spPr>"#)
}

/// What a case says of `key`, or the observation's default.
pub(super) fn said<'v>(case: &'v Value, default: &'v Value, key: &str) -> &'v Value {
    case.get(key).unwrap_or(&default[key])
}

pub(super) fn value_axis(ids: (u8, u8), side: &str, get: &dyn Fn(&str) -> Value, colours: [&str; 3]) -> String {
    let asked = |tag: &str, key: &str| {
        let value = get(key);
        value
            .as_f64()
            .map_or(String::new(), |_| format!(r#"<c:{tag} val="{value}"/>"#))
    };
    let way = if get("reversed") == true { "maxMin" } else { "minMax" };
    let code = if get("kind") == "percent" { "0%" } else { "General" };
    let [along, major, minor] = colours.map(line);
    let (own, other) = ids;
    format!(
        r#"<c:valAx><c:axId val="{own}"/><c:scaling><c:orientation val="{way}"/>{}{}</c:scaling><c:delete val="0"/><c:axPos val="{side}"/><c:majorGridlines>{major}</c:majorGridlines><c:minorGridlines>{minor}</c:minorGridlines><c:numFmt formatCode="{code}" sourceLinked="0"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/>{along}<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="800"><a:latin typeface="Arial"/></a:defRPr></a:pPr></a:p></c:txPr><c:crossAx val="{other}"/><c:crosses val="min"/>{}{}</c:valAx>"#,
        asked("max", "max"),
        asked("min", "min"),
        asked("majorUnit", "unit"),
        asked("minorUnit", "minor"),
    )
}

/// The chart part of a case, as `chart_ticks_probe.py` makes it.
fn part(get: &dyn Fn(&str) -> Value) -> String {
    let kind = get("kind");
    let kind = kind.as_str().unwrap_or_default();
    let values: Vec<String> = get("values")
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::to_string)
        .collect();
    let numbers = literal("numLit", &values);
    let names: Vec<String> = ('A'..='Z').take(values.len()).map(String::from).collect();
    let data = if kind == "scatter" {
        format!("<c:xVal>{numbers}</c:xVal><c:yVal>{numbers}</c:yVal>")
    } else {
        format!("<c:cat>{}</c:cat><c:val>{numbers}</c:val>", literal("strLit", &names))
    };
    let series: String = (0..=u8::from(kind == "percent"))
        .map(|i| format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/>{data}</c:ser>"#))
        .collect();
    let (tag, before) = match kind {
        "line" => ("line", r#"<c:grouping val="standard"/>"#),
        "scatter" => ("scatter", r#"<c:scatterStyle val="lineMarker"/>"#),
        "radar" => ("radar", r#"<c:radarStyle val="standard"/>"#),
        "bar" => ("bar", r#"<c:barDir val="bar"/><c:grouping val="clustered"/>"#),
        "percent" => ("bar", r#"<c:barDir val="col"/><c:grouping val="percentStacked"/>"#),
        _ => ("bar", r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#),
    };
    let (names_at, values_at) = if kind == "bar" { ("l", "b") } else { ("b", "l") };
    let across = if kind == "scatter" {
        value_axis((1, 2), "b", get, COLOURS[1])
    } else {
        format!(
            r#"<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{names_at}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="none"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:crossAx val="2"/><c:crosses val="min"/></c:catAx>"#
        )
    };
    let along = value_axis((2, 1), values_at, get, COLOURS[0]);
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:{tag}Chart>{before}<c:varyColors val="0"/>{series}<c:axId val="1"/><c:axId val="2"/></c:{tag}Chart>{across}{along}</c:plotArea></c:chart></c:chartSpace>"#
    )
}

/// A box: left, top, width, height, points.
pub(super) type Box4 = [f64; 4];

pub(super) fn box_of(t: &Transform) -> Box4 {
    [t.offset_x, t.offset_y, t.extent_width, t.extent_height].map(|v| v / EMU)
}

/// The lines of `colour`, straight or closed.
pub(super) fn lines(laid: &Laid, colour: &str) -> Vec<Box4> {
    let of = |outline: Option<&Outline>| match outline.and_then(|o| o.fill.as_ref()) {
        Some(Fill::Solid(c)) => c.hex.trim_start_matches('#').eq_ignore_ascii_case(colour),
        _ => false,
    };
    laid.elements
        .iter()
        .filter_map(|element| match element {
            Element::Connector(c) if of(c.outline.as_ref()) => Some(box_of(&c.transform)),
            Element::Shape(s) if of(s.outline.as_ref()) => Some(box_of(&s.transform)),
            _ => None,
        })
        .collect()
}

/// An axis as the probe reads it: its numbers, and its major and minor gridlines and tick marks,
/// each as a share of the way from the minimum to the maximum.
#[derive(Debug, Default)]
pub(super) struct Read {
    pub(super) numbers: Vec<(String, f64)>,
    lines: [Vec<f64>; 3],
    /// Its length, points.
    length: f64,
    /// Where the other axis crosses if nothing says otherwise: no gridline of ours is drawn there.
    crossing: f64,
}

pub(super) fn read(laid: &Laid, colours: [&str; 3], lying: bool, reversed: bool, radar: bool) -> Read {
    let own = lines(laid, colours[0]);
    let (length, start) = if lying { (2, 0) } else { (3, 1) };
    let longest = own.iter().map(|b| b[length]).fold(0.0, f64::max);
    // of a radar's spokes, the one that stands up
    let Some(whole) = own
        .iter()
        .filter(|b| b[length] > longest - 0.3)
        .min_by(|a, b| a[1].total_cmp(&b[1]))
    else {
        return Read::default();
    };
    let share = |at: f64| {
        let part = (at - whole[start]) / whole[length];
        if lying == reversed {
            1.0 - part
        } else {
            part
        }
    };
    let places = |boxes: &[Box4]| {
        let middle = |b: &Box4| b[start] + if radar { 0.0 } else { b[length] / 2.0 };
        let mut found: Vec<f64> = boxes.iter().map(|b| share(middle(b))).collect();
        found.sort_by(f64::total_cmp);
        found
    };
    let mut numbers = Vec::new();
    for element in &laid.elements {
        let Element::Shape(shape) = element else { continue };
        let runs = shape.text.iter().flat_map(|t| &t.paragraphs).flat_map(|p| &p.runs);
        let text: String = runs.map(|r| r.text.as_str()).collect();
        let b = box_of(&shape.transform);
        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        // (a second axis' numbers are right of it)
        let beside = if whole[0] > WIDE / 2.0 && !radar {
            x > whole[0]
        } else {
            x < whole[0]
        };
        let along = if lying { y > whole[1] + 3.0 } else { beside };
        if !text.is_empty() && along {
            numbers.push((text, share(if lying { x } else { y })));
        }
    }
    numbers.sort_by(|a, b| a.1.total_cmp(&b.1));
    // (a second axis' is its own; its gridline at the crossing is drawn)
    let ends = laid.data.value_axis.as_ref().unwrap_or_else(|| panic!("no scale"));
    let marks: Vec<Box4> = own.iter().filter(|b| b[length] < 0.3).copied().collect();
    let marks = if radar { Vec::new() } else { places(&marks) };
    Read {
        numbers,
        lines: [
            places(&lines(laid, colours[1])),
            places(&lines(laid, colours[2])),
            marks,
        ],
        length: whole[length],
        crossing: (0f64.clamp(ends.minimum, ends.maximum) - ends.minimum) / (ends.maximum - ends.minimum),
    }
}

/// What of an axis is not as Office's, its numbers' middles at most `near` points off. `whole`: every gridline
/// counts but one where the other axis crosses by itself; else none at that place or at an end.
pub(super) fn against(ours: &Read, theirs: &Value, radar: bool, near: f64, whole: bool) -> Option<String> {
    let numbers: Vec<(String, f64)> =
        serde_json::from_value(theirs["numbers"].clone()).unwrap_or_else(|e| panic!("{e}"));
    let same = ours.numbers.len() == numbers.len()
        && ours
            .numbers
            .iter()
            .zip(&numbers)
            .all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() * ours.length < near);
    if !same {
        return Some(format!("numbers {:?}, not {numbers:?}", ours.numbers));
    }
    for (kind, places) in ["majors", "minors", "marks"].iter().zip(&ours.lines) {
        let mut wanted: Vec<f64> = serde_json::from_value(theirs[kind].clone()).unwrap_or_else(|e| panic!("{e}"));
        let mut places = places.clone();
        if *kind != "marks" {
            wanted.retain(|at| (at - ours.crossing).abs() > 0.003);
            if !whole {
                let own: Vec<f64> = serde_json::from_value(theirs["majors"].clone()).unwrap_or_else(|e| panic!("{e}"));
                let minors = *kind == "minors";
                // (Office draws a minor line over a major one where they are not the same double)
                let counts = |at: &f64| {
                    let aside = [0.0, 1.0, ours.crossing].iter().all(|end| (at - end).abs() > 0.003);
                    aside && !(minors && own.iter().any(|major| (at - major).abs() < 0.003))
                };
                wanted.retain(counts);
                places.retain(counts);
            }
        }
        if radar && *kind == "minors" {
            continue; // a radar's minor rings are not drawn yet
        }
        let near = |(a, b): (&f64, &f64)| (a - b).abs() < NEAR;
        if places.len() != wanted.len() || !places.iter().zip(&wanted).all(near) {
            return Some(format!("{kind} {places:.3?}, not {wanted:?}"));
        }
    }
    None
}

/// The observation's cases drawn otherwise, with what is, and how many cases it has.
fn unlike(observed: &str, rules: &ChartRules) -> (BTreeMap<String, String>, usize) {
    let observed: Value = serde_json::from_str(observed).unwrap_or_else(|e| panic!("{e}"));
    let cases = observed["cases"].as_object().unwrap_or_else(|| panic!("no cases"));
    let mut out = BTreeMap::new();
    for (name, case) in cases {
        let get = |key: &str| said(&case["spec"], &observed["spec"], key).clone();
        let high = get("h").as_f64().unwrap_or(2_350_000.0 / EMU);
        let laid = laid_sized(&part(&get), rules, (2_900_000.0 / EMU, high));
        let (radar, reversed) = (get("kind") == "radar", get("reversed") == true);
        for ((theirs, colours), across) in case["axes"]
            .as_array()
            .into_iter()
            .flatten()
            .zip(COLOURS)
            .zip([false, true])
        {
            let ours = read(&laid, colours, across || get("kind") == "bar", reversed, radar);
            if let Some(wrong) = against(&ours, theirs, radar, NUMBER_NEAR, true) {
                out.insert(name.clone(), wrong);
            }
        }
    }
    (out, cases.len())
}

#[test]
fn every_measured_axis_has_its_numbers_and_lines_where_office_drew_them() {
    for (observed, rules, least) in [(POWERPOINTS, &POWERPOINT, 135), (WORDS, &WORD, 30)] {
        let (unlike, count) = unlike(observed, rules);
        assert!(count >= least, "{count} cases");
        let known: BTreeSet<&str> = NOT_FOLLOWED.iter().map(|(name, _)| *name).collect();
        let wrong: Vec<_> = unlike.iter().filter(|(n, _)| !known.contains(n.as_str())).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        if least == 135 {
            let followed: Vec<_> = known.iter().filter(|n| !unlike.contains_key(**n)).collect();
            assert!(followed.is_empty(), "followed now: {followed:?}");
        }
    }
}
