//! Owns: a diagram's presentation tree, as PowerPoint makes it from the layout definition and
//! the data model and saves it in the data model (presentation points, `presParOf` and
//! `presOf` connections): one presentation node per layout node instance, depth first, each
//! with its data point, the points it presents, its style label and the label's index and
//! count, and the layout node's algorithm and shape after `choose`; and
//! the tree a data model saved ([`saved_tree`]), to compare with.
//!
//! Measured against PowerPoint 16.106 (the presentation trees it saves, from the corpus decks
//! with their trees dropped, and the T6d edits):
//! - the root presents the document point, though its `presOf` names no axis;
//! - a layout node without a style label that presents a point takes a default label
//!   (`default_label`). Where another layout node states that label, such a node takes the
//!   index the label last gave and adds no point to it (list1's `parentLeftMargin`: 0, 0, 1);
//!   otherwise it counts as a stated label does;
//! - a label's index is its data point's place among the distinct points the label was given
//!   to, in order, and its count how many there are; a node that presents nothing counts on
//!   its own (target1's `line1` and `d1`: callout 0/8 and 1/8);
//! - the default labels follow the presented point's depth (hierarchy6: `node2`, `node3`,
//!   `parChTrans1D2`, `parChTrans1D3`);
//! - `pos` and `revPos` are the place in the innermost `forEach`.
//!
//! Must not: lay out geometry, or read a layout definition or the data tree's axes.

use super::constraints::{Constraint, Rule};
use super::definition::{Algorithm, Atom, ForEach, LayoutDef, LayoutNode, ShapeDef};
use super::points::{DataModel, PointKind};
use crate::diagram::MAX_DEPTH;
use ooxml_base::pystr::py_int;
use ooxml_xml::view::{attr, child, children, elements, local};
use ooxml_xml::Element;
use std::collections::{HashMap, HashSet};

/// A presentation tree: its nodes depth first, the root first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PresTree {
    /// The nodes.
    pub nodes: Vec<PresNode>,
}

/// One presentation node: a saved presentation point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresNode {
    /// `presName`: its layout node's name.
    pub name: String,
    /// `presAssocID`: the data point it was made for.
    pub assoc: String,
    /// Its style label, with the label's index and count.
    pub style: Option<Style>,
    /// The points it presents (`presOf`) in `destOrd` order, each with its `srcOrd`: how many
    /// nodes presented the point before.
    pub presents: Vec<(String, usize)>,
    /// Its children's indexes, in order.
    pub children: Vec<usize>,
}

/// `presStyleLbl`, `presStyleIdx` and `presStyleCnt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Style {
    /// The label.
    pub label: String,
    /// The index.
    pub index: usize,
    /// The count.
    pub count: usize,
}

/// A presentation node's layout after `choose`: what the geometry and the drawing read.
#[derive(Debug, Clone)]
pub struct Resolved<'d, 'e> {
    /// Its layout node.
    pub node: &'d LayoutNode,
    /// Its data point.
    pub point: usize,
    /// The saved presentation point it was matched with (by its `prSet`'s `presAssocID`,
    /// `presName` and order): its customisations are its `prSet`'s.
    pub saved_point: Option<&'e Element>,
    /// Its algorithm.
    pub algorithm: Option<&'d Algorithm>,
    /// Its shape.
    pub shape: Option<&'d ShapeDef>,
    /// Its constraints, in order (every `constrLst` its body gave after `choose`).
    pub constraints: Vec<&'d Constraint>,
    /// Its rules, in order.
    pub rules: Vec<&'d Rule>,
}

/// A presentation tree with each node's layout.
#[derive(Debug, Clone)]
pub struct Presentation<'d, 'e> {
    /// The tree.
    pub tree: PresTree,
    /// Each node's layout, by the tree's indexes.
    pub resolved: Vec<Resolved<'d, 'e>>,
}

/// `forEach`es repeated (through `ref`) or nested deeper than [`MAX_DEPTH`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the layout definition repeats deeper than a diagram can nest")]
pub struct TooDeep;

/// The default label of a layout node without one that presents a point of `kind` at
/// `depth` (1 for a top-level node): `node1`, `node2` ... for a node, `parChTrans1D2` ... for
/// the transition to a node, by the node's depth (hierarchy6's levels); `sibTrans2D1` for a
/// sibling transition. Office's labels stop at 4: deeper points take the fourth's (measured:
/// PowerPoint 16.106 labels hierarchy6's levels 4, 5 and 6 `node4` and `parChTrans1D4`).
fn default_label(kind: PointKind, depth: usize) -> Option<String> {
    let depth = depth.min(4);
    match kind {
        PointKind::Node => Some(format!("node{depth}")),
        PointKind::ParentTransition => Some(format!("parChTrans1D{depth}")),
        PointKind::SiblingTransition => Some("sibTrans2D1".to_owned()),
        _ => None,
    }
}

/// A variable's value where neither the layout nor the saved point states one.
fn default_variable(name: &str) -> &'static str {
    match name {
        "dir" => "norm",
        "hierBranch" => "std",
        "animLvl" => "none",
        "animOne" => "one",
        "chMax" | "chPref" => "-1",
        "resizeHandles" => "rel",
        _ => "0",
    }
}

/// A layout node instance on the way down: its node and its saved point.
struct Frame<'d, 'e> {
    node: &'d LayoutNode,
    saved_point: Option<&'e Element>,
}

struct Interpreter<'d, 'e, 'm> {
    data: &'m DataModel<'e>,
    for_eaches: HashMap<&'d str, &'d ForEach>,
    stated: HashSet<&'d str>,
    tree: PresTree,
    resolved: Vec<Resolved<'d, 'e>>,
    /// What each label was given to, in order: a data point (`None`: a node that presents
    /// nothing, counted on its own).
    labels: HashMap<String, Vec<Option<usize>>>,
    /// How many nodes presented each point.
    presented: HashMap<usize, usize>,
    /// How many instances took a saved point, by `(point, name)`.
    matched: HashMap<(usize, &'d str), usize>,
}

/// What a layout node's body gave, walked for one instance.
#[derive(Default)]
struct Gathered<'d> {
    algorithm: Option<&'d Algorithm>,
    shape: Option<&'d ShapeDef>,
    constraints: Vec<&'d Constraint>,
    rules: Vec<&'d Rule>,
    presents: Option<Vec<usize>>,
    /// Nested layout nodes: each with its data point and its `forEach` place.
    children: Vec<(&'d LayoutNode, usize, (usize, usize))>,
}

/// The presentation tree PowerPoint makes from `def` and `data`.
///
/// # Errors
/// [`TooDeep`] where `forEach`es repeat deeper than [`MAX_DEPTH`].
pub fn presentation<'d, 'e>(def: &'d LayoutDef, data: &DataModel<'e>) -> Result<Presentation<'d, 'e>, TooDeep> {
    let mut stated = HashSet::new();
    stated_labels(&def.root, &mut stated);
    let mut interpreter = Interpreter {
        data,
        for_eaches: def.named_for_eaches(),
        stated,
        tree: PresTree::default(),
        resolved: Vec::new(),
        labels: HashMap::new(),
        presented: HashMap::new(),
        matched: HashMap::new(),
    };
    let mut frames = Vec::new();
    interpreter.instance(&def.root, data.document(), (1, 1), &mut frames)?;
    for node in &mut interpreter.tree.nodes {
        if let Some(style) = &mut node.style {
            style.count = interpreter.labels.get(&style.label).map_or(0, Vec::len);
        }
    }
    Ok(Presentation {
        tree: interpreter.tree,
        resolved: interpreter.resolved,
    })
}

fn stated_labels<'d>(node: &'d LayoutNode, out: &mut HashSet<&'d str>) {
    fn body<'d>(atoms: &'d [Atom], out: &mut HashSet<&'d str>) {
        for atom in atoms {
            match atom {
                Atom::Node(n) => stated_labels(n, out),
                Atom::ForEach(f) => body(&f.body, out),
                Atom::Choose(c) => {
                    c.branches.iter().for_each(|b| body(&b.body, out));
                    body(&c.otherwise, out);
                }
                _ => {}
            }
        }
    }
    out.extend(node.style_label.as_deref());
    body(&node.body, out);
}

impl<'d, 'e> Interpreter<'d, 'e, '_> {
    /// One instance of `node` for `point`, its children after it.
    fn instance(
        &mut self,
        node: &'d LayoutNode,
        point: usize,
        place: (usize, usize),
        frames: &mut Vec<Frame<'d, 'e>>,
    ) -> Result<usize, TooDeep> {
        if frames.len() > MAX_DEPTH {
            return Err(TooDeep);
        }
        let taken = self.matched.entry((point, node.name.as_str())).or_insert(0);
        let id = self.data.point(point).map_or("", |p| p.id);
        let saved_point = self.data.saved(id, &node.name).get(*taken).copied();
        *taken += 1;
        frames.push(Frame { node, saved_point });
        let mut gathered = Gathered::default();
        self.walk(&node.body, point, place, frames, &mut gathered, 0)?;
        let presents = if frames.len() == 1 {
            vec![point]
        } else {
            gathered.presents.take().unwrap_or_default()
        };
        let style = self.style(node, point, &presents, frames.len() == 1);
        let at = self.tree.nodes.len();
        self.tree.nodes.push(PresNode {
            name: node.name.clone(),
            assoc: id.to_owned(),
            style,
            presents: presents
                .iter()
                .map(|&p| {
                    let order = self.presented.entry(p).or_insert(0);
                    *order += 1;
                    (self.data.point(p).map_or("", |p| p.id).to_owned(), *order - 1)
                })
                .collect(),
            children: Vec::new(),
        });
        self.resolved.push(Resolved {
            node,
            point,
            saved_point,
            algorithm: gathered.algorithm,
            shape: gathered.shape,
            constraints: std::mem::take(&mut gathered.constraints),
            rules: std::mem::take(&mut gathered.rules),
        });
        for (child, child_point, child_place) in gathered.children {
            let c = self.instance(child, child_point, child_place, frames)?;
            if let Some(n) = self.tree.nodes.get_mut(at) {
                n.children.push(c);
            }
        }
        frames.pop();
        Ok(at)
    }

    fn style(&mut self, node: &'d LayoutNode, point: usize, presents: &[usize], root: bool) -> Option<Style> {
        let (label, stated) = match &node.style_label {
            Some(label) => (label.clone(), true),
            None if root => return None,
            None => {
                let first = *presents.first()?;
                let first = self.data.point(first)?;
                (default_label(first.kind, first.depth)?, false)
            }
        };
        let given = self.labels.entry(label.clone()).or_default();
        let index = if !stated && self.stated.contains(label.as_str()) {
            given.len().saturating_sub(1)
        } else if let Some(i) = given.iter().position(|&p| !presents.is_empty() && p == Some(point)) {
            i
        } else {
            given.push((!presents.is_empty()).then_some(point));
            given.len() - 1
        };
        Some(Style { label, index, count: 0 })
    }

    fn walk(
        &mut self,
        atoms: &'d [Atom],
        point: usize,
        place: (usize, usize),
        frames: &mut Vec<Frame<'d, 'e>>,
        out: &mut Gathered<'d>,
        depth: usize,
    ) -> Result<(), TooDeep> {
        if depth > MAX_DEPTH {
            return Err(TooDeep);
        }
        for atom in atoms {
            match atom {
                Atom::Algorithm(a) => {
                    out.algorithm.get_or_insert(a);
                }
                Atom::Shape(s) => {
                    out.shape.get_or_insert(s);
                }
                Atom::Constraints(list) => out.constraints.extend(list),
                Atom::Rules(list) => out.rules.extend(list),
                Atom::PresentationOf(iteration) => {
                    if out.presents.is_none() {
                        out.presents = Some(if iteration.steps.is_empty() {
                            Vec::new()
                        } else {
                            self.data.select(point, iteration)
                        });
                    }
                }
                Atom::Node(node) => out.children.push((node, point, place)),
                Atom::ForEach(each) => {
                    let each = match &each.reference {
                        Some(name) => self.for_eaches.get(name.as_str()).copied().unwrap_or(each),
                        None => each,
                    };
                    let selected = self.data.select(point, &each.iteration);
                    let count = selected.len();
                    for (n, p) in selected.into_iter().enumerate() {
                        self.walk(&each.body, p, (n + 1, count), frames, out, depth + 1)?;
                    }
                }
                Atom::Choose(choose) => {
                    let body = choose
                        .branches
                        .iter()
                        .find(|b| self.holds(b, point, place, frames))
                        .map_or(&choose.otherwise, |b| &b.body);
                    self.walk(body, point, place, frames, out, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    fn holds(
        &self,
        condition: &super::definition::Condition,
        point: usize,
        place: (usize, usize),
        frames: &[Frame<'d, 'e>],
    ) -> bool {
        let (pos, count) = place;
        let number = |n: usize| n.to_string();
        let selected = || self.data.select(point, &condition.iteration);
        let found = match condition.function.as_str() {
            "cnt" => number(selected().len()),
            "pos" => number(pos),
            "revPos" => number(count + 1 - pos),
            "posEven" => number(usize::from(pos % 2 == 0)),
            "posOdd" => number(usize::from(pos % 2 == 1)),
            "depth" => number(self.data.depth(point)),
            "maxDepth" => number(selected().into_iter().map(|p| self.data.depth(p)).max().unwrap_or(0)),
            "var" => condition
                .argument
                .as_deref()
                .map_or_else(String::new, |v| variable(frames, v)),
            _ => return false,
        };
        compare(&found, &condition.operator, &condition.value)
    }
}

/// The variable `name` for the innermost instance: the saved point's `presLayoutVars` or the
/// layout node's `varLst`, from the innermost instance out; else its default.
fn variable(frames: &[Frame<'_, '_>], name: &str) -> String {
    let normal = |v: Option<&str>| v.map_or(default_variable(name), |v| v).to_owned();
    for frame in frames.iter().rev() {
        if let Some(var) = frame
            .saved_point
            .and_then(|pt| child(pt, "prSet"))
            .and_then(|s| child(s, "presLayoutVars"))
            .and_then(|vars| elements(vars).find(|v| local(v) == name))
        {
            return normal(attr(var, "val"));
        }
        if let Some((_, value)) = frame.node.variables.iter().find(|(n, _)| n == name) {
            return normal(value.as_deref());
        }
    }
    default_variable(name).to_owned()
}

/// `found op value`: as numbers where both are (booleans as 0 and 1), else as text.
fn compare(found: &str, operator: &str, value: &str) -> bool {
    let as_number = |s: &str| match s {
        "true" => Some(1.0),
        "false" => Some(0.0),
        _ => s.trim().parse::<f64>().ok(),
    };
    let ordering = match (as_number(found), as_number(value)) {
        (Some(a), Some(b)) => a.partial_cmp(&b),
        _ => Some(found.cmp(value)),
    };
    let Some(ordering) = ordering else { return false };
    match operator {
        "equ" => ordering.is_eq(),
        "neq" => ordering.is_ne(),
        "gt" => ordering.is_gt(),
        "lt" => ordering.is_lt(),
        "gte" => ordering.is_ge(),
        "lte" => ordering.is_le(),
        _ => false,
    }
}

/// A presentation point's children (`presParOf`) by its id, with their `srcOrd`; the points
/// each presents (`presOf`), with `destOrd` and `srcOrd`; and the points with a parent.
type SavedConnections<'e> = (
    HashMap<&'e str, Vec<(i64, &'e str)>>,
    HashMap<&'e str, Vec<(i64, String, usize)>>,
    HashSet<&'e str>,
);

fn saved_connections(root: &Element) -> SavedConnections<'_> {
    let order = |c: &Element, name| attr(c, name).and_then(py_int).unwrap_or(0);
    let mut kids: HashMap<&str, Vec<(i64, &str)>> = HashMap::new();
    let mut presents: HashMap<&str, Vec<(i64, String, usize)>> = HashMap::new();
    let mut has_parent = HashSet::new();
    for cxn in child(root, "cxnLst").into_iter().flat_map(|l| children(l, "cxn")) {
        let (Some(src), Some(dest)) = (attr(cxn, "srcId"), attr(cxn, "destId")) else {
            continue;
        };
        match attr(cxn, "type") {
            Some("presParOf") => {
                kids.entry(src).or_default().push((order(cxn, "srcOrd"), dest));
                has_parent.insert(dest);
            }
            Some("presOf") => presents.entry(dest).or_default().push((
                order(cxn, "destOrd"),
                src.to_owned(),
                usize::try_from(order(cxn, "srcOrd")).unwrap_or(0),
            )),
            _ => {}
        }
    }
    (kids, presents, has_parent)
}

/// The presentation tree the data model `root` saved: its presentation points under their
/// `presParOf` parents from the one that presents the document point, depth first; `None`
/// without one.
#[must_use]
pub fn saved_tree(root: &Element) -> Option<PresTree> {
    let points: Vec<&Element> = child(root, "ptLst")
        .into_iter()
        .flat_map(|l| children(l, "pt"))
        .collect();
    fn set(p: &Element) -> Option<&Element> {
        child(p, "prSet")
    }
    let pres: HashMap<&str, &Element> = points
        .iter()
        .filter(|p| attr(p, "type") == Some("pres"))
        .filter_map(|p| Some((attr(p, "modelId")?, *p)))
        .collect();
    let document = points
        .iter()
        .find(|p| attr(p, "type") == Some("doc"))
        .and_then(|p| attr(p, "modelId"))?;
    let (mut kids, mut presents, has_parent) = saved_connections(root);
    let root_id = points
        .iter()
        .filter_map(|p| attr(p, "modelId").filter(|id| pres.contains_key(id) && !has_parent.contains(id)))
        .find(|id| pres.get(id).and_then(|p| set(p)).and_then(|s| attr(s, "presAssocID")) == Some(document))?;
    let mut tree = PresTree::default();
    let mut seen = HashSet::new();
    let mut stack: Vec<(&str, Option<usize>)> = vec![(root_id, None)];
    while let Some((id, parent)) = stack.pop() {
        if !seen.insert(id) || tree.nodes.len() > 1_000_000 {
            continue;
        }
        let Some(point) = pres.get(id) else { continue };
        let prset = set(point);
        let field = |name| prset.and_then(|s| attr(s, name)).unwrap_or_default().to_owned();
        let count = |name| {
            prset
                .and_then(|s| attr(s, name))
                .and_then(py_int)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(0)
        };
        let mut list = presents.remove(id).unwrap_or_default();
        list.sort_by_key(|(o, _, _)| *o);
        let at = tree.nodes.len();
        tree.nodes.push(PresNode {
            name: field("presName"),
            assoc: field("presAssocID"),
            style: prset.and_then(|s| attr(s, "presStyleLbl")).map(|label| Style {
                label: label.to_owned(),
                index: count("presStyleIdx"),
                count: count("presStyleCnt"),
            }),
            presents: list.into_iter().map(|(_, p, o)| (p, o)).collect(),
            children: Vec::new(),
        });
        if let Some(p) = parent {
            if let Some(n) = tree.nodes.get_mut(p) {
                n.children.push(at);
            }
        }
        let mut list = kids.remove(id).unwrap_or_default();
        list.sort_by_key(|(o, _)| *o);
        stack.extend(list.into_iter().rev().map(|(_, c)| (c, Some(at))));
    }
    Some(tree)
}

impl PresTree {
    /// Where `self` first differs from `other`, said for a person; `None` where they are
    /// equal.
    #[must_use]
    pub fn first_difference(&self, other: &Self) -> Option<String> {
        let line = |n: &PresNode| {
            let style = n
                .style
                .as_ref()
                .map_or_else(String::new, |s| format!(" {} {}/{}", s.label, s.index, s.count));
            let of: Vec<String> = n.presents.iter().map(|(p, o)| format!("{p}#{o}")).collect();
            format!(
                "{} for {}{style} of [{}] children {:?}",
                n.name,
                n.assoc,
                of.join(" "),
                n.children
            )
        };
        for (k, (a, b)) in self.nodes.iter().zip(&other.nodes).enumerate() {
            if a != b {
                return Some(format!("node {k}: {} | {}", line(a), line(b)));
            }
        }
        (self.nodes.len() != other.nodes.len())
            .then(|| format!("{} nodes | {} nodes", self.nodes.len(), other.nodes.len()))
    }
}
