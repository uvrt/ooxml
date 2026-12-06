//! Geometry from made-up layout definitions and data models, measured by a measure with
//! fixed advances, against the rules [`super::geometry`] states as PowerPoint 16.106's.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::constraints::{constraints, rules, Op, Relation};
use super::{geometry, presentation, DataModel, Geometry, LayoutDef, Measuring};
use ooxml_text::{DrawingMeasure, Faces};

const NS: &str = r#"xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// Every character half an em wide, a 1.2 em line box.
struct Even;

impl DrawingMeasure for Even {
    fn width(&self, text: &str, size_pt: f64, _bold: bool, _faces: Faces<'_>) -> f64 {
        text.chars().count() as f64 * size_pt * 0.5 * 96.0 / 72.0
    }
    fn kern_between(&self, _: &str, _: &str, _: f64, _: bool, _: Faces<'_>) -> f64 {
        0.0
    }
    fn line_height_ratio(&self, _faces: Faces<'_>) -> f64 {
        1.2
    }
    fn ascender_ratio(&self, _faces: Faces<'_>) -> f64 {
        1.0
    }
    fn line_box(&self, _text: &str, _faces: Faces<'_>) -> Option<f64> {
        Some(1.2)
    }
}

fn parse(xml: &str) -> ooxml_xml::Tree {
    ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// A data model of top-level nodes, each with its paragraphs.
fn model(nodes: &[&[&str]]) -> String {
    let mut points = String::from(r#"<dgm:pt modelId="d" type="doc"/>"#);
    let mut cxns = String::new();
    for (n, paragraphs) in nodes.iter().enumerate() {
        let text: String = paragraphs
            .iter()
            .map(|p| format!("<a:p><a:r><a:t>{p}</a:t></a:r></a:p>"))
            .collect();
        points += &format!(
            r#"<dgm:pt modelId="n{n}"><dgm:t><a:bodyPr/>{text}</dgm:t></dgm:pt><dgm:pt modelId="p{n}" type="parTrans" cxnId="c{n}"/><dgm:pt modelId="s{n}" type="sibTrans" cxnId="c{n}"/>"#
        );
        cxns += &format!(
            r#"<dgm:cxn modelId="c{n}" srcId="d" destId="n{n}" srcOrd="{n}" destOrd="0" parTransId="p{n}" sibTransId="s{n}"/>"#
        );
    }
    format!(r#"<dgm:dataModel {NS}><dgm:ptLst>{points}</dgm:ptLst><dgm:cxnLst>{cxns}</dgm:cxnLst></dgm:dataModel>"#)
}

/// A root `lin` from the top over one `tx` node per data node: `constraints` on the root,
/// `own` (constraints and rules) on the text node.
fn layout(constraints: &str, own: &str) -> String {
    format!(
        r#"<dgm:layoutDef {NS}><dgm:layoutNode name="root"><dgm:alg type="lin"><dgm:param type="linDir" val="fromT"/><dgm:param type="vertAlign" val="t"/></dgm:alg><dgm:constrLst>{constraints}</dgm:constrLst><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="t"><dgm:alg type="tx"/><dgm:shape type="rect"/><dgm:presOf axis="self"/>{own}</dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#
    )
}

const NO_MARGINS: &str =
    r#"<dgm:constr type="tMarg"/><dgm:constr type="bMarg"/><dgm:constr type="lMarg"/><dgm:constr type="rMarg"/>"#;

/// The geometry of `layout` over `data` in a 100 mm x 100 mm frame.
fn laid(layout: &str, data: &str) -> Geometry {
    let (def, data) = (parse(layout), parse(data));
    let def = LayoutDef::read(def.root()).unwrap();
    let data = DataModel::read(data.root()).unwrap();
    let made = presentation(&def, &data).unwrap();
    let m = Measuring {
        measure: &Even,
        faces: Faces::default(),
    };
    geometry(&made, &data, (3_600_000.0, 3_600_000.0), m)
}

/// The text nodes' boxes, EMU: `(y, height, font size)`.
fn texts(g: &Geometry) -> Vec<(f64, f64, f64)> {
    g.nodes
        .iter()
        .flatten()
        .filter_map(|p| Some((p.frame.y, p.frame.height, p.font_size?)))
        .collect()
}

#[test]
fn constraints_and_rules_read_as_written() {
    let list = parse(&format!(
        r#"<dgm:constrLst {NS}><dgm:constr type="h" for="ch" forName="a" refType="primFontSz" refFor="des" refForName="b" fact="0.52"/><dgm:constr type="w" for="ch" ptType="sibTrans" op="lte" val="INF"/></dgm:constrLst>"#
    ));
    let read = constraints(list.root());
    let [first, second] = read.as_slice() else {
        panic!("{read:?}")
    };
    assert_eq!(
        (first.kind.as_str(), first.target.relation, first.target.name.as_deref()),
        ("h", Relation::Children, Some("a"))
    );
    let (kind, from) = first.reference.as_ref().unwrap();
    assert_eq!(
        (kind.as_str(), from.relation, from.name.as_deref(), first.factor),
        ("primFontSz", Relation::Descendants, Some("b"), 0.52)
    );
    assert_eq!(
        (second.op, second.value.is_infinite(), second.reference.is_none()),
        (Op::AtMost, true, true)
    );
    let list = parse(&format!(
        r#"<dgm:ruleLst {NS}><dgm:rule type="primFontSz" val="5" fact="NaN" max="NaN"/></dgm:ruleLst>"#
    ));
    let read = rules(list.root());
    let [rule] = read.as_slice() else { panic!("{read:?}") };
    assert_eq!(
        (
            rule.kind.as_str(),
            rule.value,
            rule.factor.is_nan(),
            rule.target.relation
        ),
        ("primFontSz", 5.0, true, Relation::Itself)
    );
}

#[test]
fn a_growing_height_doubles_then_halves_five_times() {
    // Two paragraphs at 20 pt need 2 x 0.9 x 1.2 x 20 + 0.35 x 1.2 x 20 + 0.007 x 20 = 51.74 pt
    // (18.25 mm): 10 mm does not fit, 20 mm does; 15, 17.5 no, 18.75 yes, 18.125 no,
    // 18.4375 yes.
    let constraints = r#"<dgm:constr type="w" for="ch" forName="t" refType="w"/><dgm:constr type="h" for="ch" forName="t" val="10"/><dgm:constr type="primFontSz" for="ch" forName="t" val="20"/>"#;
    let own = format!(
        r#"<dgm:constrLst>{NO_MARGINS}</dgm:constrLst><dgm:ruleLst><dgm:rule type="h" val="INF"/></dgm:ruleLst>"#
    );
    let g = laid(&layout(constraints, &own), &model(&[&["One"], &["One", "Two"]]));
    let found = texts(&g);
    assert_eq!(found.len(), 2);
    assert!((found[0].1 - 360_000.0).abs() < 1e-6, "{found:?}");
    assert!((found[1].0 - 360_000.0).abs() < 1e-6, "{found:?}");
    assert!((found[1].1 - 18.4375 * 36_000.0).abs() < 1e-6, "{found:?}");
}

#[test]
fn a_font_rule_lowers_the_size_a_point_at_a_time() {
    // In 10 mm (28.35 pt), two paragraphs need 2.587 of their size: 10 pt is the largest.
    let constraints = r#"<dgm:constr type="w" for="ch" forName="t" refType="w"/><dgm:constr type="h" for="ch" forName="t" val="10"/><dgm:constr type="primFontSz" for="ch" forName="t" val="65"/>"#;
    let own = format!(
        r#"<dgm:constrLst>{NO_MARGINS}</dgm:constrLst><dgm:ruleLst><dgm:rule type="primFontSz" val="5"/></dgm:ruleLst>"#
    );
    let g = laid(&layout(constraints, &own), &model(&[&["One", "Two"]]));
    assert_eq!(texts(&g).first().map(|t| t.2), Some(10.0));
}

#[test]
fn a_stack_that_overruns_scales_by_a_multiple_of_a_4096th() {
    // Three nodes as tall as the frame: each takes floor(4096 / 3) / 4096 of it.
    let constraints = r#"<dgm:constr type="w" for="ch" forName="t" refType="w"/><dgm:constr type="h" for="ch" forName="t" refType="h"/><dgm:constr type="primFontSz" for="ch" forName="t" val="10"/>"#;
    let g = laid(&layout(constraints, ""), &model(&[&["A"], &["B"], &["C"]]));
    let expected = 1365.0 / 4096.0 * 3_600_000.0;
    let found = texts(&g);
    assert_eq!(found.len(), 3);
    for (n, (y, h, _)) in found.iter().enumerate() {
        assert!(
            (h - expected).abs() < 1e-6 && (y - n as f64 * expected).abs() < 1e-6,
            "{found:?}"
        );
    }
}
