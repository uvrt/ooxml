//! The presentation tree from made-up data models and layout definitions shaped as the
//! built-in layouts are, against the trees PowerPoint 16.106 saves for them (see
//! [`super::presentation`]'s notes).

#![allow(clippy::unwrap_used, clippy::panic)]

use super::{presentation, saved_tree, DataModel, LayoutDef, PresTree, Presentation};

const NS: &str = r#"xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram""#;

fn parse(xml: &str) -> ooxml_xml::Tree {
    ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// A data model: `nodes` as `(id, parent)` (`d` the document point), each with its two
/// transitions, under its parent in the order given; `extra` points added.
fn model(nodes: &[(&str, &str)], extra: &str) -> String {
    let mut points = String::from(r#"<dgm:pt modelId="d" type="doc"/>"#);
    let mut cxns = String::new();
    let mut order: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (id, parent) in nodes {
        let n = order.entry(parent).or_insert(0);
        points += &format!(
            r#"<dgm:pt modelId="{id}"/><dgm:pt modelId="p{id}" type="parTrans" cxnId="c{id}"/><dgm:pt modelId="s{id}" type="sibTrans" cxnId="c{id}"/>"#
        );
        cxns += &format!(
            r#"<dgm:cxn modelId="c{id}" srcId="{parent}" destId="{id}" srcOrd="{n}" destOrd="0" parTransId="p{id}" sibTransId="s{id}"/>"#
        );
        *n += 1;
    }
    format!(
        r#"<dgm:dataModel {NS}><dgm:ptLst>{points}{extra}</dgm:ptLst><dgm:cxnLst>{cxns}</dgm:cxnLst></dgm:dataModel>"#
    )
}

/// `check` given the presentation `layout` (a root layout node) makes from `data`.
fn made(layout: &str, data: &str, check: impl FnOnce(&Presentation<'_, '_>)) {
    let (def, data) = (
        parse(&format!(r#"<dgm:layoutDef {NS}>{layout}</dgm:layoutDef>"#)),
        parse(data),
    );
    let def = LayoutDef::read(def.root()).unwrap();
    let points = DataModel::read(data.root()).unwrap();
    check(&presentation(&def, &points).unwrap());
}

/// Each node as `name@point label idx/cnt [presented#srcOrd]`, indented by depth, depth first.
fn lines(tree: &PresTree) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(0usize, 0usize)];
    while let Some((at, depth)) = stack.pop() {
        let n = &tree.nodes[at];
        let style = n
            .style
            .as_ref()
            .map_or(String::new(), |s| format!(" {} {}/{}", s.label, s.index, s.count));
        let of: Vec<String> = n.presents.iter().map(|(p, o)| format!("{p}#{o}")).collect();
        out.push(format!(
            "{}{}@{}{style} [{}]",
            "  ".repeat(depth),
            n.name,
            n.assoc,
            of.join(" ")
        ));
        stack.extend(n.children.iter().rev().map(|&c| (c, depth + 1)));
    }
    out
}

/// vList2: the last node's sibling transition is hidden, the spacer only between nodes
/// without children, a node's children presented by one text in order.
#[test]
fn a_list_presents_its_nodes_and_their_children() {
    let layout = r#"<dgm:layoutNode name="linear"><dgm:alg type="lin"/><dgm:presOf/>
        <dgm:forEach axis="ch" ptType="node">
          <dgm:layoutNode name="parentText" styleLbl="node1"><dgm:presOf axis="self"/><dgm:choose>
            <dgm:if axis="self" ptType="node" func="revPos" op="equ" val="1"><dgm:alg type="last"/></dgm:if>
            <dgm:else><dgm:alg type="tx"/></dgm:else></dgm:choose></dgm:layoutNode>
          <dgm:choose><dgm:if axis="ch" ptType="node" func="cnt" op="gte" val="1">
            <dgm:layoutNode name="childText" styleLbl="revTx"><dgm:presOf axis="des" ptType="node"/></dgm:layoutNode>
          </dgm:if><dgm:else><dgm:choose><dgm:if axis="par ch" ptType="doc node" func="cnt" op="gte" val="2">
            <dgm:forEach axis="followSib" ptType="sibTrans" cnt="1"><dgm:layoutNode name="spacer"><dgm:presOf/></dgm:layoutNode></dgm:forEach>
          </dgm:if><dgm:else/></dgm:choose></dgm:else></dgm:choose>
        </dgm:forEach></dgm:layoutNode>"#;
    let data = model(&[("a", "d"), ("b", "d"), ("b1", "b"), ("b2", "b"), ("c", "d")], "");
    made(layout, &data, |p| {
        assert_eq!(
            lines(&p.tree),
            [
                "linear@d [d#0]",
                "  parentText@a node1 0/3 [a#0]",
                "  spacer@sa []",
                "  parentText@b node1 1/3 [b#0]",
                "  childText@b revTx 0/1 [b1#0 b2#0]",
                "  parentText@c node1 2/3 [c#0]",
            ]
        );
        let algorithms: Vec<_> = p
            .resolved
            .iter()
            .filter_map(|r| r.algorithm.map(|a| a.kind.as_str()))
            .collect();
        assert_eq!(
            algorithms,
            ["lin", "tx", "tx", "last"],
            "revPos: the place from the end in the innermost forEach"
        );
    });
}

/// list1's `parentLeftMargin` (no label, before the stated `node1`) takes the label's last
/// index: 0, 0, 1; equation1's unlabelled node and transition count as stated labels do.
#[test]
fn an_unlabelled_node_takes_a_default_label() {
    let list = r#"<dgm:layoutNode name="linear"><dgm:presOf/><dgm:forEach axis="ch" ptType="node">
        <dgm:layoutNode name="parentLin"><dgm:presOf/>
          <dgm:layoutNode name="parentLeftMargin"><dgm:presOf axis="self"/></dgm:layoutNode>
          <dgm:layoutNode name="parentText" styleLbl="node1"><dgm:presOf axis="self" ptType="node"/></dgm:layoutNode>
        </dgm:layoutNode></dgm:forEach></dgm:layoutNode>"#;
    let data = model(&[("a", "d"), ("b", "d"), ("c", "d")], "");
    made(list, &data, |p| {
        let margins: Vec<String> = lines(&p.tree).into_iter().filter(|l| l.contains("Margin")).collect();
        assert_eq!(
            margins,
            [
                "    parentLeftMargin@a node1 0/3 [a#0]",
                "    parentLeftMargin@b node1 0/3 [b#0]",
                "    parentLeftMargin@c node1 1/3 [c#0]",
            ]
        );
    });
    let equation = r#"<dgm:layoutNode name="flow"><dgm:presOf/><dgm:forEach axis="ch" ptType="node">
        <dgm:layoutNode name="node"><dgm:presOf axis="desOrSelf" ptType="node"/></dgm:layoutNode>
        <dgm:forEach axis="followSib" ptType="sibTrans" cnt="1">
          <dgm:layoutNode name="sibTrans"><dgm:choose>
            <dgm:if axis="followSib" ptType="sibTrans" func="cnt" op="equ" val="0"><dgm:shape type="mathEqual"/></dgm:if>
            <dgm:else><dgm:shape type="mathPlus"/></dgm:else></dgm:choose><dgm:presOf axis="self"/></dgm:layoutNode>
        </dgm:forEach></dgm:forEach></dgm:layoutNode>"#;
    made(equation, &data, |p| {
        assert_eq!(
            lines(&p.tree)[1..],
            [
                "  node@a node1 0/3 [a#0]",
                "  sibTrans@sa sibTrans2D1 0/2 [sa#0]",
                "  node@b node1 1/3 [b#0]",
                "  sibTrans@sb sibTrans2D1 1/2 [sb#0]",
                "  node@c node1 2/3 [c#0]",
            ]
        );
        let shapes: Vec<_> = p.resolved.iter().filter_map(|r| r.shape?.kind.as_deref()).collect();
        assert_eq!(
            shapes,
            ["mathPlus", "mathEqual"],
            "the last shown transition is the last"
        );
    });
}

/// A `ref` repeats a named `forEach` down the levels, the default labels following the
/// levels (hierarchy6); labelled nodes that present nothing count one by one (target1's
/// callouts); a saved point's `presLayoutVars` overrides the layout's `dir`;
/// hierarchy's first three children of the document point are its first node's.
#[test]
fn repeats_places_and_variables() {
    let layout = r#"<dgm:layoutNode name="root"><dgm:varLst><dgm:dir/></dgm:varLst><dgm:presOf/>
        <dgm:forEach axis="ch" cnt="3"><dgm:forEach axis="self" ptType="node">
          <dgm:layoutNode name="top" styleLbl="node0"><dgm:presOf axis="self"/>
            <dgm:layoutNode name="line" styleLbl="callout"><dgm:presOf/></dgm:layoutNode>
            <dgm:layoutNode name="dot" styleLbl="callout"><dgm:presOf/></dgm:layoutNode>
            <dgm:forEach name="repeat" axis="ch">
              <dgm:forEach axis="self" ptType="parTrans" cnt="1"><dgm:layoutNode name="conn"><dgm:presOf axis="self"/></dgm:layoutNode></dgm:forEach>
              <dgm:forEach axis="self" ptType="node"><dgm:layoutNode name="item"><dgm:presOf axis="self"/>
                <dgm:choose><dgm:if func="var" arg="dir" op="equ" val="rev"><dgm:shape type="rev"/></dgm:if><dgm:else><dgm:shape type="norm"/></dgm:else></dgm:choose>
                <dgm:forEach ref="repeat"/></dgm:layoutNode></dgm:forEach>
            </dgm:forEach></dgm:layoutNode></dgm:forEach></dgm:forEach></dgm:layoutNode>"#;
    let saved = r#"<dgm:pt modelId="r" type="pres"><dgm:prSet presAssocID="d" presName="root"><dgm:presLayoutVars><dgm:dir val="rev"/></dgm:presLayoutVars></dgm:prSet></dgm:pt>"#;
    let data = model(
        &[("a", "d"), ("x", "d"), ("a1", "a"), ("a2", "a"), ("a11", "a1")],
        saved,
    );
    made(layout, &data, |p| {
        assert_eq!(
            lines(&p.tree),
            [
                "root@d [d#0]",
                "  top@a node0 0/1 [a#0]",
                "    line@a callout 0/2 []",
                "    dot@a callout 1/2 []",
                "    conn@pa1 parChTrans1D2 0/2 [pa1#0]",
                "    item@a1 node2 0/2 [a1#0]",
                "      conn@pa11 parChTrans1D3 0/1 [pa11#0]",
                "      item@a11 node3 0/1 [a11#0]",
                "    conn@pa2 parChTrans1D2 1/2 [pa2#0]",
                "    item@a2 node2 1/2 [a2#0]",
            ]
        );
        let items: Vec<_> = p
            .resolved
            .iter()
            .filter(|r| r.node.name == "item")
            .map(|r| r.shape.unwrap().kind.as_deref().unwrap())
            .collect();
        assert_eq!(items, ["rev", "rev", "rev"]);
    });
}

/// The tree a data model saved reads back in `presParOf` and `destOrd` order.
#[test]
fn a_saved_tree_reads_in_order() {
    let points = r#"<dgm:pt modelId="r" type="pres"><dgm:prSet presAssocID="d" presName="linear" presStyleCnt="0"/></dgm:pt>
        <dgm:pt modelId="t" type="pres"><dgm:prSet presAssocID="a" presName="childText" presStyleLbl="revTx" presStyleIdx="0" presStyleCnt="1"/></dgm:pt>
        <dgm:pt modelId="p" type="pres"><dgm:prSet presAssocID="a" presName="parentText" presStyleLbl="node1" presStyleIdx="0" presStyleCnt="1"/></dgm:pt>"#;
    let data = model(&[("a", "d"), ("a1", "a"), ("a2", "a")], points).replace(
        "</dgm:cxnLst>",
        r#"<dgm:cxn modelId="x1" type="presParOf" srcId="r" destId="t" srcOrd="1"/><dgm:cxn modelId="x2" type="presParOf" srcId="r" destId="p" srcOrd="0"/>
        <dgm:cxn modelId="x3" type="presOf" srcId="d" destId="r" srcOrd="0" destOrd="0"/><dgm:cxn modelId="x4" type="presOf" srcId="a" destId="p" srcOrd="0" destOrd="0"/>
        <dgm:cxn modelId="x5" type="presOf" srcId="a2" destId="t" srcOrd="0" destOrd="1"/><dgm:cxn modelId="x6" type="presOf" srcId="a1" destId="t" srcOrd="0" destOrd="0"/></dgm:cxnLst>"#,
    );
    let saved = saved_tree(parse(&data).root()).unwrap();
    assert_eq!(
        lines(&saved),
        [
            "linear@d [d#0]",
            "  parentText@a node1 0/1 [a#0]",
            "  childText@a revTx 0/1 [a1#0 a2#0]"
        ]
    );
}

/// Two presentation points whose `prSet`s are of the same XML (one node under ooxml-xml's
/// `share-all`) are still two saved points, each with its own `modelId`.
#[test]
fn equal_presentation_sets_are_two_saved_points() {
    let model = r#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:ptLst><dgm:pt modelId="0" type="doc"/><dgm:pt modelId="10" type="pres"><dgm:prSet presAssocID="0" presName="sibTrans"/></dgm:pt><dgm:pt modelId="11" type="pres"><dgm:prSet presAssocID="0" presName="sibTrans"/></dgm:pt></dgm:ptLst><dgm:cxnLst/></dgm:dataModel>"#;
    let tree = ooxml_xml::parse(model.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let list = ooxml_xml::view::child(tree.root(), "ptLst").unwrap();
    let sets: Vec<&ooxml_xml::Element> = list
        .child_elements()
        .filter_map(|pt| ooxml_xml::view::child(pt, "prSet"))
        .collect();
    assert!(std::ptr::eq(sets[0], sets[1]), "one node (share-all)");
    let data = DataModel::read(tree.root()).unwrap();
    let ids: Vec<&str> = data
        .saved("0", "sibTrans")
        .iter()
        .filter_map(|pt| ooxml_xml::view::attr(pt, "modelId"))
        .collect();
    assert_eq!(ids, ["10", "11"]);
}
