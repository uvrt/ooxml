//! A data point's own marker and line (`c:dPt`), drawn as PowerPoint was measured to
//! (`powerpoint/observations/chart-point-markers.json`, chart-point-markers-2026-12-26).

use super::{drawable_plots, lay_out, ChartInput, ChartStyle, Laid, Resolve};
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_colour::SourceColour;
use ooxml_drawingml::drawable::{
    Colour, Element, Fill, Geometry, Outline, Paragraph, ParagraphProperties, Shape, TextBody, TextRun,
};
use ooxml_drawingml::source;

const EMU: f64 = 12_700.0;
/// The chart's accents: a point's automatic colours.
const ACCENTS: [&str; 5] = ["#111111", "#222222", "#333333", "#444444", "#555555"];
const SERIES: &str = r#"<c:spPr><a:ln w="25400"><a:solidFill><a:srgbClr val="ED8B00"/></a:solidFill></a:ln></c:spPr>"#;
const MARKER: &str = r#"<c:marker><c:symbol val="circle"/><c:size val="12"/><c:spPr><a:solidFill><a:srgbClr val="ED8B00"/></a:solidFill><a:ln w="19050"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln></c:spPr></c:marker>"#;
const NO_MARKER: &str = r#"<c:marker><c:symbol val="none"/></c:marker>"#;
const BARE_CIRCLE: &str = r#"<c:marker><c:symbol val="circle"/><c:size val="12"/></c:marker>"#;
const RED: &str = r#"<a:solidFill><a:srgbClr val="DA291C"/></a:solidFill>"#;
const GREEN_LINE: &str =
    r#"<c:spPr><a:ln w="57150"><a:solidFill><a:srgbClr val="00A651"/></a:solidFill></a:ln></c:spPr>"#;

/// Solid sRGB colours and the lines they draw.
struct Stated;

impl Resolve for Stated {
    fn fill(&self, fill: Option<&source::Fill>) -> Option<Fill> {
        match fill? {
            source::Fill::Solid(SourceColour::Srgb { hex, .. }) => Some(Fill::solid(&format!("#{hex}"))),
            source::Fill::None => Some(Fill::None),
            _ => None,
        }
    }

    fn outline(&self, outline: Option<&source::Outline>) -> Option<Outline> {
        let outline = outline?;
        let fill = self.fill(outline.fill.as_ref());
        (fill != Some(Fill::None)).then(|| Outline {
            fill,
            ..Outline::solid(outline.width.unwrap_or(9525.0), Colour::opaque("#000000"))
        })
    }

    fn text(&self, _: Option<&ooxml_drawingml::text::TextBody>, text: &str, _: f64, align: &str) -> TextBody {
        TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: text.to_owned(),
                    properties: ooxml_drawingml::drawable::RunProperties::default(),
                }],
                properties: ParagraphProperties::aligned(align),
                end_properties: None,
            }],
            properties: super::chart_text_body(),
        }
    }

    fn typeface(&self, face: &str) -> Option<String> {
        Some(face.to_owned())
    }
}

/// `c:dPt` number `index` of `marker` and `shape`.
fn point(index: usize, marker: &str, shape: &str) -> String {
    format!(r#"<c:dPt><c:idx val="{index}"/>{marker}<c:bubble3D val="0"/>{shape}</c:dPt>"#)
}

fn marker(inner: &str) -> String {
    format!("<c:marker>{inner}</c:marker>")
}

/// A chart of `kind` with one series of five points (3, 5, 2, 4, 3) made of `parts`.
fn chart(kind: &str, vary: bool, parts: &str) -> String {
    let numbers = |values: [i32; 5]| {
        let points: String = values
            .iter()
            .enumerate()
            .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
            .collect();
        format!(r#"<c:numLit><c:ptCount val="5"/>{points}</c:numLit>"#)
    };
    let values = numbers([3, 5, 2, 4, 3]);
    let (data, axis) = if kind == "scatterChart" {
        let x = numbers([1, 2, 3, 4, 5]);
        (format!("<c:xVal>{x}</c:xVal><c:yVal>{values}</c:yVal>"), "valAx")
    } else {
        (format!("<c:val>{values}</c:val>"), "catAx")
    };
    let (vary, style) = (
        u8::from(vary),
        if kind == "radarChart" {
            r#"<c:radarStyle val="marker"/>"#
        } else {
            ""
        },
    );
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:{kind}>{style}<c:varyColors val="{vary}"/><c:ser><c:idx val="0"/><c:order val="0"/>{parts}{data}<c:smooth val="0"/></c:ser><c:axId val="1"/><c:axId val="2"/></c:{kind}><c:{axis}><c:axId val="1"/><c:delete val="1"/><c:crossAx val="2"/></c:{axis}><c:valAx><c:axId val="2"/><c:delete val="1"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#
    )
}

pub(super) fn laid_by(xml: &str, rules: &ChartRules) -> Laid {
    laid_sized(xml, rules, (400.0, 300.0))
}

/// The same in a frame of `size`, points.
pub(super) fn laid_sized(xml: &str, rules: &ChartRules, size: (f64, f64)) -> Laid {
    laid_in(xml, rules, size, &ooxml_numfmt::EN_US)
}

/// The same, its numbers written for `locale`.
pub(super) fn laid_in(xml: &str, rules: &ChartRules, size: (f64, f64), locale: &ooxml_numfmt::Locale) -> Laid {
    laid_as(xml, rules, size, locale, false)
}

/// The same, as Office 2007's where `office_2007`.
pub(super) fn laid_as(
    xml: &str,
    rules: &ChartRules,
    size: (f64, f64),
    locale: &ooxml_numfmt::Locale,
    office_2007: bool,
) -> Laid {
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let chart = crate::chart_space(tree.root()).unwrap_or_else(|| panic!("no chart"));
    let plots = drawable_plots(&chart);
    lay_out(&ChartInput {
        chart: &chart,
        plot: plots.first().copied().unwrap_or_else(|| panic!("no plot")),
        plots: plots.clone(),
        width_pt: size.0,
        height_pt: size.1,
        style: ChartStyle {
            font_family: Some("Calibri".into()),
            font_size: 10.0,
            colour: Colour::opaque("#000000"),
            accents: ACCENTS.iter().map(|a| Colour::opaque(a)).collect(),
            font_family_ea: None,
            office_2007,
            line_colour: None,
            first_line: Some(6350.0),
        },
        resolve: &Stated,
        rules,
        locale,
        default_title: None,
        office: ooxml_fonts::testing::repo_office_tables(),
    })
}

fn laid(kind: &str, vary: bool, parts: &str) -> Laid {
    laid_by(&chart(kind, vary, parts), &POWERPOINT)
}

fn shapes(laid: &Laid) -> impl Iterator<Item = &Shape> {
    laid.elements.iter().filter_map(|e| match e {
        Element::Shape(s) => Some(&**s),
        _ => None,
    })
}

pub(super) fn hex(fill: Option<&Fill>) -> String {
    match fill {
        Some(Fill::Solid(c)) => c.hex.trim_start_matches('#').to_owned(),
        _ => "none".to_owned(),
    }
}

pub(super) fn line(outline: Option<&Outline>) -> String {
    outline.map_or("none".to_owned(), |o| {
        format!("{} {}", hex(o.fill.as_ref()), o.width / EMU)
    })
}

/// Each marker, left to right by its centre: `symbol size fill, line`.
fn markers(laid: &Laid) -> Vec<String> {
    let mut found: Vec<(f64, String)> = shapes(laid)
        .filter_map(|s| {
            let Geometry::Preset { name, .. } = &s.geometry else {
                return None;
            };
            let known = ["ellipse", "rect", "diamond", "triangle", "mathMultiply", "star5"];
            if s.text.is_some() || !known.contains(&name.as_str()) || s.transform.extent_width > 100.0 * EMU {
                return None;
            }
            let size = s.transform.extent_width / EMU;
            Some((
                s.transform.offset_x + s.transform.extent_width / 2.0,
                format!(
                    "{name} {size:.0} {}, {}",
                    hex(s.fill.as_ref()),
                    line(s.outline.as_ref())
                ),
            ))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, m)| m).collect()
}

/// Each stretch of the series' line, as drawn: `colour width` and how many pieces it has.
fn stretches(laid: &Laid) -> Vec<(String, usize)> {
    shapes(laid)
        .filter_map(|s| match &s.geometry {
            Geometry::Custom(paths) => {
                let pieces = paths.iter().map(|p| p.commands.matches(['L', 'C']).count()).sum();
                Some((line(s.outline.as_ref()), pieces))
            }
            _ => None,
        })
        .collect()
}

const OWN: &str = "ellipse 12 ED8B00, 0000FF 1.5";

/// The third point's marker where the series states one and the point `own`.
fn third(own: &str) -> String {
    let laid = laid("lineChart", false, &format!("{SERIES}{MARKER}{}", point(2, own, "")));
    let found = markers(&laid);
    assert_eq!(found.len(), 5, "{found:?}");
    for other in [0, 1, 3, 4] {
        assert_eq!(found[other], OWN, "the other points keep the series' marker");
    }
    found[2].clone()
}

#[test]
fn a_points_marker_takes_from_the_series_what_it_leaves_out() {
    // its own fill: the line round it automatic, not the series'
    let fill = marker(&format!("<c:spPr>{RED}</c:spPr>"));
    assert_eq!(third(&fill), "ellipse 12 DA291C, 111111 0.5");
    // its own line: the fill automatic
    let round =
        marker(r#"<c:spPr><a:ln w="38100"><a:solidFill><a:srgbClr val="00A651"/></a:solidFill></a:ln></c:spPr>"#);
    assert_eq!(third(&round), "ellipse 12 111111, 00A651 3");
    // no c:spPr: the series' fill and line
    assert_eq!(third(&marker(r#"<c:size val="24"/>"#)), "ellipse 24 ED8B00, 0000FF 1.5");
    // a symbol without a size is 5 pt, also the series' own symbol
    assert_eq!(
        third(&marker(r#"<c:symbol val="square"/>"#)),
        "rect 5 ED8B00, 0000FF 1.5"
    );
    assert_eq!(
        third(&marker(r#"<c:symbol val="circle"/>"#)),
        "ellipse 5 ED8B00, 0000FF 1.5"
    );
    // `auto` and an empty marker name nothing
    let auto = marker(&format!(
        r#"<c:symbol val="auto"/><c:size val="20"/><c:spPr>{RED}</c:spPr>"#
    ));
    assert_eq!(third(&auto), "ellipse 20 DA291C, 111111 0.5");
    assert_eq!(third("<c:marker/>"), OWN);
}

#[test]
fn a_markers_line_is_none_where_stated_so_and_automatic_in_its_colour() {
    let none = marker(&format!("<c:spPr>{RED}<a:ln><a:noFill/></a:ln></c:spPr>"));
    assert_eq!(third(&none), "ellipse 12 DA291C, none");
    let width = marker(&format!(r#"<c:spPr>{RED}<a:ln w="38100"/></c:spPr>"#));
    assert_eq!(third(&width), "ellipse 12 DA291C, 111111 3");
}

#[test]
fn a_marker_is_left_out_or_shown_at_one_point() {
    // none on a series with markers
    let hidden = laid(
        "lineChart",
        false,
        &format!("{SERIES}{MARKER}{}", point(2, NO_MARKER, "")),
    );
    assert_eq!(markers(&hidden), vec![OWN; 4]);
    // a named one on a series without
    let red = format!("<c:spPr>{RED}<a:ln><a:noFill/></a:ln></c:spPr>");
    let shown = marker(&format!(r#"<c:symbol val="circle"/><c:size val="20"/>{red}"#));
    let shown = laid(
        "lineChart",
        false,
        &format!("{SERIES}{NO_MARKER}{}", point(2, &shown, "")),
    );
    assert_eq!(markers(&shown), ["ellipse 20 DA291C, none"]);
    // which one that names no symbol stays without
    let unnamed = marker(&format!(r#"<c:size val="20"/>{red}"#));
    let unnamed = laid(
        "lineChart",
        false,
        &format!("{SERIES}{NO_MARKER}{}", point(2, &unnamed, "")),
    );
    assert!(markers(&unnamed).is_empty());
}

#[test]
fn every_chart_with_markers_draws_a_points_own() {
    let own = marker(&format!(
        r#"<c:symbol val="circle"/><c:size val="20"/><c:spPr>{RED}<a:ln><a:noFill/></a:ln></c:spPr>"#
    ));
    for kind in ["lineChart", "scatterChart", "radarChart"] {
        for rules in [&POWERPOINT, &WORD] {
            let xml = chart(kind, false, &format!("{SERIES}{MARKER}{}", point(2, &own, "")));
            let found = markers(&laid_by(&xml, rules));
            let red = found.iter().filter(|m| *m == "ellipse 20 DA291C, none").count();
            assert_eq!((found.len(), red), (5, 1), "{kind} {}: {found:?}", rules.name);
        }
    }
}

#[test]
fn a_points_line_is_the_one_that_ends_at_it() {
    let parts = |shape: &str| format!("{SERIES}{MARKER}{}", point(2, "", shape));
    for kind in ["lineChart", "scatterChart"] {
        let drawn = laid(kind, false, &parts(GREEN_LINE));
        // its own under the series', the series' whole on both sides of it
        let expected = [("00A651 4.5", 1), ("ED8B00 2", 1), ("ED8B00 2", 2)];
        assert_eq!(stretches(&drawn), expected.map(|(l, n)| (l.to_owned(), n)), "{kind}");
        assert_eq!(
            markers(&drawn),
            vec![OWN; 5],
            "a point's c:spPr leaves its marker as it is"
        );
    }
    let third = |shape: &str| stretches(&laid("lineChart", false, &parts(shape)));
    // no line stated: automatic, 1.5 pt; a width alone in the automatic colour; none: a gap
    assert_eq!(third(&format!("<c:spPr>{RED}</c:spPr>"))[0].0, "111111 1.5");
    assert_eq!(third(r#"<c:spPr><a:ln w="76200"/></c:spPr>"#)[0].0, "111111 6");
    let gap = third("<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>");
    assert_eq!(gap, [("ED8B00 2".to_owned(), 1), ("ED8B00 2".to_owned(), 2)]);
    // the series' look again: one line, as without the point
    assert_eq!(third(SERIES), [("ED8B00 2".to_owned(), 4)]);
}

#[test]
fn a_radars_first_point_closes_the_ring() {
    let first = laid(
        "radarChart",
        false,
        &format!("{SERIES}{MARKER}{}", point(0, "", GREEN_LINE)),
    );
    // after the web's own lines
    let first = stretches(&first).split_off(10);
    assert_eq!(first, [("00A651 4.5".to_owned(), 1), ("ED8B00 2".to_owned(), 4)]);
    // on a line there is none to it
    let line = laid(
        "lineChart",
        false,
        &format!("{SERIES}{MARKER}{}", point(0, "", GREEN_LINE)),
    );
    assert_eq!(stretches(&line), [("ED8B00 2".to_owned(), 4)]);
}

#[test]
fn a_smooth_lines_stretches_keep_its_course() {
    let smooth = |own: &str| {
        let xml = chart("lineChart", false, &format!("{SERIES}{MARKER}{own}"));
        laid_by(
            &xml.replace(r#"<c:smooth val="0"/>"#, r#"<c:smooth val="1"/>"#),
            &POWERPOINT,
        )
    };
    // each curve's last control point and end, off the page's left top
    let ends = |laid: &Laid| {
        let mut found: Vec<[String; 2]> = Vec::new();
        for shape in shapes(laid) {
            let Geometry::Custom(paths) = &shape.geometry else {
                continue;
            };
            let t = shape.transform;
            for curve in paths.iter().flat_map(|p| p.commands.split('C').skip(1)) {
                let n: Vec<f64> = curve.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                let place = |at: usize, from: f64| format!("{:.2}", n[at] + from / EMU);
                found.push([place(2, t.offset_x), place(3, t.offset_y)]);
            }
        }
        found.sort_unstable();
        found
    };
    let (whole, parted) = (smooth(""), smooth(&point(2, "", GREEN_LINE)));
    assert_eq!(stretches(&parted).len(), 3);
    assert_eq!(ends(&whole).len(), 4);
    assert_eq!(ends(&whole), ends(&parted));
}

#[test]
fn a_lone_varied_series_takes_the_accents_point_by_point() {
    for kind in ["lineChart", "scatterChart"] {
        let drawn = laid(kind, true, BARE_CIRCLE);
        let expected: Vec<String> = (1..=5)
            .map(|n| format!("ellipse 12 {n}{n}{n}{n}{n}{n}, {n}{n}{n}{n}{n}{n} 0.5"))
            .collect();
        assert_eq!(markers(&drawn), expected, "{kind}");
        let lines: Vec<String> = stretches(&drawn).into_iter().map(|(l, _)| l).collect();
        assert_eq!(
            lines,
            ["222222 1.5", "333333 1.5", "444444 1.5", "555555 1.5"],
            "{kind}"
        );
    }
    // nothing stated: the symbols in turn too
    let symbols: Vec<String> = markers(&laid("lineChart", true, ""))
        .iter()
        .map(|m| m.split(' ').next().unwrap_or("").to_owned())
        .collect();
    assert_eq!(symbols, ["diamond", "rect", "triangle", "mathMultiply", "star5"]);
    // what the series states, every point has
    let stated = laid("lineChart", true, &format!("{SERIES}{MARKER}"));
    assert_eq!(markers(&stated), vec![OWN; 5]);
    assert_eq!(stretches(&stated), [("ED8B00 2".to_owned(), 4)]);
    // a point's own, and what it leaves out in the point's accent
    let own = point(
        2,
        &marker(&format!("<c:spPr>{RED}</c:spPr>")),
        r#"<c:spPr><a:ln w="76200"/></c:spPr>"#,
    );
    let own = laid("lineChart", true, &format!("{BARE_CIRCLE}{own}"));
    assert_eq!(markers(&own)[2], "ellipse 12 DA291C, 333333 0.5");
    assert!(stretches(&own).contains(&("333333 6".to_owned(), 1)));
}

#[test]
fn a_lone_series_varies_unless_its_chart_says_not() {
    let unstated = |by: &ChartRules, xml: &str| laid_by(&xml.replace(r#"<c:varyColors val="0"/>"#, ""), by);
    for by in [&POWERPOINT, &WORD] {
        for kind in ["lineChart", "scatterChart", "radarChart"] {
            let one = chart(kind, false, BARE_CIRCLE);
            let mut varied = markers(&unstated(by, &one));
            varied.sort();
            let accents = ["111111", "222222", "333333", "444444", "555555"];
            assert_eq!(varied, accents.map(|a| format!("ellipse 12 {a}, {a} 0.5")), "{kind}");
            // two series: each its own accent
            let (from, to) = (one.find("<c:ser>").unwrap(), one.find("</c:ser>").unwrap() + 8);
            let second = one[from..to].replace(r#"idx val="0"/><c:order"#, r#"idx val="1"/><c:order"#);
            let two = format!("{}{second}{}", &one[..to], &one[to..]);
            let mut two = markers(&unstated(by, &two));
            two.sort();
            assert_eq!(two[..5], ["ellipse 12 111111, 111111 0.5"; 5], "{kind}");
            assert_eq!(two[5..], ["ellipse 12 222222, 222222 0.5"; 5], "{kind}");
        }
    }
    assert_eq!(
        markers(&laid("radarChart", false, BARE_CIRCLE)),
        ["ellipse 12 111111, 111111 0.5"; 5]
    );
    // a line with bars beside it, though its plot says to vary
    let line = chart("lineChart", true, BARE_CIRCLE);
    let bars = r#"<c:barChart><c:barDir val="col"/><c:varyColors val="0"/><c:ser><c:idx val="1"/><c:order val="1"/><c:spPr><a:solidFill><a:srgbClr val="CCCCCC"/></a:solidFill></c:spPr><c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>2</c:v></c:pt></c:numLit></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart>"#;
    let combined = laid_by(
        &line.replace("<c:lineChart>", &format!("{bars}<c:lineChart>")),
        &POWERPOINT,
    );
    let combined: Vec<String> = markers(&combined)
        .into_iter()
        .filter(|m| m.starts_with("ellipse"))
        .collect();
    assert_eq!(combined, ["ellipse 12 111111, 111111 0.5"; 5]);
}

#[test]
fn a_line_without_a_width_has_the_automatic_one() {
    let plain = |colour: &str| format!(r#"<a:ln><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill></a:ln>"#);
    let series = format!("<c:spPr>{}</c:spPr>", plain("ED8B00"));
    let round = marker(&format!(
        r#"<c:symbol val="circle"/><c:size val="12"/><c:spPr>{RED}{}</c:spPr>"#,
        plain("0000FF")
    ));
    let own = point(2, "", &format!("<c:spPr>{}</c:spPr>", plain("00A651")));
    let drawn = laid("lineChart", false, &format!("{series}{round}{own}"));
    let mut lines = stretches(&drawn);
    lines.dedup_by(|a, b| a.0 == b.0);
    let lines: Vec<&str> = lines.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(lines, ["00A651 1.5", "ED8B00 1.5"]);
    assert_eq!(markers(&drawn), ["ellipse 12 DA291C, 0000FF 0.5"; 5]);
}

#[test]
fn an_automatic_marker_is_the_accent_whatever_the_lines_colour() {
    let drawn = laid("lineChart", false, &format!("{SERIES}{BARE_CIRCLE}"));
    assert_eq!(markers(&drawn), vec!["ellipse 12 111111, 111111 0.5"; 5]);
    let none = marker(&format!(
        r#"<c:symbol val="circle"/><c:size val="12"/><c:spPr>{RED}<a:ln><a:noFill/></a:ln></c:spPr>"#
    ));
    let drawn = laid("lineChart", false, &format!("{SERIES}{none}"));
    assert_eq!(markers(&drawn), vec!["ellipse 12 DA291C, none"; 5]);
}

/// Each label's box, by point.
fn label_boxes(laid: &Laid) -> Vec<[f64; 4]> {
    let mut found: Vec<[f64; 4]> = shapes(laid)
        .filter(|s| s.text.is_some())
        .map(|s| {
            let t = s.transform;
            let (x, y) = (t.offset_x / EMU, t.offset_y / EMU);
            [x, y, x + t.extent_width / EMU, y + t.extent_height / EMU]
        })
        .collect();
    found.sort_by(|a, b| (a[0] + a[2]).total_cmp(&(b[0] + b[2])));
    found
}

fn labelled(kind: &str, position: &str, own: &str) -> Laid {
    let position = if position.is_empty() {
        String::new()
    } else {
        format!(r#"<c:dLblPos val="{position}"/>"#)
    };
    let labels = format!(
        r#"<c:dLbls>{position}<c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#
    );
    laid(kind, false, &format!("{SERIES}{MARKER}{own}{labels}"))
}

#[test]
fn a_label_stands_off_its_own_points_marker() {
    let big = point(2, &marker(r#"<c:symbol val="circle"/><c:size val="36"/>"#), "");
    // 12 pt further out: half of 36 less half of 12
    for kind in ["lineChart", "scatterChart"] {
        let (before, after) = (
            label_boxes(&labelled(kind, "", "")),
            label_boxes(&labelled(kind, "", &big)),
        );
        assert_eq!(before.len(), 5);
        assert!(
            (after[2][0] - before[2][0] - 12.0).abs() < 0.01,
            "{kind}: {before:?} {after:?}"
        );
        assert_eq!((before[0], before[4]), (after[0], after[4]));
    }
    // a radar's labels stand off the series' marker
    let radar = |own: &str| label_boxes(&labelled("radarChart", "", own));
    assert_eq!(radar(""), radar(&big));
}

#[test]
fn a_line_charts_label_stands_on_the_side_it_states() {
    // the second point's label against its marker's centre, half its size 6 pt
    let place = |kind: &str, position: &str, own: &str| {
        let laid = labelled(kind, position, own);
        let marks: Vec<[f64; 4]> = shapes(&laid)
            .filter(|s| hex(s.fill.as_ref()) == "ED8B00")
            .map(|s| {
                let t = s.transform;
                let (x, y) = (t.offset_x / EMU, t.offset_y / EMU);
                [x, y, x + t.extent_width / EMU, y + t.extent_height / EMU]
            })
            .collect();
        (label_boxes(&laid)[1], marks[1])
    };
    let middle = |b: [f64; 4]| ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    for kind in ["lineChart", "scatterChart"] {
        let (label, mark) = place(kind, "t", "");
        assert!(
            (middle(label).0 - middle(mark).0).abs() < 0.01 && middle(label).1 < mark[1],
            "{kind} t"
        );
        let (label, mark) = place(kind, "b", "");
        assert!(
            (middle(label).0 - middle(mark).0).abs() < 0.01 && middle(label).1 > mark[3],
            "{kind} b"
        );
        let (label, mark) = place(kind, "ctr", "");
        assert!((middle(label).0 - middle(mark).0).abs() < 0.01, "{kind} ctr");
        assert!(
            (middle(label).1 - middle(mark).1).abs() < 4.0,
            "{kind} ctr: {label:?} {mark:?}"
        );
        let (label, mark) = place(kind, "l", "");
        assert!(label[2] < mark[0], "{kind} l");
        for right in ["r", ""] {
            let (label, mark) = place(kind, right, "");
            assert!(label[0] > mark[2], "{kind} {right}");
        }
    }
    // one point's own position, the others the series'
    let own = r#"<c:dLbls><c:dLbl><c:idx val="1"/><c:dLblPos val="t"/><c:showVal val="1"/></c:dLbl><c:dLblPos val="r"/><c:showVal val="1"/></c:dLbls>"#;
    let one = label_boxes(&laid("lineChart", false, &format!("{SERIES}{MARKER}{own}")));
    let (right, top) = (place("lineChart", "r", "").0, place("lineChart", "t", "").0);
    assert_eq!(one[1], top);
    assert_ne!(one[1], right);
    assert_eq!(one[0], label_boxes(&labelled("lineChart", "r", ""))[0]);
}

/// A line without a width keeps Word's own there; PowerPoint's is three times the theme's first
/// (6350 here), without a colour too (chart-line-widths-2026-12-30).
#[test]
fn a_line_without_a_width_is_word_s_own_in_word() {
    let coloured = format!("<c:spPr><a:ln>{RED}</a:ln></c:spPr>");
    let bare = "<c:spPr><a:ln/></c:spPr>";
    let line = |style: &str, rules: &ChartRules| {
        let laid = laid_by(&chart("lineChart", false, &format!("{style}{NO_MARKER}")), rules);
        let mut lines = shapes(&laid).filter(|s| matches!(s.geometry, Geometry::Custom(_)));
        lines
            .find_map(|s| s.outline.as_ref().map(|o| o.width))
            .unwrap_or_default()
    };
    assert_eq!(
        [line("", &WORD), line(&coloured, &WORD), line(bare, &WORD)],
        [19_050.0, 19_050.0, 9_525.0]
    );
    assert_eq!(
        [
            line("", &POWERPOINT),
            line(&coloured, &POWERPOINT),
            line(bare, &POWERPOINT)
        ],
        [19_050.0; 3]
    );
}
