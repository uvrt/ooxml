//! PowerPoint's measured chart rules (`powerpoint/observations/chart-rules-powerpoint.json`),
//! each against Word's rules, which do not follow them: the automatic title, a manual plot
//! layout, a negative bar's label, and a chart's own colour map.

use super::{drawable_plots, lay_out, ChartInput, ChartStyle, Laid, Resolve};
use crate::rules::{ChartRules, POWERPOINT, WORD};
use ooxml_drawingml::drawable::{Colour, Element, Fill, Outline, Paragraph, ParagraphProperties, TextBody, TextRun};
use ooxml_drawingml::source;

const EMU: f64 = 12_700.0;

struct Plain;

impl Resolve for Plain {
    fn fill(&self, _: Option<&source::Fill>) -> Option<Fill> {
        None
    }

    fn outline(&self, _: Option<&source::Outline>) -> Option<Outline> {
        None
    }

    fn text(&self, _: Option<&ooxml_drawingml::text::TextBody>, text: &str, size: f64, align: &str) -> TextBody {
        TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: text.to_owned(),
                    properties: ooxml_drawingml::drawable::RunProperties {
                        font_size: Some(size),
                        ..Default::default()
                    },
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

/// A clustered bar chart part: `head` in `c:chart` before the plot area, `layout` in its
/// `c:layout`, one series of `values` in one colour, as the measured charts state.
fn part(head: &str, layout: &str, direction: &str, values: &[f64], labels: bool) -> String {
    let points: String = values
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    let shown = if labels {
        r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#
    } else {
        ""
    };
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{head}<c:plotArea><c:layout>{layout}</c:layout><c:barChart><c:barDir val="{direction}"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>{shown}<c:val><c:numRef><c:numCache><c:ptCount val="{}"/>{points}</c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:delete val="0"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:delete val="0"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#,
        values.len()
    )
}

fn laid(xml: &str, rules: &ChartRules) -> Laid {
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let chart = crate::chart_space(tree.root()).unwrap_or_else(|| panic!("no chart"));
    let plots = drawable_plots(&chart);
    let input = ChartInput {
        chart: &chart,
        plot: plots.first().copied().unwrap_or_else(|| panic!("no plot")),
        plots: plots.clone(),
        width_pt: 648.0,
        height_pt: 333.0,
        style: ChartStyle {
            font_family: Some("Calibri".into()),
            font_size: 10.0,
            colour: Colour::opaque("#000000"),
            accents: vec![Colour::opaque("#4472C4")],
            font_family_ea: None,
            office_2007: false,
            line_colour: None,
            first_line: Some(6350.0),
        },
        resolve: &Plain,
        rules,
        locale: &ooxml_numfmt::Locale::default(),
        default_title: Some("Chart Title".into()),
        office: ooxml_fonts::testing::repo_office_tables(),
    };
    lay_out(&input)
}

/// Each shape's box in points and its text, if any (a bar's: none, with a fill).
fn shapes(laid: &Laid) -> Vec<([f64; 4], Option<String>)> {
    let mut out = Vec::new();
    for element in &laid.elements {
        if let Element::Shape(shape) = element {
            let t = shape.transform;
            let text = shape.text.as_ref().map(|b| {
                b.paragraphs
                    .iter()
                    .flat_map(|p| p.runs.iter().map(|r| r.text.as_str()))
                    .collect::<String>()
            });
            if text.is_none() && shape.fill.is_none() {
                continue;
            }
            let (x, y) = (t.offset_x / EMU, t.offset_y / EMU);
            out.push(([x, y, x + t.extent_width / EMU, y + t.extent_height / EMU], text));
        }
    }
    out
}

fn bars(laid: &Laid) -> Vec<[f64; 4]> {
    shapes(laid)
        .into_iter()
        .filter(|(_, t)| t.is_none())
        .map(|(b, _)| b)
        .collect()
}

fn texts(laid: &Laid) -> Vec<String> {
    shapes(laid).into_iter().filter_map(|(_, t)| t).collect()
}

#[test]
fn powerpoint_titles_a_chart_only_as_it_was_measured_to() {
    let one = |head: &str| texts(&laid(&part(head, "", "col", &[3.0, 5.0], false), &POWERPOINT));
    // no title stated: none, as 0.3.10
    assert!(!one("").iter().any(|t| t == "Revenue"));
    // autoTitleDeleted="0": the sole series' name
    assert!(one(r#"<c:autoTitleDeleted val="0"/>"#).iter().any(|t| t == "Revenue"));
    // an empty c:title: PowerPoint's own words, not the series' name
    let empty = one(r#"<c:title><c:overlay val="0"/></c:title>"#);
    assert!(empty.iter().any(|t| t == "Chart Title"), "{empty:?}");
    assert!(!empty.iter().any(|t| t == "Revenue"));
    // autoTitleDeleted="1" takes away no title that is there
    let shown = one(r#"<c:title><c:overlay val="0"/></c:title><c:autoTitleDeleted val="1"/>"#);
    assert!(shown.iter().any(|t| t == "Chart Title"), "{shown:?}");
    assert!(!one(r#"<c:autoTitleDeleted val="1"/>"#).iter().any(|t| t == "Revenue"));
    // and "0" names an empty one after the sole series
    let named = one(r#"<c:title><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#);
    assert!(named.iter().any(|t| t == "Revenue"), "{named:?}");
}

#[test]
fn a_manual_inner_layout_places_powerpoints_plot_and_not_words() {
    let manual = r#"<c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.12"/><c:y val="0.2"/><c:w val="0.6"/><c:h val="0.6"/></c:manualLayout>"#;
    let xml = part("", manual, "col", &[3.0, 5.0], false);
    let inside = |b: &[f64; 4]| {
        b[0] >= 0.12 * 648.0 - 0.01
            && b[2] <= 0.72 * 648.0 + 0.01
            && b[1] >= 0.2 * 333.0 - 0.01
            && b[3] <= 0.8 * 333.0 + 0.01
    };
    let placed = bars(&laid(&xml, &POWERPOINT));
    assert!(!placed.is_empty() && placed.iter().all(inside), "{placed:?}");
    // the bars stand on the placed plot's bottom
    assert!(placed.iter().all(|b| (b[3] - 0.8 * 333.0).abs() < 0.01), "{placed:?}");
    assert!(!bars(&laid(&xml, &WORD)).iter().all(inside));
}

#[test]
fn a_negative_horizontal_bars_label_stands_left_of_it() {
    let xml = part(r#"<c:autoTitleDeleted val="1"/>"#, "", "bar", &[-37.0], true);
    let label_and_bar = |rules: &ChartRules| {
        let laid = laid(&xml, rules);
        let found = shapes(&laid);
        let label = found.iter().find(|(_, t)| t.as_deref() == Some("-37")).map(|(b, _)| *b);
        // (the bar, not Word's white chart and plot behind it)
        let bar = bars(&laid).pop().unwrap_or_else(|| panic!("no bar"));
        (label.unwrap_or_else(|| panic!("no label: {found:?}")), bar)
    };
    let (label, bar) = label_and_bar(&POWERPOINT);
    assert!(label[2] <= bar[0], "{label:?} {bar:?}");
    let (label, bar) = label_and_bar(&WORD);
    assert!(label[2] <= bar[0], "Word's too: {label:?} {bar:?}");
}

#[test]
fn a_charts_colour_map_is_read_from_its_own_attributes() {
    let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:clrMapOvr bg1="dk1" tx1="lt1"/><c:chart/></c:chartSpace>"#;
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e:?}"));
    let chart = crate::chart_space(tree.root()).unwrap_or_else(|| panic!("no chart"));
    assert_eq!(
        chart.color_map_override,
        Some(vec![("bg1".into(), "dk1".into()), ("tx1".into(), "lt1".into())])
    );
}

/// `xml` with `insert` put before the first `marker`.
fn with(xml: &str, marker: &str, insert: &str) -> String {
    xml.replacen(marker, &format!("{insert}{marker}"), 1)
}

/// The box of the shape whose text is `text`.
fn text_box(laid: &Laid, text: &str) -> [f64; 4] {
    let found = shapes(laid);
    found
        .iter()
        .find(|(_, t)| t.as_deref() == Some(text))
        .map(|(b, _)| *b)
        .unwrap_or_else(|| panic!("no {text}: {found:?}"))
}

const MANUAL_INNER: &str = r#"<c:manualLayout><c:layoutTarget val="inner"/><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.2"/><c:y val="0.1"/><c:w val="0.6"/><c:h val="0.5"/></c:manualLayout>"#;

#[test]
fn negative_bars_put_their_category_labels_beside_the_axis() {
    let xml = part(r#"<c:autoTitleDeleted val="1"/>"#, "", "bar", &[-37.0, -20.0], false);
    let (powerpoint, word) = (laid(&xml, &POWERPOINT), laid(&xml, &WORD));
    // the bars, not the chart's or the plot's own fill
    let marks = |laid: &Laid| {
        bars(laid)
            .into_iter()
            .filter(|b| b[3] - b[1] < 100.0)
            .collect::<Vec<_>>()
    };
    let right = |laid: &Laid| marks(laid).iter().map(|b| b[2]).fold(f64::NEG_INFINITY, f64::max);
    // at the right, beside the axis (the bars' common end), inside the plot
    for laid in [&powerpoint, &word] {
        let label = text_box(laid, "1");
        assert!(label[2] <= right(laid) && label[2] > right(laid) - 20.0, "{label:?}");
    }
}

#[test]
fn powerpoints_horizontal_value_labels_overhang_the_plot_beside_a_right_legend() {
    let legend = r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>"#;
    let xml = with(&part("", "", "bar", &[37.0, 20.0], false), "</c:chart>", legend);
    let right = |rules: &ChartRules| {
        bars(&laid(&xml, rules))
            .iter()
            .map(|b| b[2])
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let legend_left = |rules: &ChartRules| text_box(&laid(&xml, rules), "Revenue")[0];
    // the plot's right end leaves half the last label ("40") before the legend, which stays put
    let gap = |rules: &ChartRules| legend_left(rules) - right(rules);
    assert!(
        gap(&POWERPOINT) > gap(&WORD) + 3.0,
        "{} {}",
        gap(&POWERPOINT),
        gap(&WORD)
    );
}

#[test]
fn a_manual_legend_layout_places_powerpoints_legend_and_not_words() {
    let legend = r#"<c:legend><c:legendPos val="b"/><c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.5"/><c:y val="0.85"/><c:w val="0.4"/><c:h val="0.1"/></c:manualLayout></c:layout><c:overlay val="0"/></c:legend>"#;
    let xml = with(&part("", "", "col", &[3.0, 5.0], false), "</c:chart>", legend);
    let place = |rules: &ChartRules| {
        let b = text_box(&laid(&xml, rules), "Revenue");
        (b[0], (b[1] + b[3]) / 2.0)
    };
    // in its box: x from 0.5 to 0.9 of the width, y from 0.85 to 0.95 of the height
    let (x, y) = place(&POWERPOINT);
    assert!(x > 0.5 * 648.0 && x < 0.9 * 648.0, "{x}");
    assert!((y - 0.9 * 333.0).abs() < 4.0, "{y}");
    assert!(
        place(&WORD).0 < 0.5 * 648.0,
        "Word's legend is centred across the frame"
    );
}

#[test]
fn a_manual_layouts_side_legend_and_axis_title_stand_where_powerpoint_puts_them() {
    let legend = r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>"#;
    let title = r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Visits</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#;
    let xml = with(&part("", MANUAL_INNER, "col", &[3.0, 5.0], false), "</c:chart>", legend);
    let xml = with(
        &xml,
        r#"<c:delete val="0"/><c:crossAx val="1"/>"#,
        &title.replace("<c:title>", "<c:axPos val=\"l\"/><c:title>"),
    );
    let powerpoint = laid(&xml, &POWERPOINT);
    // the legend stays at the frame's right, where the automatic layout puts it
    assert!(text_box(&powerpoint, "Revenue")[0] > 0.85 * 648.0);
    // the title stands just left of the plot's value labels, not at the frame's left edge
    let title = text_box(&powerpoint, "Visits");
    let centre = (title[0] + title[2]) / 2.0;
    assert!(centre > 0.2 * 648.0 - 70.0 && centre < 0.2 * 648.0 - 20.0, "{title:?}");
}
