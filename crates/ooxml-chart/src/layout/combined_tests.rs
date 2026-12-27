//! Charts with two plots on two pairs of axes, error bars, and the legend of a chart with one
//! series, drawn as PowerPoint was measured to
//! (`powerpoint/observations/chart-combined-plots.json`, chart-combined-plots-2026-12-26), and
//! Word, which draws them so too (`word/observations/chart-combined-word.json`).

use super::point_look_tests::{hex, laid_by, line};
use super::Laid;
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_drawingml::drawable::{Element, Geometry};

const EMU: f64 = 12_700.0;
const RED: &str = r#"<c:spPr><a:solidFill><a:srgbClr val="DA291C"/></a:solidFill></c:spPr>"#;

fn numbers(values: &[f64]) -> String {
    let points: String = values
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    let count = values.len();
    format!(r#"<c:numLit><c:ptCount val="{count}"/>{points}</c:numLit>"#)
}

/// A series named `S{index}` of `values` over A, B, C (a scatter's over 1, 2, 3), with `parts`.
pub(super) fn series(kind: &str, index: usize, values: &[f64], parts: &str) -> String {
    let data = if kind == "scatterChart" {
        let x = numbers(&[1.0, 2.0, 3.0]);
        format!("<c:xVal>{x}</c:xVal><c:yVal>{}</c:yVal>", numbers(values))
    } else {
        let names = r#"<c:strLit><c:ptCount val="3"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt><c:pt idx="2"><c:v>C</c:v></c:pt></c:strLit>"#;
        format!("<c:cat>{names}</c:cat><c:val>{}</c:val>", numbers(values))
    };
    format!(
        r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>S{index}</c:v></c:tx>{parts}{data}</c:ser>"#
    )
}

pub(super) fn plot(kind: &str, way: &str, vary: &str, series: &str, axes: (u8, u8)) -> String {
    let bars = if kind == "barChart" {
        format!(r#"<c:barDir val="{way}"/><c:grouping val="clustered"/>"#)
    } else {
        String::new()
    };
    let (a, b) = axes;
    format!(r#"<c:{kind}>{bars}{vary}{series}<c:axId val="{a}"/><c:axId val="{b}"/></c:{kind}>"#)
}

/// An axis `own` crossing `other`: `more` its scaling's limits, `rest` what follows.
pub(super) fn axis(kind: &str, own: u8, other: u8, delete: bool, crosses: &str, more: &str) -> String {
    let delete = u8::from(delete);
    format!(
        r#"<c:{kind}><c:axId val="{own}"/><c:scaling><c:orientation val="minMax"/>{more}</c:scaling><c:delete val="{delete}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:crossAx val="{other}"/><c:crosses val="{crosses}"/></c:{kind}>"#
    )
}

pub(super) fn space(body: &str, legend: &str) -> String {
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{body}</c:plotArea>{legend}</c:chart></c:chartSpace>"#
    )
}

pub(super) const FIXED: &str = r#"<c:varyColors val="0"/>"#;

/// Every text drawn: `(text, left, centre down)`, points.
pub(super) fn words(laid: &Laid) -> Vec<(String, f64, f64)> {
    laid.elements
        .iter()
        .filter_map(|e| match e {
            Element::Shape(s) => {
                let run = s.text.as_ref()?.paragraphs.first()?.runs.first()?;
                let t = &s.transform;
                Some((
                    run.text.clone(),
                    (t.offset_x + t.extent_width / 2.0) / EMU,
                    (t.offset_y + t.extent_height / 2.0) / EMU,
                ))
            }
            _ => None,
        })
        .collect()
}

/// Every filled box and marker: `(fill, left, top, right, bottom)`, points.
pub(super) fn boxes(laid: &Laid) -> Vec<(String, [f64; 4])> {
    laid.elements
        .iter()
        .filter_map(|e| match e {
            Element::Shape(s) if s.text.is_none() && matches!(s.geometry, Geometry::Preset { .. }) => {
                let t = &s.transform;
                let (left, top) = (t.offset_x / EMU, t.offset_y / EMU);
                Some((
                    hex(s.fill.as_ref()),
                    [left, top, left + t.extent_width / EMU, top + t.extent_height / EMU],
                ))
            }
            _ => None,
        })
        .collect()
}

/// Every straight line: `(colour and width, left, top, right, bottom)`, points.
pub(super) fn lines(laid: &Laid) -> Vec<(String, [f64; 4])> {
    laid.elements
        .iter()
        .filter_map(|e| match e {
            Element::Connector(c) => {
                let t = &c.transform;
                let (left, top) = (t.offset_x / EMU, t.offset_y / EMU);
                Some((
                    line(c.outline.as_ref()),
                    [left, top, left + t.extent_width / EMU, top + t.extent_height / EMU],
                ))
            }
            _ => None,
        })
        .collect()
}

pub(super) fn legend_of(xml: &str) -> Vec<String> {
    let [powerpoint, word] = [&POWERPOINT, &WORD].map(|rules| legend_by(xml, rules));
    assert_eq!(powerpoint, word);
    powerpoint
}

fn legend_by(xml: &str, rules: &'static ChartRules) -> Vec<String> {
    let laid = laid_by(xml, rules);
    let lowest = words(&laid).iter().map(|w| w.2).fold(0.0, f64::max);
    let entries = words(&laid).into_iter().filter(|w| (w.2 - lowest).abs() < 1.0);
    entries.map(|w| w.0).collect()
}

fn one(kind: &str, vary: &str, points: &str, gone: &str) -> String {
    let second = if kind == "scatterChart" { "valAx" } else { "catAx" };
    let axes = axis(second, 1, 2, true, "autoZero", "") + &axis("valAx", 2, 1, true, "autoZero", "");
    let legend = format!(r#"<c:legend><c:legendPos val="b"/>{gone}</c:legend>"#);
    let series = series(kind, 0, &[3.0, 5.0, 2.0], points);
    space(&(plot(kind, "col", vary, &series, (1, 2)) + &axes), &legend)
}

#[test]
fn a_lone_series_with_a_formatted_point_lists_its_points() {
    let own = format!(r#"<c:dPt><c:idx val="1"/>{RED}</c:dPt>"#);
    for kind in ["barChart", "lineChart"] {
        assert_eq!(legend_of(&one(kind, FIXED, &own, "")), ["A", "B", "C"], "{kind}");
        // colours that vary, stated or not
        for vary in [r#"<c:varyColors val="1"/>"#, ""] {
            assert_eq!(legend_of(&one(kind, vary, "", "")), ["A", "B", "C"], "{kind} {vary}");
        }
        // no point with a look of its own
        let bare = r#"<c:dPt><c:idx val="1"/></c:dPt>"#;
        assert_eq!(legend_of(&one(kind, FIXED, bare, "")), ["S0"], "{kind}");
        // an entry deleted is a point's
        let gone = r#"<c:legendEntry><c:idx val="1"/><c:delete val="1"/></c:legendEntry>"#;
        assert_eq!(legend_of(&one(kind, FIXED, &own, gone)), ["A", "C"], "{kind}");
    }
    assert_eq!(legend_of(&one("scatterChart", FIXED, &own, "")), ["1", "2", "3"]);
    // an area's is always the series
    assert_eq!(legend_of(&one("areaChart", FIXED, &own, "")), ["S0"]);
    // each in its point's look
    let laid = laid_by(&one("barChart", FIXED, &own, ""), &POWERPOINT);
    let keys: Vec<String> = boxes(&laid)
        .into_iter()
        .filter(|b| b.1[1] > 275.0)
        .map(|b| b.0)
        .collect();
    assert_eq!(keys, ["111111", "DA291C", "111111"]);
}

#[test]
fn a_legend_marker_is_no_larger_than_a_key() {
    let mark = |size: u8| format!(r#"<c:marker><c:symbol val="circle"/><c:size val="{size}"/></c:marker>"#);
    // the legend's text is 10 pt
    for (stated, drawn) in [(4, 4.0), (6, 6.0), (20, 6.0)] {
        let laid = laid_by(&one("lineChart", FIXED, &mark(stated), ""), &POWERPOINT);
        let key = boxes(&laid).last().map(|b| b.1[2] - b.1[0]);
        assert!(key.is_some_and(|k| (k - drawn).abs() < 1e-6), "{stated}: {key:?}");
    }
}

/// Bars (up to 2) on the axes 1 and 2, `then` (up to 50) on 3 and 4.
fn two(then: &str, first_deleted: bool, second: (bool, &str), names: (bool, &str)) -> String {
    let across = if then == "scatterChart" { "valAx" } else { "catAx" };
    let bars = series("barChart", 0, &[1.0, 2.0, 1.0], RED);
    let other = series(then, 1, &[30.0, 50.0, 20.0], "");
    space(
        &(plot("barChart", "col", FIXED, &bars, (1, 2))
            + &plot(then, "col", FIXED, &other, (3, 4))
            + &axis("catAx", 1, 2, false, "autoZero", "")
            + &axis("valAx", 2, 1, first_deleted, "autoZero", "")
            + &axis(across, 3, 4, names.0, names.1, "")
            + &axis("valAx", 4, 3, second.0, second.1, "")),
        "",
    )
}

fn at(laid: &Laid, text: &str) -> f64 {
    let found = words(laid).into_iter().find(|w| w.0 == text);
    found.unwrap_or_else(|| panic!("no {text}: {:?}", words(laid))).1
}

fn tallest_bar(laid: &Laid) -> f64 {
    let bars = boxes(laid).into_iter().filter(|b| b.0 == "DA291C");
    bars.map(|b| b.1[3] - b.1[1]).fold(0.0, f64::max)
}

#[test]
fn a_second_value_axis_stands_where_it_crosses() {
    for rules in [&POWERPOINT, &WORD] {
        // at zero: left of the first, each plot on its own scale
        for then in ["lineChart", "scatterChart", "barChart", "areaChart"] {
            let laid = laid_by(&two(then, false, (false, "autoZero"), (true, "autoZero")), rules);
            assert!(at(&laid, "60") < at(&laid, "2.5"), "{then} {}", rules.name);
            assert!(tallest_bar(&laid) > 150.0, "{then} {}", rules.name);
        }
        let laid = laid_by(&two("lineChart", false, (false, "max"), (true, "autoZero")), rules);
        assert!(at(&laid, "60") > 350.0, "{}", rules.name);
    }
}

#[test]
fn plots_share_the_scale_of_the_value_axis_not_deleted() {
    for rules in [&POWERPOINT, &WORD] {
        let kept = laid_by(&two("lineChart", false, (true, "max"), (true, "autoZero")), rules);
        assert!(at(&kept, "60") < 40.0 && tallest_bar(&kept) < 15.0, "{}", rules.name);
        let second = laid_by(&two("lineChart", true, (false, "max"), (true, "autoZero")), rules);
        assert!(
            at(&second, "60") > 350.0 && tallest_bar(&second) < 15.0,
            "{}",
            rules.name
        );
    }
}

#[test]
fn a_second_pairs_other_axis_is_drawn_under_the_first_or_over_the_plot() {
    let under = laid_by(
        &two("lineChart", false, (false, "max"), (false, "autoZero")),
        &POWERPOINT,
    );
    let names: Vec<f64> = words(&under).into_iter().filter(|w| w.0 == "A").map(|w| w.2).collect();
    assert_eq!(names.len(), 2);
    assert!(names[1] - names[0] > 12.0, "{names:?}");
    let over = laid_by(&two("lineChart", false, (false, "max"), (false, "max")), &POWERPOINT);
    assert!(words(&over).iter().any(|w| w.0 == "A" && w.2 < 20.0));
    // a scatter's numbers
    let numbers = laid_by(
        &two("scatterChart", false, (false, "max"), (false, "autoZero")),
        &POWERPOINT,
    );
    assert!(
        words(&numbers).iter().any(|w| w.0 == "3.5" && w.2 > 280.0),
        "{:?}",
        words(&numbers)
    );
}

#[test]
fn a_scatter_without_an_x_axis_of_its_own_stands_on_the_categories() {
    let laid = laid_by(
        &two("scatterChart", false, (false, "max"), (true, "autoZero")),
        &POWERPOINT,
    );
    let markers = boxes(&laid)
        .into_iter()
        .filter(|b| b.0 != "DA291C" && b.1[2] - b.1[0] < 10.0);
    let centres: Vec<f64> = markers.map(|b| (b.1[0] + b.1[2]) / 2.0).collect();
    for (centre, name) in centres.iter().zip(["A", "B", "C"]) {
        assert!((centre - at(&laid, name)).abs() < 0.01, "{name}: {centres:?}");
    }
    assert_eq!(centres.len(), 3);
}

#[test]
fn an_area_stands_in_the_bands_of_a_line_drawn_with_it() {
    let xml = two("lineChart", false, (false, "max"), (true, "autoZero"));
    let xml = xml.replace("barChart", "areaChart");
    let xml = xml.replace(r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#, "");
    let laid = laid_by(&xml, &POWERPOINT);
    // the first and last name stand half a band inside the plot
    assert!(at(&laid, "B") - at(&laid, "A") < 130.0);
}

#[test]
fn a_scatters_x_takes_its_labels_own_format() {
    let shown = |name: &str| format!(r#"<c:show{name} val="{}"/>"#, u8::from(name == "CatName"));
    let shown: String = ["LegendKey", "Val", "CatName", "SerName", "Percent", "BubbleSize"]
        .map(shown)
        .concat();
    let labels = format!(
        r#"<c:dLbls><c:numFmt formatCode="0.0" sourceLinked="0"/><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="900"/></a:pPr></a:p></c:txPr>{shown}</c:dLbls>"#
    );
    let laid = laid_by(&one("scatterChart", FIXED, &labels, ""), &POWERPOINT);
    let found: Vec<String> = words(&laid)
        .into_iter()
        .map(|w| w.0)
        .filter(|w| w.contains('.'))
        .collect();
    assert_eq!(found, ["1.0", "2.0", "3.0"]);
}

/// Horizontal bars with dots on axes of their own, up the side and along `at`.
#[test]
fn dots_stand_over_horizontal_bars() {
    let limits = r#"<c:max val="1"/><c:min val="0"/>"#;
    let bars = series("barChart", 0, &[1.0, 2.0, 1.0], RED);
    let dots = series("scatterChart", 1, &[0.2, 0.5, 0.8], "");
    let xml = space(
        &(plot("barChart", "bar", FIXED, &bars, (1, 2))
            + &plot("scatterChart", "", FIXED, &dots, (3, 4))
            + &axis("catAx", 1, 2, false, "autoZero", "")
            + &axis("valAx", 2, 1, false, "autoZero", "")
            + &axis("valAx", 3, 4, false, "max", "")
            + &axis("valAx", 4, 3, false, "max", limits)),
        "",
    );
    let laid = laid_by(&xml, &POWERPOINT);
    let dots: Vec<_> = boxes(&laid)
        .into_iter()
        .filter(|b| b.0 != "DA291C" && b.1[2] - b.1[0] < 10.0)
        .collect();
    assert_eq!(dots.len(), 3);
    assert!(
        words(&laid).iter().any(|w| w.0 == "3.5" && w.2 < 20.0),
        "{:?}",
        words(&laid)
    );
    assert!(at(&laid, "2.5") > 300.0);
}

/// The bars' value axis unlabelled over the plot (names from the top): the dots' own stands
/// at the plot's foot, not under it.
#[test]
fn an_axis_under_the_plot_stands_off_only_one_that_is_there() {
    let foot = |first_deleted: bool, way: &str| {
        let bars = series("barChart", 0, &[1.0, 2.0, 1.0], RED);
        let dots = series("scatterChart", 1, &[0.2, 0.5, 0.8], "");
        let none = r#"<c:tickLblPos val="none"/><c:crossAx"#;
        let xml = space(
            &(plot("barChart", "bar", FIXED, &bars, (1, 2))
                + &plot("scatterChart", "", FIXED, &dots, (3, 4))
                + &axis("catAx", 1, 2, false, "autoZero", "").replace("minMax", way)
                + &axis("valAx", 2, 1, first_deleted, "autoZero", "").replace("<c:crossAx", none)
                + &axis("valAx", 3, 4, false, "autoZero", "")
                + &axis("valAx", 4, 3, true, "max", "")),
            "",
        );
        let laid = laid_by(&xml, &POWERPOINT);
        let across = lines(&laid).into_iter().filter(|l| l.1[2] - l.1[0] > 200.0);
        let down = lines(&laid).into_iter().filter(|l| l.1[3] - l.1[1] > 150.0);
        let lowest = across.map(|l| l.1[1]).fold(0.0, f64::max);
        lowest - down.map(|l| l.1[3]).fold(0.0, f64::max)
    };
    assert!((foot(false, "minMax") - 2.75).abs() < 0.01);
    assert!(foot(false, "maxMin").abs() < 0.01);
    assert!(foot(true, "minMax").abs() < 0.01);
}

fn errors(way: &str, sides: &str, kind: &str, cap: bool, rest: &str) -> String {
    let none = u8::from(!cap);
    let look = r#"<c:spPr><a:ln w="19050"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln></c:spPr>"#;
    format!(
        r#"<c:errBars><c:errDir val="{way}"/><c:errBarType val="{sides}"/><c:errValType val="{kind}"/><c:noEndCap val="{none}"/>{rest}{look}</c:errBars>"#
    )
}

/// The ends of each blue line along its axis, in the axis' numbers, and how many caps there are.
/// The axis runs from 0 to 10.
fn reaches(kind: &str, way: &str, grouping: &str, values: &[f64], bars: &str) -> (Vec<(f64, f64)>, usize) {
    let across = if kind == "scatterChart" { "valAx" } else { "catAx" };
    let limits = r#"<c:max val="10"/><c:min val="0"/>"#;
    let body = plot(kind, way, FIXED, &series(kind, 0, values, bars), (1, 2)).replace("clustered", grouping)
        + &axis(across, 1, 2, true, "autoZero", limits)
        + &axis("valAx", 2, 1, true, "autoZero", limits);
    let laid = laid_by(&space(&body, ""), &POWERPOINT);
    let blue: Vec<[f64; 4]> = lines(&laid)
        .into_iter()
        .filter(|l| l.0 == "0000FF 1.5")
        .map(|l| l.1)
        .collect();
    let lying = way == "bar" || bars.contains(r#"errDir val="x""#);
    // the plot stands 11 pt inside the frame's 400 x 300
    let value = |at: f64| {
        if lying {
            (at - 11.0) / 378.0 * 10.0
        } else {
            (289.0 - at) / 278.0 * 10.0
        }
    };
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let (mut found, mut caps) = (Vec::new(), 0);
    for [left, top, right, bottom] in blue {
        let (long, ends) = if lying {
            (right - left > 0.0, (value(left), value(right)))
        } else {
            (bottom - top > 0.0, (value(bottom), value(top)))
        };
        if long {
            found.push((round(ends.0), round(ends.1)));
        } else {
            let length = if lying { bottom - top } else { right - left };
            assert!((length - 4.5).abs() < 1e-6, "a cap {length} pt long");
            caps += 1;
        }
    }
    (found, caps)
}

const VALUES: [f64; 3] = [3.0, 5.0, 4.0];

#[test]
fn error_bars_reach_as_far_as_stated() {
    let fixed = errors("y", "both", "fixedVal", true, r#"<c:val val="1"/>"#);
    for kind in ["barChart", "lineChart", "areaChart", "scatterChart"] {
        let found = reaches(kind, "col", "clustered", &VALUES, &fixed);
        assert_eq!(found, (vec![(2.0, 4.0), (4.0, 6.0), (3.0, 5.0)], 6), "{kind}");
    }
    // along horizontal bars, whatever direction is stated
    let lying = reaches("barChart", "bar", "clustered", &VALUES, &fixed);
    assert_eq!(lying, (vec![(2.0, 4.0), (4.0, 6.0), (3.0, 5.0)], 6));
    let columns = |bars: &str| reaches("barChart", "col", "clustered", &VALUES, bars);
    let half = errors("y", "plus", "percentage", false, r#"<c:val val="50"/>"#);
    assert_eq!(columns(&half), (vec![(3.0, 4.5), (5.0, 7.5), (4.0, 6.0)], 0));
    // round the mean, the sample's deviation; the standard error round each value
    let deviation = errors("y", "both", "stdDev", true, r#"<c:val val="2"/>"#);
    assert_eq!(columns(&deviation), (vec![(2.0, 6.0); 3], 6));
    let error = errors("y", "both", "stdErr", true, "");
    assert_eq!(columns(&error).0, [(2.42, 3.58), (4.42, 5.58), (3.42, 4.58)]);
}

#[test]
fn error_bars_of_their_own_numbers() {
    let columns = |bars: &str| reaches("barChart", "col", "clustered", &VALUES, bars);
    let (plus, minus) = (numbers(&[1.0, -2.0]), numbers(&[0.5]));
    // a negative one turns; one missing is not drawn
    let own = errors("y", "plus", "cust", true, &format!("<c:plus>{plus}</c:plus>"));
    assert_eq!(columns(&own), (vec![(3.0, 4.0), (3.0, 5.0)], 2));
    // one number stands for every point
    let same = errors("y", "minus", "cust", true, &format!("<c:minus>{minus}</c:minus>"));
    assert_eq!(columns(&same), (vec![(2.5, 3.0), (4.5, 5.0), (3.5, 4.0)], 3));
}

#[test]
fn error_bars_along_a_scatters_x_and_past_the_axis() {
    let x = errors("x", "minus", "percentage", false, r#"<c:val val="100"/>"#);
    let found = reaches("scatterChart", "", "", &VALUES, &x);
    assert_eq!(found, (vec![(0.0, 1.0), (0.0, 2.0), (0.0, 3.0)], 0));
    // cut at the axis' end, without the cap past it
    let far = errors("y", "both", "fixedVal", true, r#"<c:val val="6"/>"#);
    let found = reaches("barChart", "col", "clustered", &VALUES, &far);
    assert_eq!(found, (vec![(0.0, 9.0), (0.0, 10.0), (0.0, 10.0)], 2));
}

/// Columns on an axis of their own numbers: the axis' texts, and the blue lines with their caps.
fn on_an_automatic_axis(values: &[f64], bars: &str) -> (Vec<String>, usize) {
    let axes = axis("catAx", 1, 2, false, "autoZero", "") + &axis("valAx", 2, 1, false, "autoZero", "");
    let columns = plot("barChart", "col", FIXED, &series("barChart", 0, values, bars), (1, 2));
    let xml = space(&(columns + &axes), "").replace("</c:plotArea>", r#"</c:plotArea><c:dispBlanksAs val="zero"/>"#);
    let [powerpoint, word] = [&POWERPOINT, &WORD].map(|rules| {
        let laid = laid_by(&xml, rules);
        let blue = lines(&laid).iter().filter(|l| l.0 == "0000FF 1.5").count();
        (words(&laid).into_iter().map(|w| w.0).collect(), blue)
    });
    assert_eq!(powerpoint, word);
    powerpoint
}

/// Such a chart is as it is without error bars.
fn assert_no_bars(values: &[f64], bars: &str) {
    assert_eq!(
        on_an_automatic_axis(values, bars),
        on_an_automatic_axis(values, ""),
        "{bars}"
    );
}

#[test]
fn a_lone_scatters_legend_writes_its_x_plainly() {
    let stated = r#"<c:numLit><c:formatCode>0.00</c:formatCode><c:ptCount val="3"/>"#;
    let x = numbers(&[1.5, 1234.5678, 3.0]);
    for (code, x) in [
        ("", x.clone()),
        ("0.00", x.replace(r#"<c:numLit><c:ptCount val="3"/>"#, stated)),
    ] {
        let chart = one("scatterChart", "", "", "").replace(&numbers(&[1.0, 2.0, 3.0]), &x);
        assert_eq!(legend_of(&chart), ["1.5", "1234.5678", "3"], "{code:?}");
    }
}

#[test]
fn the_error_of_blanks_alone_is_not_drawn() {
    // (not a number: a point left blank)
    let blanks = [f64::NAN; 3];
    for kind in ["stdErr", "stdDev"] {
        assert_no_bars(&blanks, &errors("y", "both", kind, true, r#"<c:val val="1"/>"#));
    }
}

#[test]
fn an_error_too_large_for_a_number_is_not_drawn() {
    let vast = [1e200, 3e200, 2e200];
    for kind in ["stdErr", "stdDev"] {
        assert_no_bars(&vast, &errors("y", "both", kind, true, r#"<c:val val="1"/>"#));
    }
    let share = errors("y", "both", "percentage", true, r#"<c:val val="1e200"/>"#);
    assert_no_bars(&vast, &share);
    let ends = errors("y", "both", "fixedVal", true, r#"<c:val val="1.7e308"/>"#);
    assert_no_bars(&[1e308, 1e308, 1e308], &ends.replace("both", "plus"));
}

#[test]
fn an_error_stated_as_no_number_is_not_drawn() {
    for stated in ["NaN", "INF", "-INF", "Infinity"] {
        for kind in ["fixedVal", "percentage", "stdDev"] {
            let bars = errors("y", "both", kind, true, &format!(r#"<c:val val="{stated}"/>"#));
            assert_no_bars(&VALUES, &bars);
        }
        let own = numbers(&[1.0, 1.0, 1.0]).replacen("<c:v>1</c:v>", &format!("<c:v>{stated}</c:v>"), 1);
        let bars = errors("y", "plus", "cust", true, &format!("<c:plus>{own}</c:plus>"));
        // the other two points', a line and a cap each
        assert_eq!(on_an_automatic_axis(&VALUES, &bars).1, 4, "{stated}");
    }
}

/// Every text drawn says which part of the chart it is, in the order drawn, its series by its
/// `c:idx` and its axis by its place: what a reader of the layout names it by.
#[test]
fn every_text_says_what_it_is() {
    use super::parts::ChartPart;
    let labels = r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#;
    let bars = series("barChart", 4, &[3.0, 5.0, 4.0], labels);
    let line = series("lineChart", 7, &[30.0, 50.0, 40.0], "");
    let body = plot("barChart", "col", FIXED, &bars, (1, 2))
        + &plot("lineChart", "", FIXED, &line, (3, 4))
        + &axis("catAx", 1, 2, false, "autoZero", "")
        + &axis("valAx", 2, 1, false, "autoZero", "")
        + &axis("valAx", 4, 3, false, "max", "")
        + &axis("catAx", 3, 4, true, "autoZero", "");
    let laid = laid_by(
        &space(&body, r#"<c:legend><c:legendPos val="b"/></c:legend>"#),
        &POWERPOINT,
    );
    let texts = |e: &Element| matches!(e, Element::Shape(s) if s.text.is_some());
    assert_eq!(laid.elements.iter().filter(|e| texts(e)).count(), laid.texts.len());
    assert!(laid.texts.iter().all(|t| texts(&laid.elements[t.element])));
    let of = |wanted: &dyn Fn(&ChartPart) -> bool| laid.texts.iter().filter(|t| wanted(&t.part)).count();
    let axis_labels = |place| of(&|p| matches!(p, ChartPart::AxisLabel { axis, .. } if *axis == Some(place)));
    assert_eq!(axis_labels(0), 3);
    assert!(axis_labels(1) > 2 && axis_labels(2) > 2);
    assert_eq!(axis_labels(3), 0);
    let label = |point| ChartPart::Label { series: Some(4), point };
    assert_eq!([0, 1, 2].map(|n| of(&|p| *p == label(n))), [1, 1, 1]);
    let entry = |series| ChartPart::Legend {
        series: Some(series),
        point: None,
    };
    assert_eq!([4, 7].map(|n| of(&|p| *p == entry(n))), [1, 1]);
}
