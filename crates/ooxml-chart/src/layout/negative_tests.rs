//! Negative values against every chart measured in PowerPoint (`powerpoint/observations/chart-negative.json`,
//! chart-negative-2026-12-28) and Word (`word/observations/chart-negative-word.json`): which bars are white,
//! and where the names and the values' labels stand.

use super::builder::Series;
use super::point_look_tests::{hex, laid_as, line as line_of};
use super::text::{font_box, text_width};
use super::ticks_tests::{line, literal, said, EMU};
use super::Laid;
use crate::rules::{ChartRules, FirstBaseline, POWERPOINT, WORD};
use ooxml_drawingml::drawable::{Colour, Element, Fill, GradientFill, GradientStop, Shape};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const POWERPOINTS: &str = include_str!("../../../ooxml-oracle/powerpoint/observations/chart-negative.json");
const WORDS: &str = include_str!("../../../ooxml-oracle/word/observations/chart-negative-word.json");
/// The charts' size, points.
const SIZE: (f64, f64) = (2_900_000.0 / EMU, 2_350_000.0 / EMU);
/// How far an edge of a bar may stand off, points.
const BAR_NEAR: f64 = 1.2;
/// How far a text may: a label's gap to its bar was fitted before, to larger texts than these charts'.
const NEAR: f64 = 2.2;
/// A side legend's band, which other observations fitted, is up to this much off beside texts this small.
const LEGEND_NEAR: f64 = 4.0;
const SERIES: [&str; 3] = ["4472C4", "ED7D31", "A5A5A5"];
/// The first accents of the test's charts, PowerPoint's and those of the Word document.
const ACCENTS: [[&str; 3]; 4] = [
    ["111111", "4472C4", "156082"],
    ["222222", "ED7D31", "E97132"],
    ["333333", "A5A5A5", "196B24"],
    ["444444", "FFC000", "0F9ED5"],
];
/// The cases drawn otherwise, by the start of their name, and why.
const NOT_FOLLOWED: [(&str, &str); 4] = [
    (
        "label-barStacked-inBase",
        "read as one text where two labels touch (-6v10v): the others stand where Office has them",
    ),
    (
        "turned-",
        "turned names: read by where they start, laid out by their middle",
    ),
    ("kept-50", "as label-barStacked-inBase (-18v-46v)"),
    (
        "lines-",
        "a label's parts are joined by a comma on one line, ours stand on lines of their own",
    ),
];

fn solid(colour: &str) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{colour}"/></a:solidFill>"#)
}

/// A series' `c:spPr` for a look of the probe's `LOOKS`; `None` for one this test's colours do not resolve.
fn look(name: &str, colour: &str) -> Option<String> {
    let (fill, red) = (solid(colour), format!(r#"<a:ln w="19050">{}</a:ln>"#, solid("DA291C")));
    let inner = match name {
        "bare" => fill,
        "no-line" => fill + "<a:ln><a:noFill/></a:ln>",
        "lined" => fill + &red,
        "auto" => return Some(String::new()),
        "no-fill" => format!("<a:noFill/>{red}"),
        _ => return None,
    };
    Some(format!("<c:spPr>{inner}</c:spPr>"))
}

fn flag(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(_) => "<c:invertIfNegative/>".to_owned(),
        value => format!(r#"<c:invertIfNegative val="{value}"/>"#),
    }
}

/// `c:crosses` or `c:crossesAt`.
fn crossing(value: &Value) -> String {
    match value.as_str() {
        Some(word) => format!(r#"<c:crosses val="{word}"/>"#),
        None => format!(r#"<c:crossesAt val="{value}"/>"#),
    }
}

fn labels(get: &dyn Fn(&str) -> Value) -> String {
    let place = get("label");
    let Some(place) = place.as_str() else {
        return String::new();
    };
    let place = if place.is_empty() {
        String::new()
    } else {
        format!(r#"<c:dLblPos val="{place}"/>"#)
    };
    let text = TEXT.replace("800", &get("size").to_string());
    format!(
        r#"<c:dLbls><c:numFmt formatCode="0&quot;v&quot;" sourceLinked="0"/><c:spPr><a:noFill/></c:spPr>{text}{place}<c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="{}"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#,
        get("category")
    )
}

const TEXT: &str = r#"<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="800"><a:latin typeface="Arial"/></a:defRPr></a:pPr></a:p></c:txPr>"#;

fn series(get: &dyn Fn(&str) -> Value, kind: &str, index: usize, values: &Value) -> Option<String> {
    let colour = SERIES[index];
    let all: Vec<String> = values.as_array()?.iter().map(Value::to_string).collect();
    let names = get("names");
    let names: Vec<String> = names
        .as_array()?
        .iter()
        .filter_map(|n| n.as_str())
        .take(all.len())
        .map(str::to_owned)
        .collect();
    let lined = kind == "line";
    let own = match kind {
        "line" => line(colour),
        "area" => look("bare", colour)?,
        _ => look(get("look").as_str()?, colour)? + &flag(&get("inv")),
    };
    let mut points = String::new();
    for (at, point) in get("points").as_object()? {
        let filled = if point[1].is_null() {
            String::new()
        } else {
            format!("<c:spPr>{}</c:spPr>", solid("7030A0"))
        };
        points += &format!(
            r#"<c:dPt><c:idx val="{at}"/>{}<c:bubble3D val="0"/>{filled}</c:dPt>"#,
            flag(&point[0])
        );
    }
    let end = match get("ext").as_str() {
        Some(ext) => {
            let colour = if ext == "solid" {
                format!("<c14:spPr>{}</c14:spPr>", solid("00B050"))
            } else {
                String::new()
            };
            format!(
                r#"<c:extLst><c:ext uri="{{6F2FDCE9-48DA-4B69-8628-5D25D57E5C99}}" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"><c14:invertSolidFillFmt>{colour}</c14:invertSolidFillFmt></c:ext></c:extLst>"#
            )
        }
        None => String::new(),
    };
    let marker = if lined {
        r#"<c:marker><c:symbol val="none"/></c:marker>"#
    } else {
        ""
    };
    let straight = if lined { r#"<c:smooth val="0"/>"# } else { "" };
    Some(format!(
        r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>S{index}</c:v></c:tx>{own}{marker}{points}{}<c:cat>{}</c:cat><c:val>{}</c:val>{straight}{end}</c:ser>"#,
        labels(get),
        literal("strLit", &names),
        literal("numLit", &all),
    ))
}

fn axis(tag: &str, ids: (u8, u8), side: &str, scaling: &str, position: &str, colour: &str, more: &str) -> String {
    format!(
        r#"<c:{tag}><c:axId val="{}"/><c:scaling>{scaling}</c:scaling><c:delete val="0"/><c:axPos val="{side}"/><c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/>{position}{}{TEXT}<c:crossAx val="{}"/>{more}</c:{tag}>"#,
        ids.0,
        line(colour),
        ids.1
    )
}

/// The chart part of a case, as `chart_negative_probe.py` makes it; `None` for one this test does not lay out.
fn part(get: &dyn Fn(&str) -> Value) -> Option<String> {
    let kind = get("kind");
    let kind = kind.as_str()?;
    if !matches!(kind, "col" | "bar" | "colStacked" | "barStacked" | "line" | "area") || !get("second").is_null() {
        return None;
    }
    let lying = kind.starts_with("bar");
    let stacked = kind.ends_with("Stacked");
    let mut body = String::new();
    for (index, values) in get("series").as_array()?.iter().enumerate() {
        body += &series(get, kind, index, values)?;
    }
    let (tag, before, after) = match kind {
        "line" | "area" => (kind, r#"<c:grouping val="standard"/>"#.to_owned(), String::new()),
        _ => (
            "bar",
            format!(
                r#"<c:barDir val="{}"/><c:grouping val="{}"/>"#,
                if lying { "bar" } else { "col" },
                if stacked { "stacked" } else { "clustered" }
            ),
            format!(
                r#"<c:gapWidth val="100"/>{}"#,
                if stacked { r#"<c:overlap val="100"/>"# } else { "" }
            ),
        ),
    };
    let asked = |tag: &str, key: &str| {
        let value = get(key);
        if value.is_null() {
            String::new()
        } else {
            format!(r#"<c:{tag} val="{value}"/>"#)
        }
    };
    let position = get("side")
        .as_str()
        .map_or(String::new(), |side| format!(r#"<c:tickLblPos val="{side}"/>"#));
    let way = if get("reversed") == true { "maxMin" } else { "minMax" };
    let (names_at, values_at) = if lying { ("l", "b") } else { ("b", "l") };
    let names = axis(
        "catAx",
        (1, 2),
        names_at,
        r#"<c:orientation val="minMax"/>"#,
        &position,
        "00AA00",
        &crossing(&get("crosses")),
    );
    let scaling = format!(
        r#"<c:orientation val="{way}"/>{}{}"#,
        asked("max", "max"),
        asked("min", "min")
    );
    let more = format!(
        r#"<c:crosses val="min"/><c:crossBetween val="between"/>{}"#,
        asked("majorUnit", "unit")
    );
    let values = axis(
        "valAx",
        (2, 1),
        values_at,
        &scaling,
        r#"<c:tickLblPos val="nextTo"/>"#,
        "0000FF",
        &more,
    );
    let legend = match &get("legend") {
        Value::Bool(false) => String::new(),
        at => {
            let at = at.as_str().unwrap_or("r");
            format!(r#"<c:legend><c:legendPos val="{at}"/><c:overlay val="0"/>{TEXT}</c:legend>"#)
        }
    };
    Some(format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:{tag}Chart>{before}<c:varyColors val="{}"/>{body}{after}<c:axId val="1"/><c:axId val="2"/></c:{tag}Chart>{names}{values}</c:plotArea>{legend}<c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#,
        get("vary")
    ))
}

fn shapes(laid: &Laid) -> impl Iterator<Item = &Shape> {
    laid.elements.iter().filter_map(|element| match element {
        Element::Shape(shape) => Some(&**shape),
        _ => None,
    })
}

/// Left, top, right, bottom, points.
fn edges(shape: &Shape) -> [f64; 4] {
    let t = &shape.transform;
    let (left, top) = (t.offset_x / EMU, t.offset_y / EMU);
    [left, top, left + t.extent_width / EMU, top + t.extent_height / EMU]
}

/// Each text with its middle and its baseline.
fn texts(laid: &Laid, rules: &ChartRules) -> Vec<(String, [f64; 2])> {
    let office = ooxml_fonts::testing::repo_office_tables();
    let found = shapes(laid)
        .filter(|shape| shape.transform.rotation == 0.0)
        .filter_map(|shape| {
            let paragraph = shape.text.as_ref()?.paragraphs.first()?;
            let run = paragraph.runs.first()?;
            let (size, family) = (run.properties.font_size?, run.properties.font_family.as_deref());
            let (box_, [left, top, right, _]) = (font_box(&office, family, size), edges(shape));
            let long = text_width(&office, &run.text, family, size, None);
            let middle = match paragraph.properties.alignment.as_deref().unwrap_or("l") {
                "r" => right - long / 2.0,
                "ctr" => (left + right) / 2.0,
                _ => left + long / 2.0,
            };
            let first = match rules.first_baseline {
                FirstBaseline::Descent => box_.ascent,
                FirstBaseline::Box => box_.first_baseline(),
            };
            Some((run.text.clone(), [middle, top + first]))
        });
    found.collect()
}

/// The painted boxes: each white one, and those of a colour as one, as a PDF paints them.
fn painted(all: impl Iterator<Item = (String, [f64; 4])>) -> Vec<(String, [f64; 4])> {
    let (mut found, mut one) = (Vec::new(), BTreeMap::<String, [f64; 4]>::new());
    for (colour, b) in all {
        if colour == "FFFFFF" {
            found.push((colour, b));
        } else {
            let whole = one.entry(colour).or_insert(b);
            *whole = [
                whole[0].min(b[0]),
                whole[1].min(b[1]),
                whole[2].max(b[2]),
                whole[3].max(b[3]),
            ];
        }
    }
    found.extend(one);
    found
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

/// The first of `wanted` that `ours` has not, or the other way about.
fn unlike<const N: usize>(ours: &[(String, [f64; N])], wanted: &[(String, [f64; N])], near: f64) -> Option<String> {
    let has = |all: &[(String, [f64; N])], one: &(String, [f64; N])| {
        all.iter()
            .any(|other| other.0 == one.0 && other.1.iter().zip(one.1).all(|(a, b)| (a - b).abs() < near))
    };
    if let Some(missing) = wanted.iter().find(|one| !has(ours, one)) {
        let drawn: Vec<_> = ours.iter().filter(|one| one.0 == missing.0).collect();
        return Some(format!("not {missing:.1?}: {drawn:.1?}"));
    }
    ours.iter()
        .find(|one| !has(wanted, one))
        .map(|more| format!("more: {more:.1?}"))
}

/// What a case draws otherwise than Office; `None` where nothing, and for a case not laid out.
fn wrong(case: &Value, get: &dyn Fn(&str) -> Value, rules: &ChartRules) -> Option<Option<String>> {
    let app = get("app");
    let (name, version) = app.as_str().and_then(|app| app.split_once('|')).unzip();
    let old = super::written_by_office_2007(name, version.filter(|v| !v.is_empty()));
    let laid = laid_as(&part(get)?, rules, SIZE, &ooxml_numfmt::EN_US, old);
    let bars = shapes(&laid).filter(|s| s.text.is_none() && !matches!(s.fill, Some(Fill::None) | None));
    let colour = |hex: String| {
        ACCENTS
            .iter()
            .find(|a| a[0] == hex)
            .map_or(hex, |a| a[usize::from(rules.name == "word") + 1].to_owned())
    };
    let bars = bars
        .map(|s| (colour(hex(s.fill.as_ref())), edges(s)))
        .filter(|(_, b)| b[2] - b[0] < 100.0 || b[3] - b[1] < 100.0);
    let ours = painted(bars);
    let kind = get("kind");
    let near = |plain: f64| if get("legend") == false { plain } else { LEGEND_NEAR };
    let theirs = case["fills"].as_array()?.iter().map(|f| {
        (
            f[0].as_str().unwrap_or_default().to_owned(),
            [1, 2, 3, 4].map(|i| number(&f[i])),
        )
    });
    let theirs = painted(theirs);
    if kind != "line" && kind != "area" {
        if let Some(wrong) = unlike(&ours, &theirs, near(BAR_NEAR)) {
            return Some(Some(format!("bars: {wrong}")));
        }
    }
    let own = |text: &str| text.parse::<f64>().is_err() && !text.starts_with('S');
    let ours: Vec<_> = texts(&laid, rules).into_iter().filter(|t| own(&t.0)).collect();
    let read = |t: &Value| {
        (
            t[0].as_str().unwrap_or_default().to_owned(),
            [number(&t[1]), number(&t[2])],
        )
    };
    let wanted: Vec<_> = case["texts"]
        .as_array()?
        .iter()
        .map(read)
        .filter(|t| own(&t.0))
        .collect();
    Some(unlike(&ours, &wanted, near(NEAR)).map(|wrong| format!("texts: {wrong}")))
}

#[test]
fn negative_values_are_drawn_as_office_draws_them() {
    for (observed, rules, least) in [(POWERPOINTS, &POWERPOINT, 400), (WORDS, &WORD, 40)] {
        let observed: Value = serde_json::from_str(observed).unwrap_or_else(|e| panic!("{e}"));
        let cases = observed["cases"].as_object().unwrap_or_else(|| panic!("no cases"));
        let (mut unlike, mut laid_out) = (Vec::new(), 0);
        for (name, case) in cases {
            let get = |key: &str| said(&case["spec"], &observed["spec"], key).clone();
            let Some(wrong) = wrong(case, &get, rules) else {
                continue;
            };
            laid_out += 1;
            let known = NOT_FOLLOWED.iter().any(|(start, _)| name.starts_with(start));
            if let Some(wrong) = wrong.filter(|_| !known) {
                unlike.push(format!("{name}: {wrong}"));
            }
        }
        assert!(
            unlike.is_empty(),
            "{} of {laid_out}, {}: {unlike:#?}",
            unlike.len(),
            rules.name
        );
        assert!(laid_out >= least, "{laid_out} laid out");
    }
}

/// Who wrote the file decides three things its charts leave out, together, in both programs.
#[test]
fn what_a_chart_leaves_out_is_read_by_who_wrote_the_file() {
    for (observed, least) in [(POWERPOINTS, 12), (WORDS, 8)] {
        let observed: Value = serde_json::from_str(observed).unwrap_or_else(|e| panic!("{e}"));
        let cases = observed["cases"].as_object().unwrap_or_else(|| panic!("no cases"));
        let mut writers = 0;
        for (name, case) in cases.iter().filter(|(name, _)| name.starts_with("wrote-")) {
            // (`no-part`: a file without the part that says it)
            let app = case["spec"]["app"].as_str().and_then(|app| app.split_once('|')).unzip();
            let old = super::written_by_office_2007(app.0, app.1.filter(|v| !v.is_empty()));
            let of = |part: &str, colour: &str| {
                case[part]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|f| f[0] == colour))
            };
            let shown_as_old = match case["spec"]["axes"].as_str() {
                // tick marks outside only, or across the line
                Some("no-ticks") => number(&case["axis"][2]) - number(&case["cross"][0]) < 1.5,
                Some(_) => of("lines", "898989"),
                None => !of("fills", "FFFFFF"),
            };
            assert_eq!(old, shown_as_old, "{name}");
            writers += usize::from(case["spec"]["axes"].is_null());
        }
        assert!(writers >= least, "{writers} writers");
    }
}

/// Columns in three dimensions rise from where their axis crosses too (`label-col3D-None-0-min`):
/// all from one line where that is the minimum, their names whole under it.
#[test]
fn columns_in_three_dimensions_start_where_the_axis_crosses() {
    let observed: Value = serde_json::from_str(POWERPOINTS).unwrap_or_else(|e| panic!("{e}"));
    let drawn = |crosses: &str| {
        let case = serde_json::json!({ "crosses": crosses });
        let get = |key: &str| said(&case, &observed["spec"], key).clone();
        let flat = part(&get).unwrap_or_else(|| panic!("{crosses}"));
        let view = r#"<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D><c:plotArea>"#;
        let deep = flat.replace("barChart", "bar3DChart").replacen("<c:plotArea>", view, 1);
        let laid = laid_as(&deep, &POWERPOINT, SIZE, &ooxml_numfmt::EN_US, false);
        let fronts = shapes(&laid).filter(|s| hex(s.fill.as_ref()) == SERIES[0]);
        let feet: BTreeSet<String> = fronts.map(|s| format!("{:.0}", edges(s)[3])).collect();
        let name = texts(&laid, &POWERPOINT).into_iter().find(|t| t.0 == "A");
        (feet.len(), name.map_or(f64::NAN, |t| t.1[1]))
    };
    let (minimum, zero) = (drawn("min"), drawn("autoZero"));
    assert_eq!((minimum.0, zero.0), (1, 3));
    for (name, ours) in [
        ("label-col3D-None-0-min", minimum.1),
        ("label-col3D-None-0-autoZero", zero.1),
    ] {
        let texts = observed["cases"][name]["texts"].as_array();
        let theirs = texts.into_iter().flatten().find(|t| t[0] == "A").map(|t| number(&t[2]));
        assert!(
            theirs.is_some_and(|theirs| (ours - theirs).abs() < NEAR),
            "{name}: {ours}, not {theirs:?}"
        );
    }
}

/// Seen on the captures (`fill-gradient-*`, `fill-pattern-*`, `ext-*`): what a fill that is no
/// colour, and a colour the file names, turn into.
#[test]
fn an_inverted_fill_is_what_office_makes_of_it() {
    let red = || Colour::opaque("#FF0000");
    let yellow = || Colour::opaque("#FFFF00");
    let stop = |position, colour| GradientStop { position, colour };
    let gradient = |stops| {
        Fill::Gradient(GradientFill {
            stops,
            angle: 90.0,
            gradient_type: "linear".into(),
            center_x: None,
            center_y: None,
            path: None,
            focus: None,
            reach: None,
            scaled: None,
            rotate_with_shape: None,
        })
    };
    let pattern = |foreground, background| Fill::Pattern {
        preset: "wdUpDiag".into(),
        foreground,
        background,
    };
    let mut item = Series::new(None, red(), None, None);
    let mut turned = |fill: Fill, named: Option<Fill>| {
        item.inverted_fill = named;
        let (fill, outline) = item.inverted(Some(fill), None);
        (fill, line_of(outline.as_ref()))
    };
    let none = || "none".to_owned();
    let run = gradient(vec![stop(0.0, red()), stop(0.75, yellow())]);
    let other = gradient(vec![stop(0.25, yellow()), stop(1.0, red())]);
    assert_eq!(turned(run, None), (Some(other), none()));
    assert_eq!(
        turned(pattern(red(), yellow()), None),
        (Some(pattern(yellow(), red())), none())
    );
    assert_eq!(turned(Fill::None, None), (Some(Fill::None), none()));
    let white = Some(Fill::solid("#FFFFFF"));
    assert_eq!(turned(Fill::Solid(red()), None), (white, "000000 0.75".to_owned()));
    let green = Fill::solid("#00B050");
    assert_eq!(turned(Fill::Solid(red()), Some(green.clone())), (Some(green), none()));
}

/// Lying bars over nought: the numbers at the ends of their axis overhang the plot by half in
/// Word too, which ours kept inside at one end only.
#[test]
fn the_end_numbers_of_words_lying_bars_overhang_the_plot() {
    let observed: Value = serde_json::from_str(WORDS).unwrap_or_else(|e| panic!("{e}"));
    for name in [
        "names-bar-pos-nextTo-autoZero-0",
        "names-bar-pos-nextTo-autoZero-1",
        "names-bar-pos-high-autoZero-0",
    ] {
        let case = &observed["cases"][name];
        let get = |key: &str| said(&case["spec"], &observed["spec"], key).clone();
        let part = part(&get).unwrap_or_else(|| panic!("{name}"));
        let laid = laid_as(&part, &WORD, SIZE, &ooxml_numfmt::EN_US, false);
        let axis = super::ticks_tests::lines(&laid, "0000FF");
        // (the observation's box holds half the line's width on every side)
        for (ours, theirs) in [(axis[0][0], 0), (axis[0][0] + axis[0][2], 2)] {
            let theirs = number(&case["axis"][theirs]) + if theirs == 0 { 0.5 } else { -0.5 };
            assert!((ours - theirs).abs() < 0.6, "{name}: {ours} not {theirs}");
        }
    }
}
