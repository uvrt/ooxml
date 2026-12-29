//! What an edit of a chart changes beside what its call asks, on made-up charts as other programs write
//! them. (Every action on a chart of our own: `slides_batch_replies`, `charts`.)

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{news, Seen};
use crate::EditChart;
use ooxml_chart::edit::ChartTree;
use ooxml_tools::{Done, ToolArgs};
use ooxml_xml::Element;
use serde_json::{json, Value};
use std::sync::Arc;

/// A series of three values, with `own` before them.
fn ser(at: usize, name: &str, own: &str) -> String {
    let points = "<c:ptCount val=\"3\"/><c:pt idx=\"0\"><c:v>1</c:v></c:pt>";
    format!(
        r#"<c:ser><c:idx val="{at}"/><c:order val="{at}"/><c:tx><c:strRef><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>{own}<c:cat><c:strRef><c:strCache>{points}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:numCache>{points}</c:numCache></c:numRef></c:val></c:ser>"#
    )
}

/// A plot of `kind` with `series`, its own `labels` and axes from `axis` on.
fn plot(kind: &str, series: &[String], labels: &str, axis: u8) -> String {
    let direction = if kind == "barChart" {
        r#"<c:barDir val="col"/>"#
    } else {
        ""
    };
    let (category, value) = (axis, axis + 1);
    format!(
        r#"<c:{kind}>{direction}{}{labels}<c:axId val="{category}"/><c:axId val="{value}"/></c:{kind}>"#,
        series.concat()
    )
}

fn chart(plots: &str) -> ChartTree {
    let axes = |axis: u8| {
        let (category, value) = (axis, axis + 1);
        format!(
            r#"<c:catAx><c:axId val="{category}"/><c:crossAx val="{value}"/></c:catAx><c:valAx><c:axId val="{value}"/><c:crossAx val="{category}"/></c:valAx>"#
        )
    };
    let second = if plots.contains(r#"axId val="3""#) {
        axes(3)
    } else {
        String::new()
    };
    let text = format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:plotArea>{plots}{}{second}</c:plotArea></c:chart></c:chartSpace>"#,
        axes(1)
    );
    let tree = ooxml_xml::parse(text.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    ChartTree::new(Arc::clone(tree.root()))
}

/// What the call `arguments` tells of `chart` changed by `edit`.
fn told(chart: &ChartTree, arguments: Value, edit: impl FnOnce(&mut ChartTree)) -> Value {
    let mut arguments = arguments;
    arguments["doc"] = json!("d1");
    arguments["target"] = json!("256.3");
    let given = arguments.as_object().unwrap().clone();
    let (args, _) = EditChart::accept(arguments, Some("pptx")).unwrap();
    let before: Arc<Element> = Arc::clone(chart.root());
    let mut after = chart.clone();
    edit(&mut after);
    let after = Arc::clone(after.root());
    let seen = Seen { before, after };
    Value::Object(news(&args, &given, Some(&seen), &Done::new("")).data)
}

const HASH: &dyn Fn(&[u8]) -> [u8; 32] = &ooxml_base::sha256::sha256;
const LINE: &str = r#"<c:spPr><a:ln w="28575"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill></a:ln></c:spPr>"#;
const SHOWN: &str = r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#;

/// Labels stated on the plot stay with it; a series on the second axis is drawn on the first where the
/// call does not say `secondary`.
#[test]
fn a_series_drawn_as_another_kind_tells_what_it_lost() {
    let columns = [ser(0, "North", ""), ser(1, "South", "")];
    let call = json!({"action": "set_series_type", "series": "South", "chart_type": "line"});
    let line = |chart: &mut ChartTree| {
        let made = chart.set_series_type("256.3", 1, true, false, None, HASH);
        assert_eq!(made, Ok(true));
    };
    let labelled = chart(&plot("barChart", &columns, SHOWN, 1));
    let gone = json!({"gone": {"data_labels": ["South"]}});
    assert_eq!(told(&labelled, call.clone(), line), gone);
    let plots = plot("barChart", &[ser(0, "North", "")], "", 1) + &plot("lineChart", &[ser(1, "South", LINE)], "", 3);
    let gone = json!({"gone": {"second_axis": ["South"]}});
    assert_eq!(told(&chart(&plots), call, line), gone);
    let call = json!({"action": "set_series_type", "series": "1", "chart_type": "line", "secondary": true});
    let second = told(&chart(&plot("barChart", &columns, "", 1)), call, |chart| {
        assert_eq!(chart.set_series_type("256.3", 1, true, true, None, HASH), Ok(true));
    });
    assert_eq!(second, json!({"matched": {"series 1": "South"}}));
}

/// A new series is made like the last one: on its axis, and labelled as it is.
#[test]
fn a_new_series_tells_the_axis_and_the_labels_it_took() {
    let last = ser(1, "South", &format!("{LINE}{SHOWN}"));
    let plots = plot("barChart", &[ser(0, "North", "")], "", 1) + &plot("lineChart", &[last], "", 3);
    let call = json!({"action": "add_series", "text": "East", "values": [4, 5, 6]});
    let made = told(&chart(&plots), call, |chart| {
        let values = [Some(4.0), Some(5.0), Some(6.0)];
        assert_eq!(chart.append_series(Some("East"), &values, "chart1.xml", HASH), Ok(()));
    });
    assert_eq!(made, json!({"second_axis": ["East"], "data_labels": ["East"]}));
}
