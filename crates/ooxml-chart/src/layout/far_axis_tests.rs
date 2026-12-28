//! When an automatic value axis leaves zero, where it then starts and ends, and where bars and
//! areas stand on it, against every chart measured in PowerPoint
//! (`powerpoint/observations/chart-far-axis.json`, chart-far-axis-2026-12-28) and Word
//! (`word/observations/chart-far-axis-word.json`).

use super::point_look_tests::laid_sized;
use super::ticks_tests::{against, box_of, line, lines, literal, read, said, value_axis, COLOURS, EMU, NUMBER_NEAR};
use super::Laid;
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_drawingml::drawable::{Element, Fill};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const POWERPOINTS: &str = include_str!("../../../ooxml-oracle/powerpoint/observations/chart-far-axis.json");
const WORDS: &str = include_str!("../../../ooxml-oracle/word/observations/chart-far-axis-word.json");
const SHAPE: &str = r#"<c:spPr><a:solidFill><a:srgbClr val="DDDDDD"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr>"#;
/// The cases drawn otherwise, and why.
const NOT_FOLLOWED: [(&str, &str); 7] = [
    (
        "blank-scatter-zero",
        "a scatter's point without an x is 0 along the bottom, ours is not there",
    ),
    ("blank-scatter-unsaid", "as blank-scatter-zero"),
    (
        "kept-34",
        "an area stands on the names' axis where that crosses at the minimum, ours on zero",
    ),
    ("kept-56", "as kept-34"),
    (
        "kept-55",
        "wide numbers along the bottom: PowerPoint doubles the unit and keeps the ends of the first one",
    ),
    (
        "kind-bubble",
        "a bubble's room along the bottom is taken from the plot's height, not its width",
    ),
    (
        "radar-equal",
        "PowerPoint has room for 8 steps on a radar this high, ours for 9",
    ),
];

/// A plot's element and grouping (`chart_far_axis_probe.py`'s `KINDS`).
fn element(kind: &str) -> (String, &str) {
    let tag = match kind {
        "col" | "bar" | "colStacked" | "barStacked" => "bar",
        "col3D" | "bar3D" => "bar3D",
        "radarFilled" => "radar",
        _ => kind.trim_end_matches("Stacked"),
    };
    let grouping = match kind {
        "scatter" | "bubble" | "stock" | "surface3D" | "radar" | "radarFilled" => "",
        _ if kind.ends_with("Stacked") => "stacked",
        _ if tag.starts_with("bar") => "clustered",
        _ => "standard",
    };
    (tag.to_owned(), grouping)
}

fn lying(kind: &str) -> bool {
    kind.starts_with("bar")
}

fn of_two_values(kind: &str) -> bool {
    matches!(kind, "scatter" | "bubble")
}

/// The values of a series, a missing one left out.
fn numbers(values: &Value) -> String {
    let values: Vec<String> = values.as_array().into_iter().flatten().map(Value::to_string).collect();
    let mut all = literal("numLit", &values);
    for index in 0..values.len() {
        all = all.replace(&format!(r#"<c:pt idx="{index}"><c:v>null</c:v></c:pt>"#), "");
    }
    all
}

/// The plot of `every` series as `kind`.
fn plot(kind: &str, every: &[Value], error: &Value, ids: &str, first: usize) -> String {
    let (tag, grouping) = element(kind);
    let filled = tag.starts_with("bar") || tag.starts_with("area") || kind == "bubble" || kind == "radarFilled";
    let look = if filled { SHAPE.to_owned() } else { line("DDDDDD") };
    let mut body = String::new();
    for (index, values) in (first..).zip(every) {
        let count = values.as_array().map_or(0, Vec::len);
        let names: Vec<String> = ('A'..='Z').take(count).map(String::from).collect();
        let value = numbers(values);
        let mut data = format!("<c:cat>{}</c:cat><c:val>{value}</c:val>", literal("strLit", &names));
        if of_two_values(kind) {
            data = format!("<c:xVal>{value}</c:xVal><c:yVal>{value}</c:yVal>");
        }
        if kind == "bubble" {
            data += &format!(
                "<c:bubbleSize>{}</c:bubbleSize>",
                literal("numLit", &vec!["1".into(); count])
            );
        }
        let ways: &[&str] = if of_two_values(kind) { &["x", "y"] } else { &["y"] };
        let errors: String = ways
            .iter()
            .filter(|_| !error.is_null())
            .map(|way| format!(r#"<c:errBars><c:errDir val="{way}"/><c:errBarType val="both"/><c:errValType val="fixedVal"/><c:noEndCap val="1"/><c:val val="{error}"/></c:errBars>"#))
            .collect();
        let straight = if matches!(tag.as_str(), "line" | "line3D" | "scatter" | "stock") {
            r#"<c:smooth val="0"/>"#
        } else {
            ""
        };
        body +=
            &format!(r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/>{look}{errors}{data}{straight}</c:ser>"#);
    }
    let mut before = String::new();
    if tag.starts_with("bar") {
        before += &format!(r#"<c:barDir val="{}"/>"#, if lying(kind) { "bar" } else { "col" });
    }
    if !grouping.is_empty() {
        before += &format!(r#"<c:grouping val="{grouping}"/>"#);
    }
    before += match kind {
        "scatter" => r#"<c:scatterStyle val="lineMarker"/>"#,
        "radar" => r#"<c:radarStyle val="standard"/>"#,
        "radarFilled" => r#"<c:radarStyle val="filled"/>"#,
        _ => "",
    };
    let after = match (tag.as_str(), grouping) {
        ("bar", "stacked") => r#"<c:overlap val="100"/>"#,
        ("stock", _) => "<c:hiLowLines/>",
        _ => "",
    };
    format!(r#"<c:{tag}Chart>{before}<c:varyColors val="0"/>{body}{after}{ids}</c:{tag}Chart>"#)
}

fn names_axis(own: u8, other: u8, side: &str, crosses: &str) -> String {
    let shown = u8::from(own == 3);
    format!(
        r#"<c:catAx><c:axId val="{own}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{shown}"/><c:axPos val="{side}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="none"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr><c:crossAx val="{other}"/><c:crosses val="{crosses}"/></c:catAx>"#
    )
}

/// The chart part of a case, as `chart_far_axis_probe.py` makes it.
fn part(get: &dyn Fn(&str) -> Value) -> String {
    let kind = get("kind");
    let kind = kind.as_str().unwrap_or_default();
    let every = get("series").as_array().cloned().unwrap_or_default();
    let crosses = get("crosses");
    let crosses = crosses.as_str().unwrap_or("min");
    let (names_at, values_at) = if lying(kind) { ("l", "b") } else { ("b", "l") };
    let axis = |ids, side, colours| {
        value_axis(ids, side, get, colours)
            .replace(
                r#"<c:delete val="0"/>"#,
                &format!(r#"<c:delete val="{}"/>"#, get("delete")),
            )
            .replace(r#"sz="800""#, &format!(r#"sz="{}""#, get("sz")))
    };
    let min = r#"<c:crosses val="min"/>"#;
    let across = if of_two_values(kind) {
        axis((1, 2), "b", COLOURS[1]).replace(min, &format!(r#"<c:crosses val="{crosses}"/>"#))
    } else {
        names_axis(1, 2, names_at, crosses)
    };
    let mut axes = across + &axis((2, 1), values_at, COLOURS[0]);
    let first = r#"<c:axId val="1"/><c:axId val="2"/>"#;
    let mut plots = plot(kind, &every, &get("error"), first, 0);
    if let Value::Array(_) = get("second") {
        let apart = get("apart") == true;
        let ids = if apart {
            r#"<c:axId val="3"/><c:axId val="4"/>"#
        } else {
            first
        };
        plots += &plot("line", &[get("second")], &Value::Null, ids, every.len());
        if apart {
            axes += &axis((4, 3), "r", COLOURS[1])
                .replace(r#"<c:tickLblPos val="low"/>"#, r#"<c:tickLblPos val="nextTo"/>"#)
                .replace(min, r#"<c:crosses val="max"/>"#);
            axes += &names_axis(3, 4, "b", "min");
        }
    }
    let view = if kind.ends_with("3D") {
        r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D>"#
    } else {
        ""
    };
    let blanks = get("blanks")
        .as_str()
        .map_or(String::new(), |b| format!(r#"<c:dispBlanksAs val="{b}"/>"#));
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:autoTitleDeleted val="1"/>{view}<c:plotArea><c:layout/>{plots}{axes}</c:plotArea>{blanks}</c:chart></c:chartSpace>"#
    )
}

/// The ends of the grey bars and areas, points along the axis, each from the lower.
fn grey(laid: &Laid, lying: bool) -> Vec<[f64; 2]> {
    let mut found: Vec<[f64; 2]> = laid
        .elements
        .iter()
        .filter_map(|element| {
            let Element::Shape(shape) = element else { return None };
            let Some(Fill::Solid(colour)) = &shape.fill else {
                return None;
            };
            let b = box_of(&shape.transform);
            let (start, length) = if lying { (b[0], b[2]) } else { (b[1], b[3]) };
            colour
                .hex
                .eq_ignore_ascii_case("#DDDDDD")
                .then_some([start, start + length])
        })
        .collect();
    found.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    found
}

/// How the bars of a case stand otherwise than Office's, which are cut at the plot.
fn bars_against(laid: &Laid, theirs: &Value, lying: bool, reversed: bool) -> Option<String> {
    let wanted = theirs["bars"].as_array()?;
    let own = lines(laid, COLOURS[0][0]);
    let (at, size) = if lying { (0, 2) } else { (1, 3) };
    let whole = own.iter().max_by(|a, b| a[size].total_cmp(&b[size]))?;
    let share = |v: f64| {
        let part = ((v - whole[at]) / whole[size]).clamp(0.0, 1.0);
        if lying == reversed {
            1.0 - part
        } else {
            part
        }
    };
    let order = |mut ends: Vec<[f64; 2]>| {
        ends.iter_mut().for_each(|e| e.sort_by(f64::total_cmp));
        ends.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        ends
    };
    let ours = order(grey(laid, lying).into_iter().map(|e| e.map(share)).collect());
    let end = |v: &Value| v.as_f64().unwrap_or(f64::NAN).clamp(0.0, 1.0);
    let wanted = order(wanted.iter().map(|b| [end(&b[0]), end(&b[1])]).collect());
    let near = |(a, b): (&[f64; 2], &[f64; 2])| (a[0] - b[0]).abs() < 0.012 && (a[1] - b[1]).abs() < 0.012;
    let same = ours.len() == wanted.len()
        && ours.iter().all(|a| wanted.iter().any(|b| near((a, b))))
        && wanted.iter().all(|b| ours.iter().any(|a| near((a, b))));
    (!same).then(|| format!("bars {ours:.3?}, not {wanted:.3?}"))
}

/// What a case draws otherwise than Office.
fn wrong(case: &Value, get: &dyn Fn(&str) -> Value, rules: &ChartRules) -> Option<String> {
    let kind = get("kind");
    let kind = kind.as_str().unwrap_or_default();
    let high = get("h").as_f64().unwrap_or(2_350_000.0 / EMU);
    let laid = laid_sized(&part(get), rules, (2_900_000.0 / EMU, high));
    let theirs = case["axes"].as_array().cloned().unwrap_or_default();
    if get("delete") == 1 {
        let (ours, theirs) = (
            lines(&laid, COLOURS[0][1]).len(),
            theirs[0]["majors"].as_array().map_or(0, Vec::len),
        );
        // (none of ours is drawn at the crossing)
        return (ours + 1 != theirs).then(|| format!("{ours} gridlines, not {theirs}"));
    }
    if kind.ends_with("3D") {
        let ends = laid.data.value_axis.as_ref()?;
        let shown = |i: usize| theirs[0]["numbers"][i][0].as_str().and_then(|t| t.parse::<f64>().ok());
        let count = theirs[0]["numbers"].as_array().map_or(0, Vec::len);
        let same = shown(0) == Some(ends.minimum) && shown(count - 1) == Some(ends.maximum);
        return (!same).then(|| {
            format!(
                "{} to {}, not {:?} to {:?}",
                ends.minimum,
                ends.maximum,
                shown(0),
                shown(count - 1)
            )
        });
    }
    let (radar, reversed) = (kind.starts_with("radar"), get("reversed") == true);
    let second = get("apart") == true;
    for ((axis, colours), further) in theirs.iter().zip(COLOURS).zip([false, true]) {
        let along = lying(kind) || (further && !second);
        let ours = read(&laid, colours, along, reversed, radar);
        // (a number is placed by its line, read by its ink)
        let near = NUMBER_NEAR.max(get("sz").as_f64().unwrap_or(800.0) / 400.0);
        if let Some(wrong) = against(&ours, axis, radar, near, false) {
            return Some(format!("axis {}: {wrong}", u8::from(further)));
        }
    }
    if of_two_values(kind) || radar {
        return None;
    }
    bars_against(&laid, &theirs[0], lying(kind), reversed)
}

#[test]
fn every_measured_axis_leaves_zero_and_ends_where_office_has_it() {
    for (observed, rules, least) in [(POWERPOINTS, &POWERPOINT, 300), (WORDS, &WORD, 40)] {
        let observed: Value = serde_json::from_str(observed).unwrap_or_else(|e| panic!("{e}"));
        let cases = observed["cases"].as_object().unwrap_or_else(|| panic!("no cases"));
        assert!(cases.len() >= least, "{} cases", cases.len());
        let mut unlike = BTreeMap::new();
        for (name, case) in cases {
            let get = |key: &str| said(&case["spec"], &observed["spec"], key).clone();
            if let Some(wrong) = wrong(case, &get, rules) {
                unlike.insert(name.as_str(), wrong);
            }
        }
        let known: BTreeSet<&str> = NOT_FOLLOWED.iter().map(|(name, _)| *name).collect();
        let wrong: Vec<_> = unlike.iter().filter(|(name, _)| !known.contains(*name)).collect();
        assert!(wrong.is_empty(), "{} of {}: {wrong:#?}", wrong.len(), cases.len());
        if least == 300 {
            let followed: Vec<_> = known.iter().filter(|n| !unlike.contains_key(**n)).collect();
            assert!(followed.is_empty(), "followed now: {followed:?}");
        }
    }
}
