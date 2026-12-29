//! What a series shows its points as, by plot, by its own marker and line and by what it
//! leaves to its plot; the format its values are shown in; its labels and its axes; and a point's
//! colour now.

use super::{
    labelled, outlined_apart, point_colour, second_axis, series_plots, series_shows, shown_as_percentages, Shows,
};
use crate::data::series_elements;
use ooxml_xml::view::child;
use ooxml_xml::Tree;

fn chart(plots: &str) -> Tree {
    let text = format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea>{plots}</c:plotArea></c:chart></c:chartSpace>"#
    );
    ooxml_xml::parse(text.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn each_plot_shows_its_points_in_its_own_way() {
    let no_line = r#"<c:spPr><a:ln><a:noFill/></a:ln></c:spPr>"#;
    let circle = r#"<c:marker><c:symbol val="circle"/></c:marker>"#;
    let none = r#"<c:marker><c:symbol val="none"/></c:marker>"#;
    let cases = [
        ("<c:barChart><c:ser/></c:barChart>".to_owned(), Shows::Filled),
        ("<c:pieChart><c:ser/></c:pieChart>".to_owned(), Shows::Filled),
        ("<c:bubbleChart><c:ser/></c:bubbleChart>".to_owned(), Shows::Filled),
        ("<c:areaChart><c:ser/></c:areaChart>".to_owned(), Shows::Area),
        ("<c:lineChart><c:ser/></c:lineChart>".to_owned(), Shows::Line),
        (
            r#"<c:lineChart><c:ser/><c:marker val="1"/></c:lineChart>"#.to_owned(),
            Shows::MarkedLine,
        ),
        (
            format!(r#"<c:lineChart><c:ser>{none}</c:ser><c:marker val="1"/></c:lineChart>"#),
            Shows::Line,
        ),
        (
            format!("<c:lineChart><c:ser>{no_line}{circle}</c:ser></c:lineChart>"),
            Shows::Markers,
        ),
        (
            "<c:scatterChart><c:ser/></c:scatterChart>".to_owned(),
            Shows::MarkedLine,
        ),
        (
            format!("<c:scatterChart><c:ser>{no_line}</c:ser></c:scatterChart>"),
            Shows::Markers,
        ),
        (
            r#"<c:radarChart><c:radarStyle val="filled"/><c:ser/></c:radarChart>"#.to_owned(),
            Shows::Area,
        ),
        (
            r#"<c:radarChart><c:radarStyle val="marker"/><c:ser/></c:radarChart>"#.to_owned(),
            Shows::MarkedLine,
        ),
    ];
    for (plot, shows) in cases {
        assert_eq!(series_shows(chart(&plot).root()), [shows], "{plot}");
    }
    let both = chart("<c:barChart><c:ser/></c:barChart><c:lineChart><c:ser/></c:lineChart>");
    assert_eq!(series_plots(both.root()), ["bar", "line"]);
}

#[test]
fn values_are_percentages_as_their_labels_or_axis_show_them() {
    let ser = |labels: &str, code: &str| {
        format!(
            "<c:barChart><c:ser>{labels}<c:val><c:numRef><c:numCache><c:formatCode>{code}</c:formatCode></c:numCache></c:numRef></c:val></c:ser><c:axId val=\"2\"/></c:barChart>"
        )
    };
    let axis = r#"<c:valAx><c:axId val="2"/><c:axPos val="l"/><c:numFmt formatCode="0%" sourceLinked="0"/></c:valAx>"#;
    let labels = |code: &str, shown: &str| {
        format!(r#"<c:dLbls><c:numFmt formatCode="{code}" sourceLinked="0"/><c:showVal val="{shown}"/></c:dLbls>"#)
    };
    let percent = |plots: String| shown_as_percentages(chart(&plots).root());
    assert_eq!(percent(ser("", "General")), [false]);
    assert_eq!(percent(ser("", "0.0%")), [true]);
    assert_eq!(percent(format!("{}{axis}", ser("", "General"))), [true]);
    assert_eq!(percent(ser(&labels("0%", "1"), "General")), [true]);
    assert_eq!(percent(ser(&labels("0%", "0"), "General")), [false], "labels not shown");
    assert_eq!(percent(format!("{}{axis}", ser(&labels("0.0", "1"), "0%"))), [false]);
}

#[test]
fn a_series_shows_labels_as_its_own_say_or_else_its_plots() {
    let labels = |part: &str, on: u8| format!(r#"<c:dLbls><c:{part} val="{on}"/></c:dLbls>"#);
    let ser = |labels: &str| format!("<c:ser>{labels}</c:ser>");
    let (shown, not) = (labels("showVal", 1), labels("showVal", 0));
    let own = [
        ser(""),
        ser(&not),
        ser(&labels("showPercent", 1)),
        ser(&labels("delete", 1)),
    ]
    .concat();
    let show = |plot: &str| labelled(chart(&format!("<c:barChart>{own}{plot}</c:barChart>")).root());
    assert_eq!(show(&shown), [true, false, true, false]);
    assert_eq!(show(&not), [false, false, true, false]);
    assert_eq!(show(""), [false, false, true, false]);
}

#[test]
fn a_series_on_other_axes_than_the_first_plots_is_on_the_second() {
    let plot = |kind: &str, axis: u8| format!(r#"<c:{kind}><c:ser/><c:axId val="{axis}"/></c:{kind}>"#);
    let second = |axis| second_axis(chart(&(plot("barChart", 1) + &plot("lineChart", axis))).root());
    assert_eq!((second(1), second(3)), (vec![false, false], vec![false, true]));
}

#[test]
fn a_points_colour_is_its_own_or_else_its_series() {
    let fill = |hex: &str| format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></c:spPr>"#);
    let tree = chart(&format!(
        r#"<c:barChart><c:ser>{}<c:dPt><c:idx val="1"/>{}</c:dPt><c:dPt><c:idx val="2"/><c:spPr/></c:dPt></c:ser></c:barChart>"#,
        fill("2e7d32"),
        fill("C62828")
    ));
    let ser = series_elements(tree.root())[0];
    let colour = |at| point_colour(ser, Shows::Filled, at);
    assert_eq!(colour(0).as_deref(), Some("2E7D32"));
    assert_eq!(colour(1).as_deref(), Some("C62828"));
    assert_eq!(colour(2), None, "a stated but empty shape is automatic");
}

#[test]
fn an_outline_of_another_colour_than_the_fill_stands_apart() {
    let apart = |line: &str| {
        let tree = chart(&format!(
            r#"<c:lineChart><c:ser><c:marker><c:symbol val="circle"/><c:spPr><a:solidFill><a:srgbClr val="2E7D32"/></a:solidFill>{line}</c:spPr></c:marker></c:ser></c:lineChart>"#
        ));
        let ser = series_elements(tree.root())[0];
        assert!(child(ser, "marker").is_some());
        outlined_apart(ser)
    };
    assert!(apart(
        r#"<a:ln><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln>"#
    ));
    assert!(apart("<a:ln><a:noFill/></a:ln>"));
    assert!(!apart(
        r#"<a:ln><a:solidFill><a:srgbClr val="2E7D32"/></a:solidFill></a:ln>"#
    ));
    assert!(!apart(""));
}
