//! Owns: a SmartArt layout definition (`dgm:layoutDef`, ppt/diagrams/layoutN.xml) read as data:
//! its layout nodes with their variables, algorithms, shapes and `presOf`, and the `forEach`
//! and `choose`/`if`/`else` that repeat and select them, in document order, with their
//! constraints and rules ([`super::constraints`]).
//!
//! Must not: walk a data model, choose a branch or lay anything out ([`super::presentation`]).

use super::constraints::{constraints, rules, Constraint, Rule};
use ooxml_xml::view::{attr, attr_num, elements, local};
use ooxml_xml::Element;
use std::collections::HashMap;

/// A layout definition: its id and its root layout node.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutDef {
    /// Its `uniqueId` (`urn:microsoft.com/office/officeart/2005/8/layout/vList2`).
    pub unique_id: Option<String>,
    /// The root layout node, which presents the document point.
    pub root: LayoutNode,
}

/// One `dgm:layoutNode`.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutNode {
    /// Its `name`: the presentation points' `presName`.
    pub name: String,
    /// Its `styleLbl`, the style label its shapes take colours and styles by.
    pub style_label: Option<String>,
    /// Its variables (`varLst`), each with its stated value (`None`: the variable's default).
    pub variables: Vec<(String, Option<String>)>,
    /// What it holds, in document order.
    pub body: Vec<Atom>,
}

/// What a layout node, a `forEach` or a branch holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Atom {
    /// `dgm:alg`.
    Algorithm(Algorithm),
    /// `dgm:shape`.
    Shape(ShapeDef),
    /// `dgm:presOf`: the data points the node presents (no step: none).
    PresentationOf(Iteration),
    /// A nested `dgm:layoutNode`.
    Node(LayoutNode),
    /// `dgm:forEach`.
    ForEach(ForEach),
    /// `dgm:choose`.
    Choose(Choose),
    /// `dgm:constrLst`.
    Constraints(Vec<Constraint>),
    /// `dgm:ruleLst`.
    Rules(Vec<Rule>),
}

/// `dgm:alg`: the algorithm's type and its parameters, as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Algorithm {
    /// `type`: `lin`, `snake`, `tx`, `sp`, `composite`, `hierRoot` ...
    pub kind: String,
    /// The `dgm:param`s, `(type, val)` in order.
    pub params: Vec<(String, String)>,
}

/// `dgm:shape`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeDef {
    /// `type`: a preset geometry, `conn`, or none (no shape is drawn).
    pub kind: Option<String>,
    /// `rot`, in degrees.
    pub rotation: f64,
    /// `zOrderOff`.
    pub z_order_offset: i64,
    /// `hideGeom`.
    pub hide_geometry: bool,
    /// `lkTxEntry`.
    pub lock_text_entry: bool,
    /// `blipPhldr`.
    pub picture_placeholder: bool,
    /// The `dgm:adj`s, `(idx, val)`.
    pub adjustments: Vec<(i64, f64)>,
}

/// `dgm:forEach`: its body repeated for each point its iteration selects.
#[derive(Debug, Clone, PartialEq)]
pub struct ForEach {
    /// `name`, which a `ref` names.
    pub name: Option<String>,
    /// `ref`: the `forEach` whose iteration and body this one repeats.
    pub reference: Option<String>,
    /// The points it iterates.
    pub iteration: Iteration,
    /// What each repetition holds.
    pub body: Vec<Atom>,
}

/// `dgm:choose`: its first `if` that holds, else its `else`.
#[derive(Debug, Clone, PartialEq)]
pub struct Choose {
    /// The `dgm:if`s, in order.
    pub branches: Vec<Condition>,
    /// The `dgm:else`'s body.
    pub otherwise: Vec<Atom>,
}

/// `dgm:if`: a function of the points its iteration selects, compared with a value.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    /// The points the function looks at.
    pub iteration: Iteration,
    /// `func`: `cnt`, `pos`, `revPos`, `posEven`, `posOdd`, `var`, `depth`, `maxDepth`.
    pub function: String,
    /// `arg`: the variable `var` reads.
    pub argument: Option<String>,
    /// `op`: `equ`, `neq`, `gt`, `lt`, `gte`, `lte`.
    pub operator: String,
    /// `val`.
    pub value: String,
    /// What holds when the condition does.
    pub body: Vec<Atom>,
}

/// An iteration over a data model (`axis`, `ptType`, `hideLastTrans`, `st`, `cnt`, `step`):
/// one step per listed axis, each from the points the step before gave.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Iteration {
    /// The steps, in order.
    pub steps: Vec<Step>,
}

/// One step of an iteration.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// The axis walked from each point.
    pub axis: Axis,
    /// The kind of point kept.
    pub point_type: PointFilter,
    /// Whether a list's last sibling transition is left out.
    pub hide_last_transition: bool,
    /// The first point kept, from 1 (negative: from the end).
    pub start: i64,
    /// How many points are kept (0: all).
    pub count: usize,
    /// Every `step`-th point is kept (negative: backwards).
    pub step: i64,
}

/// An axis of the data tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// `none`.
    None,
    /// `self`.
    Itself,
    /// `ch`.
    Children,
    /// `des`.
    Descendants,
    /// `desOrSelf`.
    DescendantsOrSelf,
    /// `par`.
    Parent,
    /// `ancst`.
    Ancestors,
    /// `ancstOrSelf`.
    AncestorsOrSelf,
    /// `followSib`.
    FollowingSiblings,
    /// `precedSib`.
    PrecedingSiblings,
    /// `follow`.
    Following,
    /// `preced`.
    Preceding,
    /// `root`.
    Root,
}

/// The kind of data point a step keeps (`ptType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointFilter {
    /// `all`.
    All,
    /// `doc`.
    Document,
    /// `node`.
    Node,
    /// `norm`: a node that is not an assistant.
    Normal,
    /// `nonNorm`.
    NonNormal,
    /// `asst`.
    Assistant,
    /// `nonAsst`.
    NonAssistant,
    /// `parTrans`.
    ParentTransition,
    /// `sibTrans`.
    SiblingTransition,
    /// `pres`.
    Presentation,
}

/// A part that is not a layout definition, or one without a root layout node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a diagram layout definition with a root layout node")]
pub struct NotALayout;

impl LayoutDef {
    /// The layout definition `root` (`dgm:layoutDef`).
    ///
    /// # Errors
    /// [`NotALayout`] where `root` is not one, or holds no layout node.
    pub fn read(root: &Element) -> Result<Self, NotALayout> {
        if local(root) != "layoutDef" {
            return Err(NotALayout);
        }
        let node = elements(root).find(|e| local(e) == "layoutNode").ok_or(NotALayout)?;
        Ok(Self {
            unique_id: attr(root, "uniqueId").map(str::to_owned),
            root: layout_node(node),
        })
    }

    /// Every named `forEach`, which a `ref` repeats (the first of a name).
    #[must_use]
    pub fn named_for_eaches(&self) -> HashMap<&str, &ForEach> {
        fn walk<'d>(body: &'d [Atom], out: &mut HashMap<&'d str, &'d ForEach>) {
            for atom in body {
                match atom {
                    Atom::Node(node) => walk(&node.body, out),
                    Atom::ForEach(each) => {
                        if let Some(name) = &each.name {
                            out.entry(name).or_insert(each);
                        }
                        walk(&each.body, out);
                    }
                    Atom::Choose(choose) => {
                        for branch in &choose.branches {
                            walk(&branch.body, out);
                        }
                        walk(&choose.otherwise, out);
                    }
                    _ => {}
                }
            }
        }
        let mut out = HashMap::new();
        walk(&self.root.body, &mut out);
        out
    }
}

fn layout_node(element: &Element) -> LayoutNode {
    LayoutNode {
        name: attr(element, "name").unwrap_or_default().to_owned(),
        style_label: attr(element, "styleLbl").filter(|l| !l.is_empty()).map(str::to_owned),
        variables: elements(element)
            .filter(|e| local(e) == "varLst")
            .flat_map(elements)
            .map(|v| (local(v).to_owned(), attr(v, "val").map(str::to_owned)))
            .collect(),
        body: body(element),
    }
}

fn body(element: &Element) -> Vec<Atom> {
    elements(element)
        .filter_map(|e| {
            Some(match local(e) {
                "alg" => Atom::Algorithm(Algorithm {
                    kind: attr(e, "type").unwrap_or_default().to_owned(),
                    params: elements(e)
                        .filter(|p| local(p) == "param")
                        .map(|p| {
                            let field = |n| attr(p, n).unwrap_or_default().to_owned();
                            (field("type"), field("val"))
                        })
                        .collect(),
                }),
                "shape" => Atom::Shape(shape(e)),
                "constrLst" => Atom::Constraints(constraints(e)),
                "ruleLst" => Atom::Rules(rules(e)),
                "presOf" => Atom::PresentationOf(iteration(e)),
                "layoutNode" => Atom::Node(layout_node(e)),
                "forEach" => Atom::ForEach(ForEach {
                    name: attr(e, "name").map(str::to_owned),
                    reference: attr(e, "ref").filter(|r| !r.is_empty()).map(str::to_owned),
                    iteration: iteration(e),
                    body: body(e),
                }),
                "choose" => Atom::Choose(Choose {
                    branches: elements(e)
                        .filter(|b| local(b) == "if")
                        .map(|b| Condition {
                            iteration: iteration(b),
                            function: attr(b, "func").unwrap_or_default().to_owned(),
                            argument: attr(b, "arg")
                                .filter(|a| !a.is_empty() && *a != "none")
                                .map(str::to_owned),
                            operator: attr(b, "op").unwrap_or_default().to_owned(),
                            value: attr(b, "val").unwrap_or_default().to_owned(),
                            body: body(b),
                        })
                        .collect(),
                    otherwise: elements(e).find(|b| local(b) == "else").map(body).unwrap_or_default(),
                }),
                _ => return None,
            })
        })
        .collect()
}

fn shape(element: &Element) -> ShapeDef {
    let flag = |name| attr(element, name).is_some_and(|v| v == "1" || v == "true");
    ShapeDef {
        kind: attr(element, "type")
            .filter(|t| !t.is_empty() && *t != "none")
            .map(str::to_owned),
        rotation: attr_num(element, "rot").unwrap_or(0.0),
        z_order_offset: attr(element, "zOrderOff")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0),
        hide_geometry: flag("hideGeom"),
        lock_text_entry: flag("lkTxEntry"),
        picture_placeholder: flag("blipPhldr"),
        adjustments: elements(element)
            .filter(|e| local(e) == "adjLst")
            .flat_map(elements)
            .filter_map(|a| Some((attr(a, "idx")?.trim().parse().ok()?, attr_num(a, "val")?)))
            .collect(),
    }
}

/// The `n`-th entry of a space-separated list attribute, or its last where the list is
/// shorter, or `None` without one.
fn listed<'e>(element: &'e Element, name: &str, n: usize) -> Option<&'e str> {
    let mut items = attr(element, name)?.split_whitespace();
    let count = items.clone().count();
    items.nth(n.min(count.checked_sub(1)?))
}

fn iteration(element: &Element) -> Iteration {
    let axes: Vec<Axis> = attr(element, "axis")
        .unwrap_or_default()
        .split_whitespace()
        .map(axis)
        .filter(|a| *a != Axis::None)
        .collect();
    let number = |name, n, default| {
        listed(element, name, n)
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(default)
    };
    let steps = axes
        .into_iter()
        .enumerate()
        .map(|(n, axis)| Step {
            axis,
            point_type: listed(element, "ptType", n).map_or(PointFilter::All, point_filter),
            hide_last_transition: listed(element, "hideLastTrans", n).is_none_or(|v| v == "1" || v == "true"),
            start: number("st", n, 1),
            count: usize::try_from(number("cnt", n, 0)).unwrap_or(0),
            step: number("step", n, 1),
        })
        .collect();
    Iteration { steps }
}

fn axis(name: &str) -> Axis {
    match name {
        "self" => Axis::Itself,
        "ch" => Axis::Children,
        "des" => Axis::Descendants,
        "desOrSelf" => Axis::DescendantsOrSelf,
        "par" => Axis::Parent,
        "ancst" => Axis::Ancestors,
        "ancstOrSelf" => Axis::AncestorsOrSelf,
        "followSib" => Axis::FollowingSiblings,
        "precedSib" => Axis::PrecedingSiblings,
        "follow" => Axis::Following,
        "preced" => Axis::Preceding,
        "root" => Axis::Root,
        _ => Axis::None,
    }
}

/// A `ptType` value (an unknown one keeps every point).
#[must_use]
pub fn point_filter(name: &str) -> PointFilter {
    match name {
        "doc" => PointFilter::Document,
        "node" => PointFilter::Node,
        "norm" => PointFilter::Normal,
        "nonNorm" => PointFilter::NonNormal,
        "asst" => PointFilter::Assistant,
        "nonAsst" => PointFilter::NonAssistant,
        "parTrans" => PointFilter::ParentTransition,
        "sibTrans" => PointFilter::SiblingTransition,
        "pres" => PointFilter::Presentation,
        _ => PointFilter::All,
    }
}
