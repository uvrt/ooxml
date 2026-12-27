//! A lying dot chart written, seen as the dot chart it stands for, and written back; and what
//! takes it apart. How PowerPoint draws one: `powerpoint/observations/chart-lying-dots.json`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::{connector, helper_columns, helper_start, lies, places_column, state, view, written, Connector, State};
use crate::data::{chart_data, is_dot, outline_summary, Point};
use crate::edit::create::{Labels, Legend, NewChart, NewKind, NewSeries, POWERPOINT_LOOK};
use crate::edit::{ChartTree, PointValue};
use ooxml_xml::{parse, Element, Tree};
use std::sync::Arc;

type Values = Vec<Vec<Option<f64>>>;

fn chart(values: &Values, connector: Option<Connector>, reversed: bool) -> Element {
    let count = values[0].len();
    let new = NewChart {
        kind: NewKind::Dot,
        labels: Labels::Text((0..count).map(|k| format!("Region {k}")).collect()),
        series: values
            .iter()
            .enumerate()
            .map(|(k, values)| NewSeries {
                name: Some(format!("Year {k}")),
                values: values.clone(),
                line: None,
                size: None,
            })
            .collect(),
        title: None,
        legend: Some(Legend::Default),
        number_format: Some("0.0".to_owned()),
        look: POWERPOINT_LOOK,
        lang: "en-US".to_owned(),
        reversed,
        gridlines: true,
        lying: true,
        connector,
    };
    new.check().unwrap();
    new.chart_space("ppt/charts/chart1.xml", "rId1", &ooxml_base::sha256::sha256)
}

fn xml(root: &Element) -> String {
    String::from_utf8(Tree::from_root(Arc::new(root.clone())).write()).unwrap()
}

/// `root` with `from` written as `to`, once.
fn changed(root: &Element, from: &str, to: &str) -> Element {
    let text = xml(root);
    assert!(text.contains(from), "{from} is not in {text}");
    let tree = parse(text.replacen(from, to, 1).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    tree.root().as_ref().clone()
}

fn two() -> Values {
    vec![vec![Some(5.0), Some(3.0), None], vec![Some(2.0), Some(7.0), None]]
}

#[test]
fn a_lying_dot_chart_is_seen_as_a_dot_chart_of_its_own_series() {
    for kind in [None, Some(Connector::Axis), Some(Connector::Range)] {
        for reversed in [true, false] {
            let root = chart(&two(), kind, reversed);
            assert_eq!(state(&root), State::Lying, "{kind:?}: {}", xml(&root));
            let seen = view(&root).unwrap();
            assert!(lies(&seen) && is_dot(&seen) && is_dot(&root));
            assert_eq!(connector(&seen), kind);
            let data = chart_data(&root).unwrap();
            assert_eq!(data.types, ["line"]);
            let names: Vec<_> = data.series.iter().map(|s| s.name.as_ref().unwrap().text()).collect();
            assert_eq!(names, ["Year 0", "Year 1"]);
            assert_eq!(data.series[1].values[1].as_ref().and_then(Point::number), Some(7.0));
            assert_eq!(data.series[0].values[2], None);
            let said = outline_summary(&root, &str::to_owned);
            assert!(
                said.starts_with("[chart: horizontal dot; series: Year 0, Year 1;"),
                "{said}"
            );
            assert!(!xml(&seen).contains("Dot position") && !xml(&seen).contains("legendEntry"));
        }
    }
}

#[test]
fn the_view_written_back_is_the_chart_it_came_from() {
    for kind in [None, Some(Connector::Axis), Some(Connector::Range)] {
        let root = chart(&two(), kind, true);
        let back = written(&view(&root).unwrap(), &root, places_column(&root).unwrap()).unwrap();
        assert_eq!(xml(&back), xml(&root), "{kind:?}");
    }
}

#[test]
fn the_range_line_and_the_places_are_formulas_beside_the_table() {
    let root = chart(&two(), Some(Connector::Range), true);
    let seen = view(&root).unwrap();
    let columns = helper_columns(&seen, places_column(&root).unwrap()).unwrap();
    let said: Vec<(u32, &str)> = columns.iter().map(|c| (c.column, c.header.1)).collect();
    assert_eq!(said, [(5, "Dot position"), (6, "Line from"), (7, "Line length")]);
    let cell = |column: usize, at: usize| {
        let cell = &columns[column].cells[at];
        (cell.row, cell.formula.as_deref().unwrap(), cell.value)
    };
    assert_eq!(cell(0, 1), (3, "(ROW()-ROW($A$2)+0.5)/ROWS($A$2:$A$4)", 0.5));
    assert_eq!(cell(1, 1), (3, "IF(COUNT(B3:C3)=0,MIN($B$2:$C$4),MIN(B3:C3))", 3.0));
    assert_eq!(cell(2, 1), (3, "MAX(B3:C3)-MIN(B3:C3)", 4.0));
    // a category without values: at the lowest of all, so that it stretches no scale
    assert_eq!((columns[1].cells[2].value, columns[2].cells[2].value), (2.0, 0.0));
}

#[test]
fn a_category_and_a_series_added_to_the_view_reach_the_dots() {
    let root = chart(&two(), Some(Connector::Axis), true);
    let hash = &ooxml_base::sha256::sha256;
    let mut tree = ChartTree::new(Arc::new(view(&root).unwrap()));
    tree.insert_category(3, Some(&PointValue::Text("New".to_owned())), &[Some(1.0), Some(2.0)])
        .unwrap();
    let four = [Some(4.0); 4];
    tree.append_series(Some("Year 2"), &four, "ppt/charts/chart1.xml", hash)
        .unwrap();
    for series in 0..3 {
        for which in [crate::edit::Which::Categories, crate::edit::Which::Values] {
            let column = if which == crate::edit::Which::Categories {
                "A"
            } else {
                ["B", "C", "D"][series]
            };
            tree.set_formula(series, which, &format!("Sheet1!${column}$2:${column}$5"));
        }
    }
    let start = helper_start(tree.root(), places_column(&root)).unwrap();
    assert_eq!(start, 6, "the third series needs the empty column");
    let after = written(tree.root(), &root, start).unwrap();
    assert_eq!(state(&after), State::Lying, "{}", xml(&after));
    let seen = view(&after).unwrap();
    assert_eq!(
        connector(&seen),
        Some(Connector::Axis),
        "the new series has its lines too"
    );
    assert_eq!(chart_data(&after).unwrap().series.len(), 3);
    assert!(xml(&after).contains("<c:v>0.125</c:v>"), "four places: {}", xml(&after));
}

#[test]
fn a_chart_taken_apart_is_what_it_is() {
    let root = chart(&two(), Some(Connector::Range), true);
    let hidden = "<c:tickLblPos val=\"none\"/>";
    let dots = {
        let text = xml(&root);
        let from = text.rfind("<c:ser>").unwrap();
        text[from..text.rfind("</c:ser>").unwrap() + 8].to_owned()
    };
    for (from, to, why) in [
        ("<c:v>Dot position</c:v>", "<c:v>Helper</c:v>", "another name"),
        (hidden, "<c:tickLblPos val=\"nextTo\"/>", "hidden is shown"),
        (dots.as_str(), "", "from the lowest to the highest"),
        ("<c:max val=\"1\"/>", "<c:max val=\"2\"/>", "another scale"),
        ("<c:v>0.5</c:v>", "<c:v>0.6</c:v>", "one to a category"),
    ] {
        let apart = changed(&root, from, to);
        let State::Broken(said) = state(&apart) else {
            panic!("{why}: {:?}", state(&apart))
        };
        assert!(said.contains(why), "{said}");
        assert_eq!(view(&apart), None);
        assert_eq!(chart_data(&apart).unwrap().types, ["bar", "scatter"]);
        assert!(!is_dot(&apart));
    }
}

#[test]
fn a_persons_own_bars_with_a_scatter_are_not_one() {
    let root = chart(&two(), None, true);
    // the bars seen and named by their own cells, the scatter on numbers of its own
    let own = xml(&root)
        .replace("Dot position", "Sales")
        .replacen("$E$2:$E$4", "$B$2:$B$4", 1);
    let tree = parse(own.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    assert_eq!(state(tree.root()), State::Other);
}

#[test]
fn one_category_and_nothing_but_blanks_still_make_one() {
    for values in [vec![vec![Some(4.0)], vec![Some(1.0)]], vec![vec![None; 2]; 2]] {
        for kind in [None, Some(Connector::Axis), Some(Connector::Range)] {
            let root = chart(&values, kind, true);
            assert_eq!(state(&root), State::Lying, "{kind:?} {values:?}");
        }
    }
}
