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
/// `c:layout`, one series of `values`.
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
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{head}<c:plotArea><c:layout>{layout}</c:layout><c:barChart><c:barDir val="{direction}"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Revenue</c:v></c:pt></c:strCache></c:strRef></c:tx>{shown}<c:val><c:numRef><c:numCache><c:ptCount val="{}"/>{points}</c:numCache></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:delete val="0"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:delete val="0"/><c:crossAx val="1"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#,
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
        },
        resolve: &Plain,
        rules,
        locale: &ooxml_numfmt::Locale::default(),
        default_title: Some("Chart Title".into()),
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
    // deleted: none
    assert!(
        !one(r#"<c:title><c:overlay val="0"/></c:title><c:autoTitleDeleted val="1"/>"#)
            .iter()
            .any(|t| t == "Chart Title")
    );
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
fn a_negative_horizontal_bars_label_stands_left_of_it_in_powerpoint() {
    let xml = part(r#"<c:autoTitleDeleted val="1"/>"#, "", "bar", &[-37.0], true);
    let label_and_bar = |rules: &ChartRules| {
        let laid = laid(&xml, rules);
        let found = shapes(&laid);
        let label = found.iter().find(|(_, t)| t.as_deref() == Some("-37")).map(|(b, _)| *b);
        let bar = bars(&laid).first().copied().unwrap_or_else(|| panic!("no bar"));
        (label.unwrap_or_else(|| panic!("no label: {found:?}")), bar)
    };
    let (label, bar) = label_and_bar(&POWERPOINT);
    assert!(label[2] <= bar[0], "{label:?} {bar:?}");
    let (label, bar) = label_and_bar(&WORD);
    assert!(
        label[0] >= bar[0],
        "Word's stays as docx2svg drew it: {label:?} {bar:?}"
    );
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
