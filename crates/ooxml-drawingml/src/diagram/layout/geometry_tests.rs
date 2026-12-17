//! Geometry from made-up layout definitions and data models, measured by a measure with
//! fixed advances, against the rules [`super::geometry`] states as PowerPoint 16.106's.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::constraints::{constraints, rules, Op, Relation};
use super::{geometry, presentation, DataModel, Geometry, LayoutDef, Measuring};
use ooxml_text::{DrawingMeasure, Faces, Style};

const NS: &str = r#"xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// Every character half an em wide, a 1.2 em line box.
struct Even;

impl DrawingMeasure for Even {
    fn width(&self, text: &str, size_pt: f64, _style: Style, _faces: Faces<'_>) -> f64 {
        text.chars().count() as f64 * size_pt * 0.5 * 96.0 / 72.0
    }
    fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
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
    laid_in(layout, data, (3_600_000.0, 3_600_000.0))
}

/// The geometry of `layout` over `data` in a frame `size` (EMU).
fn laid_in(layout: &str, data: &str, size: (f64, f64)) -> Geometry {
    let (def, data) = (parse(layout), parse(data));
    let def = LayoutDef::read(def.root()).unwrap();
    let data = DataModel::read(data.root()).unwrap();
    let made = presentation(&def, &data).unwrap();
    let m = Measuring {
        measure: &Even,
        faces: Faces::default(),
    };
    geometry(&made, &data, size, m)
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

/// The `default` layout's shape: a snake of `tx` cells 0.6 as tall as wide, spaced a tenth of
/// their width by the sibling transitions.
fn snake(params: &str) -> String {
    format!(
        r#"<dgm:layoutDef {NS}><dgm:layoutNode name="diagram"><dgm:alg type="snake">{params}</dgm:alg><dgm:constrLst><dgm:constr type="w" for="ch" forName="node" refType="w"/><dgm:constr type="h" for="ch" forName="node" refType="w" refFor="ch" refForName="node" fact="0.6"/><dgm:constr type="w" for="ch" forName="sibTrans" refType="w" refFor="ch" refForName="node" fact="0.1"/><dgm:constr type="sp" refType="w" refFor="ch" refForName="sibTrans"/><dgm:constr type="primFontSz" for="ch" ptType="node" op="equ" val="65"/></dgm:constrLst><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="node"><dgm:alg type="tx"/><dgm:shape type="rect"/><dgm:presOf axis="desOrSelf" ptType="node"/><dgm:constrLst>{NO_MARGINS}</dgm:constrLst><dgm:ruleLst><dgm:rule type="primFontSz" val="5"/></dgm:ruleLst></dgm:layoutNode><dgm:forEach axis="followSib" ptType="sibTrans" cnt="1"><dgm:layoutNode name="sibTrans"><dgm:alg type="sp"/></dgm:layoutNode></dgm:forEach></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#
    )
}

/// The cells' (text nodes') boxes, EMU, rounded: `(x, y, w, h)`.
fn cells(g: &Geometry) -> Vec<(i64, i64, i64, i64)> {
    g.nodes
        .iter()
        .flatten()
        .filter(|p| p.font_size.is_some())
        .map(|p| {
            let r = |v: f64| v.round() as i64;
            (r(p.frame.x), r(p.frame.y), r(p.frame.width), r(p.frame.height))
        })
        .collect()
}

#[test]
fn a_snake_scales_its_grid_by_4096ths_and_centres_a_short_line() {
    // The fixture's frame (powerpoint-smartart.pptx): 3 nodes take two lines, scaled
    // 1476/4096 (PowerPoint's saved drawing, to the EMU); 2 nodes one line, 1950/4096.
    let frame = (7_315_200.0, 3_429_000.0);
    let near = |found: Vec<(i64, i64, i64, i64)>, saved: &[(i64, i64, i64, i64)]| {
        assert_eq!(found.len(), saved.len(), "{found:?}");
        for (a, b) in found.iter().zip(saved) {
            let off = [(a.0 - b.0), (a.1 - b.1), (a.2 - b.2), (a.3 - b.3)];
            assert!(off.iter().all(|d| d.abs() <= 1), "{found:?} against {saved:?}");
        }
    };
    let g = laid_in(&snake(""), &model(&[&["Plan"], &["Build"], &["Ship"]]), frame);
    near(
        cells(&g),
        &[
            (889_754, 1071, 2_636_043, 1_581_626),
            (3_789_402, 1071, 2_636_043, 1_581_626),
            (2_339_578, 1_846_302, 2_636_043, 1_581_626),
        ],
    );
    let g = laid_in(&snake(""), &model(&[&["Plan"], &["Ship"]]), frame);
    near(
        cells(&g),
        &[
            (892, 669_726, 3_482_578, 2_089_546),
            (3_831_728, 669_726, 3_482_578, 2_089_546),
        ],
    );
}

#[test]
fn a_snake_starts_from_its_corner_and_turns_back() {
    let params = r#"<dgm:param type="grDir" val="tR"/><dgm:param type="contDir" val="revDir"/><dgm:param type="off" val="off"/>"#;
    let g = laid_in(
        &snake(params),
        &model(&[&["A"], &["B"], &["C"]]),
        (7_315_200.0, 3_429_000.0),
    );
    let found = cells(&g);
    let [a, b, c] = found.as_slice() else {
        panic!("{found:?}")
    };
    // Right to left on the first line, then back left to right from the right edge's cell.
    assert!(a.0 > b.0 && a.1 == b.1, "{found:?}");
    assert!(c.1 > a.1 && c.0 == b.0, "{found:?}");
}

#[test]
fn text_sized_by_hand_keeps_its_size_and_is_not_fitted() {
    // Two nodes share a font size; the first, marked custT at 30 pt, overruns its 10 mm box
    // and stays 30 pt; the second is fitted alone (10 pt, as in the font rule test).
    let constraints = r#"<dgm:constr type="w" for="ch" forName="t" refType="w"/><dgm:constr type="h" for="ch" forName="t" val="10"/><dgm:constr type="primFontSz" for="ch" forName="t" op="equ" val="65"/>"#;
    let own = format!(
        r#"<dgm:constrLst>{NO_MARGINS}</dgm:constrLst><dgm:ruleLst><dgm:rule type="primFontSz" val="5"/></dgm:ruleLst>"#
    );
    let data = model(&[&["A long text sized by hand that does not fit"], &["One", "Two"]]).replacen(
        r#"<dgm:pt modelId="n0"><dgm:t><a:bodyPr/><a:p><a:r>"#,
        r#"<dgm:pt modelId="n0"><dgm:prSet custT="1"/><dgm:t><a:bodyPr/><a:p><a:r><a:rPr sz="3000"/>"#,
        1,
    );
    let g = laid(&layout(constraints, &own), &data);
    let sizes: Vec<f64> = texts(&g).iter().map(|t| t.2).collect();
    assert_eq!(sizes, [30.0, 10.0]);
}

#[test]
fn a_point_sized_by_hand_without_a_size_is_set_unfitted() {
    // A custT point whose runs state no size is set at 36 pt, neither fitted nor shrunk,
    // in a 10 mm box as in a 60 mm one (probe `unsized-25`, `unsized-60`; decision
    // custT-unsized-run-2026-12-08); its runs are written at 36 pt.
    let own = format!(
        r#"<dgm:constrLst>{NO_MARGINS}</dgm:constrLst><dgm:ruleLst><dgm:rule type="primFontSz" val="5"/></dgm:ruleLst>"#
    );
    let data = model(&[&["Plan ahead"]]).replacen(
        r#"<dgm:pt modelId="n0"><dgm:t>"#,
        r#"<dgm:pt modelId="n0"><dgm:prSet custT="1"/><dgm:t>"#,
        1,
    );
    for h in ["10", "60"] {
        let constraints = format!(
            r#"<dgm:constr type="w" for="ch" forName="t" refType="w"/><dgm:constr type="h" for="ch" forName="t" val="{h}"/><dgm:constr type="primFontSz" for="ch" forName="t" op="equ" val="65"/>"#
        );
        let g = laid(&layout(&constraints, &own), &data);
        let sizes: Vec<f64> = texts(&g).iter().map(|t| t.2).collect();
        assert_eq!(sizes, [36.0], "{h} mm");
    }
}

#[test]
fn margins_follow_the_first_size_set_by_hand() {
    // Margins from the node's own primFontSz follow the first custT paragraph's first run (10
    // pt, not the 24 after it; probe `inset-runs`); `lMarg` from the width stays; the second
    // node, not sized by hand, keeps the fitted size's margins.
    let constraints = r#"<dgm:constr type="w" for="ch" forName="t" refType="w"/><dgm:constr type="h" for="ch" forName="t" val="40"/><dgm:constr type="primFontSz" for="ch" forName="t" val="20"/>"#;
    let own = r#"<dgm:constrLst><dgm:constr type="tMarg" refType="primFontSz" fact="0.2"/><dgm:constr type="bMarg" refType="primFontSz" fact="0.2"/><dgm:constr type="lMarg" refType="w" fact="0.1"/></dgm:constrLst>"#;
    let data = model(&[&["Plan"], &["Go"]]).replacen(
        r#"<dgm:pt modelId="n0"><dgm:t><a:bodyPr/><a:p><a:r>"#,
        r#"<dgm:pt modelId="n0"><dgm:prSet custT="1"/><dgm:t><a:bodyPr/><a:p><a:r><a:rPr sz="1000"/><a:t>Plan </a:t></a:r><a:r><a:rPr sz="2400"/>"#,
        1,
    );
    let g = laid(&layout(constraints, own), &data);
    let margins: Vec<[f64; 4]> = g.nodes.iter().flatten().filter_map(|p| p.margins).collect();
    let pt = |v: f64| (v * 12_700.0).round();
    let lmarg = (100.0 * 0.1 * 12_700.0_f64).round();
    // the default margin, 0.56 of the size, on the right
    assert_eq!(
        margins.iter().map(|m| m.map(f64::round)).collect::<Vec<_>>(),
        [[lmarg, pt(2.0), pt(5.6), pt(2.0)], [lmarg, pt(4.0), pt(11.2), pt(4.0)]]
    );
}

#[test]
fn hand_set_sizes_drive_indents_and_an_empty_child_keeps_its_place() {
    // A bulleted node presenting its point's children: an empty child keeps its (empty)
    // paragraph before the one with text, and a custT child at 12 pt is indented from 12 pt
    // (9 pt: two sixteenths of an inch) with its own size kept (probe `bullet-empty`,
    // `bullet-12`).
    let def = format!(
        r#"<dgm:layoutDef {NS}><dgm:layoutNode name="root"><dgm:alg type="lin"/><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="c"><dgm:alg type="tx"><dgm:param type="stBulletLvl" val="1"/></dgm:alg><dgm:shape type="rect"/><dgm:presOf axis="des" ptType="node"/><dgm:constrLst><dgm:constr type="primFontSz" val="20"/></dgm:constrLst></dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#
    );
    let mut points = String::from(r#"<dgm:pt modelId="d" type="doc"/>"#);
    let mut cxns = String::new();
    for (n, (id, from, extra, text)) in [
        ("n", "d", "", "<a:r><a:t>Goals</a:t></a:r>"),
        ("e", "n", "", r#"<a:endParaRPr lang="en-US"/>"#),
        (
            "h",
            "n",
            r#"<dgm:prSet custT="1"/>"#,
            r#"<a:r><a:rPr sz="1200"/><a:t>Fewer</a:t></a:r>"#,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        points += &format!(
            r#"<dgm:pt modelId="{id}">{extra}<dgm:t><a:bodyPr/><a:p>{text}</a:p></dgm:t></dgm:pt><dgm:pt modelId="p{n}" type="parTrans" cxnId="x{n}"/><dgm:pt modelId="s{n}" type="sibTrans" cxnId="x{n}"/>"#
        );
        cxns += &format!(
            r#"<dgm:cxn modelId="x{n}" srcId="{from}" destId="{id}" srcOrd="{n}" destOrd="0" parTransId="p{n}" sibTransId="s{n}"/>"#
        );
    }
    let data = format!(
        r#"<dgm:dataModel {NS}><dgm:ptLst>{points}</dgm:ptLst><dgm:cxnLst>{cxns}</dgm:cxnLst></dgm:dataModel>"#
    );
    let (def, data) = (parse(&def), parse(&data));
    let layout = LayoutDef::read(def.root()).unwrap();
    let model = DataModel::read(data.root()).unwrap();
    let p = presentation(&layout, &model).unwrap();
    let m = Measuring {
        measure: &Even,
        faces: Faces::default(),
    };
    let g = geometry(&p, &model, (3_600_000.0, 3_600_000.0), m);
    let made = super::drawing(data.root(), &model, &p, &g, super::Looks::default(), &|_| None);
    let xml = String::from_utf8(made.write()).unwrap();
    let paragraphs: Vec<&str> = xml.split("<a:p>").skip(1).collect();
    assert_eq!(paragraphs.len(), 2, "{xml}");
    let first = paragraphs.first().unwrap();
    let second = paragraphs.get(1).unwrap();
    assert!(first.contains("<a:endParaRPr") && !first.contains("<a:t>"), "{first}");
    assert!(
        second.contains(r#"marL="114300""#) && second.contains(r#"defTabSz="533400""#),
        "{second}"
    );
    assert!(second.contains(r#"sz="1200""#), "{second}");
}

/// A tree: `d` → `n0` → (`n1`, `n2`), the transitions to them `p1`, `p2`.
const TREE: &str = r#"<dgm:ptLst><dgm:pt modelId="d" type="doc"/><dgm:pt modelId="n0"><dgm:t><a:p><a:r><a:t>A</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="n1"><dgm:t><a:p><a:r><a:t>B</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="n2"><dgm:t><a:p><a:r><a:t>C</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt modelId="p0" type="parTrans" cxnId="c0"/><dgm:pt modelId="s0" type="sibTrans" cxnId="c0"/><dgm:pt modelId="p1" type="parTrans" cxnId="c1"/><dgm:pt modelId="s1" type="sibTrans" cxnId="c1"/><dgm:pt modelId="p2" type="parTrans" cxnId="c2"/><dgm:pt modelId="s2" type="sibTrans" cxnId="c2"/></dgm:ptLst><dgm:cxnLst><dgm:cxn modelId="c0" srcId="d" destId="n0" srcOrd="0" destOrd="0" parTransId="p0" sibTransId="s0"/><dgm:cxn modelId="c1" srcId="n0" destId="n1" srcOrd="0" destOrd="0" parTransId="p1" sibTransId="s1"/><dgm:cxn modelId="c2" srcId="n0" destId="n2" srcOrd="1" destOrd="0" parTransId="p2" sibTransId="s2"/></dgm:cxnLst>"#;

#[test]
fn a_tree_centres_each_shape_over_its_children_and_bends_its_connectors() {
    // shapes 20 x 10 mm, 5 mm down to the children, 4 mm between them
    let layout = format!(
        r#"<dgm:layoutDef {NS}><dgm:layoutNode name="flow"><dgm:alg type="lin"><dgm:param type="linDir" val="fromT"/><dgm:param type="vertAlign" val="t"/></dgm:alg><dgm:constrLst><dgm:constr type="w" for="des" forName="s" val="20"/><dgm:constr type="h" for="des" forName="s" val="10"/><dgm:constr type="sp" for="des" val="5"/><dgm:constr type="sibSp" for="des" val="4"/></dgm:constrLst><dgm:layoutNode name="top"><dgm:alg type="hierChild"/><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="r"><dgm:alg type="hierRoot"/><dgm:layoutNode name="s"><dgm:alg type="tx"/><dgm:shape type="rect"/><dgm:presOf axis="self"/>{NO_MARGINS}</dgm:layoutNode><dgm:layoutNode name="c"><dgm:alg type="hierChild"/><dgm:forEach name="repeat" axis="ch"><dgm:forEach axis="self" ptType="parTrans"><dgm:layoutNode name="line"><dgm:alg type="conn"/><dgm:shape type="conn"/><dgm:presOf axis="self"/></dgm:layoutNode></dgm:forEach><dgm:forEach axis="self" ptType="node"><dgm:layoutNode name="r2"><dgm:alg type="hierRoot"/><dgm:layoutNode name="s"><dgm:alg type="tx"/><dgm:shape type="rect"/><dgm:presOf axis="self"/>{NO_MARGINS}</dgm:layoutNode><dgm:layoutNode name="c2"><dgm:alg type="hierChild"/><dgm:forEach ref="repeat"/></dgm:layoutNode></dgm:layoutNode></dgm:forEach></dgm:forEach></dgm:layoutNode></dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutNode></dgm:layoutDef>"#
    );
    let data = format!(r#"<dgm:dataModel {NS}>{TREE}</dgm:dataModel>"#);
    let g = laid(&layout, &data);
    let mm = 36_000.0;
    let boxes: Vec<(f64, f64)> = texts(&g).iter().map(|t| (t.0 / mm, t.1 / mm)).collect();
    let xs: Vec<f64> = g
        .nodes
        .iter()
        .flatten()
        .filter(|p| p.font_size.is_some())
        .map(|p| (p.frame.x / mm * 1e6).round() / 1e6)
        .collect();
    // the root centred over the two children, 44 mm wide, centred in the 100 mm frame
    assert_eq!(xs, [40.0, 28.0, 52.0]);
    assert_eq!(boxes, [(0.0, 10.0), (15.0, 10.0), (15.0, 10.0)]);
    let paths: Vec<_> = g
        .nodes
        .iter()
        .flatten()
        .filter_map(|p| Some((p.frame, p.path.clone()?)))
        .collect();
    let [(first, line), (_, second)] = paths.as_slice() else {
        panic!("{paths:?}")
    };
    // from the root's bottom centre (50, 10) to B's top centre (38, 15), turning half way
    assert_eq!(
        (first.x / mm, first.y / mm, first.width / mm, first.height / mm),
        (38.0, 10.0, 12.0, 5.0)
    );
    let e = |x: f64, y: f64| (x * mm, y * mm);
    assert_eq!(line, &[e(12.0, 0.0), e(12.0, 2.5), e(0.0, 2.5), e(0.0, 5.0)]);
    assert_eq!(second, &[e(0.0, 0.0), e(0.0, 2.5), e(12.0, 2.5), e(12.0, 5.0)]);
}

#[test]
fn a_composite_keeps_its_aspect_and_centres_its_content() {
    let layout = format!(
        r#"<dgm:layoutDef {NS}><dgm:layoutNode name="root"><dgm:alg type="composite"><dgm:param type="ar" val="2"/></dgm:alg><dgm:constrLst><dgm:constr type="w" for="ch" forName="t" refType="w" fact="0.2"/><dgm:constr type="h" for="ch" forName="t" val="10"/><dgm:constr type="l" for="ch" forName="t"/><dgm:constr type="t" for="ch" forName="t"/></dgm:constrLst><dgm:forEach axis="ch" ptType="node"><dgm:layoutNode name="t"><dgm:alg type="tx"/><dgm:shape type="rect"/><dgm:presOf axis="self"/>{NO_MARGINS}</dgm:layoutNode></dgm:forEach></dgm:layoutNode></dgm:layoutDef>"#
    );
    let g = laid(&layout, &model(&[&["A"]]));
    let mm = 36_000.0;
    let [t] = texts(&g)[..] else { panic!("{g:?}") };
    let x = g
        .nodes
        .iter()
        .flatten()
        .find(|p| p.font_size.is_some())
        .map(|p| p.frame.x / mm);
    // the box 100 x 50 mm, 25 mm down; its 20 x 10 mm content centred in it
    assert_eq!((x, t.0 / mm, t.1 / mm), (Some(40.0), 45.0, 10.0));
}
