//! Owns: a diagram's data model as the tree a layout definition walks: every point but the
//! presentation points, each under the parent its `parOf` connection names, a parent's
//! children listed connection by connection in `srcOrd` order as `parTrans`, the node, then
//! `sibTrans` (hierarchy layouts take the first three children of the document point for
//! its first node and its two transitions); and the axes, point types and `st`/`cnt`/`step`
//! of an [`Iteration`] walked over it.
//!
//! Must not: build the presentation tree ([`super::presentation`]) or read a layout
//! definition.

use super::definition::{Axis, Iteration, PointFilter, Step};
use crate::diagram::MAX_DEPTH;
use ooxml_base::pystr::py_int;
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::Element;
use std::collections::{HashMap, HashSet};

/// The type of a data point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointKind {
    /// `doc`.
    Document,
    /// `node`, or a point without a type.
    Node,
    /// `asst`.
    Assistant,
    /// `parTrans`.
    ParentTransition,
    /// `sibTrans`.
    SiblingTransition,
    /// `pres`.
    Presentation,
}

/// One point of the data tree.
#[derive(Debug, Clone)]
pub struct DataPoint<'e> {
    /// Its `modelId`.
    pub id: &'e str,
    /// Its type.
    pub kind: PointKind,
    /// The `dgm:pt`.
    pub element: &'e Element,
    /// Its depth: 0 for the document point, 1 for a top-level node and its transitions.
    pub depth: usize,
    parent: Option<usize>,
    children: Vec<usize>,
    /// The index after its subtree's last point.
    end: usize,
    /// Whether it is a sibling transition that ends its list (`hideLastTrans` leaves it out).
    last_transition: bool,
}

/// A data model as a tree (see the module).
#[derive(Debug, Clone)]
pub struct DataModel<'e> {
    /// Every point of the tree, the document point first, then depth first.
    pub points: Vec<DataPoint<'e>>,
    /// The saved presentation points (each with a `prSet`) by their `prSet`'s `presAssocID`
    /// and `presName`, in file order.
    saved: HashMap<&'e str, HashMap<&'e str, Vec<&'e Element>>>,
}

/// A data model without a document point, or one nested deeper than [`MAX_DEPTH`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    /// No document point.
    #[error("the data model has no document point")]
    NoDocument,
    /// Too deep.
    #[error("the diagram's points nest too deep")]
    TooDeep,
}

fn kind(point: &Element) -> PointKind {
    match attr(point, "type").unwrap_or_default() {
        "doc" => PointKind::Document,
        "asst" => PointKind::Assistant,
        "parTrans" => PointKind::ParentTransition,
        "sibTrans" => PointKind::SiblingTransition,
        "pres" => PointKind::Presentation,
        _ => PointKind::Node,
    }
}

/// The points other than presentation points by id (the first of an id), and the saved
/// presentation points (each with a `prSet`) by its `presAssocID` and `presName`.
type Indexed<'e> = (
    HashMap<&'e str, &'e Element>,
    HashMap<&'e str, HashMap<&'e str, Vec<&'e Element>>>,
);

fn indexed<'e>(all: &[&'e Element]) -> Indexed<'e> {
    let mut by_id: HashMap<&str, &Element> = HashMap::new();
    let mut saved: HashMap<&str, HashMap<&str, Vec<&Element>>> = HashMap::new();
    for &point in all {
        let Some(id) = attr(point, "modelId") else { continue };
        if kind(point) == PointKind::Presentation {
            if let Some(set) = child(point, "prSet") {
                let (assoc, name) = (
                    attr(set, "presAssocID").unwrap_or_default(),
                    attr(set, "presName").unwrap_or_default(),
                );
                saved.entry(assoc).or_default().entry(name).or_default().push(point);
            }
        } else {
            by_id.entry(id).or_insert(point);
        }
    }
    (by_id, saved)
}

/// The `parOf` connections (and those without a type) by their source, in `srcOrd` order.
fn parent_connections(root: &Element) -> HashMap<&str, Vec<(i64, &Element)>> {
    let mut connections: HashMap<&str, Vec<(i64, &Element)>> = HashMap::new();
    for cxn in child(root, "cxnLst").into_iter().flat_map(|l| children(l, "cxn")) {
        if matches!(attr(cxn, "type"), None | Some("parOf")) {
            let order = attr(cxn, "srcOrd").and_then(py_int).unwrap_or(0);
            connections
                .entry(attr(cxn, "srcId").unwrap_or_default())
                .or_default()
                .push((order, cxn));
        }
    }
    for list in connections.values_mut() {
        list.sort_by_key(|(order, _)| *order);
    }
    connections
}

/// A point waiting to be placed: its element, its parent's index and whether it ends its
/// list's transitions.
type Waiting<'e> = (&'e Element, Option<usize>, bool);

impl<'e> DataModel<'e> {
    /// The data model `root` (`dgm:dataModel`) as a tree.
    ///
    /// # Errors
    /// [`ModelError`] without a document point, or nested too deep.
    pub fn read(root: &'e Element) -> Result<Self, ModelError> {
        let all: Vec<&Element> = child(root, "ptLst")
            .into_iter()
            .flat_map(|l| children(l, "pt"))
            .collect();
        let (by_id, saved) = indexed(&all);
        let document = all
            .iter()
            .copied()
            .find(|p| kind(p) == PointKind::Document)
            .ok_or(ModelError::NoDocument)?;
        let connections = parent_connections(root);
        let mut points: Vec<DataPoint<'e>> = Vec::new();
        let mut taken: HashSet<&str> = HashSet::from([attr(document, "modelId").unwrap_or_default()]);
        // depth first: each point placed when popped, its children pushed in reverse
        let mut stack: Vec<Waiting<'e>> = vec![(document, None, false)];
        while let Some((element, parent, last_transition)) = stack.pop() {
            let at = points.len();
            let depth = parent.and_then(|p| points.get(p)).map_or(0, |p| p.depth + 1);
            if depth > MAX_DEPTH {
                return Err(ModelError::TooDeep);
            }
            let id = attr(element, "modelId").unwrap_or_default();
            points.push(DataPoint {
                id,
                kind: kind(element),
                element,
                depth,
                parent,
                children: Vec::new(),
                end: at + 1,
                last_transition,
            });
            if let Some(p) = parent.and_then(|p| points.get_mut(p)) {
                p.children.push(at);
            }
            let mut list: Vec<Waiting<'e>> = Vec::new();
            for (_, cxn) in connections.get(id).map(Vec::as_slice).unwrap_or_default() {
                let Some(node) = attr(cxn, "destId")
                    .filter(|d| taken.insert(d))
                    .and_then(|d| by_id.get(d))
                else {
                    continue;
                };
                let mut transition = |name| {
                    attr(cxn, name)
                        .filter(|t| taken.insert(t))
                        .and_then(|t| by_id.get(t))
                        .copied()
                };
                list.extend(transition("parTransId").map(|t| (t, Some(at), false)));
                list.push((node, Some(at), false));
                list.extend(transition("sibTransId").map(|t| (t, Some(at), false)));
            }
            if let Some(last) = list
                .last_mut()
                .filter(|(e, _, _)| kind(e) == PointKind::SiblingTransition)
            {
                last.2 = true;
            }
            stack.extend(list.into_iter().rev());
        }
        for at in (0..points.len()).rev() {
            let end = points
                .get(at)
                .and_then(|p| p.children.last())
                .and_then(|&c| points.get(c))
                .map(|c| c.end);
            if let (Some(end), Some(point)) = (end, points.get_mut(at)) {
                point.end = end;
            }
        }
        Ok(Self { points, saved })
    }

    /// The document point's index.
    #[must_use]
    pub const fn document(&self) -> usize {
        0
    }

    /// The point at `at`.
    #[must_use]
    pub fn point(&self, at: usize) -> Option<&DataPoint<'e>> {
        self.points.get(at)
    }

    /// The point `at`'s depth (0 for one that is not there).
    #[must_use]
    pub fn depth(&self, at: usize) -> usize {
        self.point(at).map_or(0, |p| p.depth)
    }

    /// The saved presentation points whose `prSet` is for `(presAssocID, presName)`, in file
    /// order (the points, not their `prSet`s: two points' `prSet`s may be one node, as the
    /// parser shares equal small subtrees).
    #[must_use]
    pub fn saved(&self, assoc: &str, name: &str) -> &[&'e Element] {
        self.saved
            .get(assoc)
            .and_then(|n| n.get(name))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The points `iteration` selects from `from` (an iteration without steps: `from`).
    #[must_use]
    pub fn select(&self, from: usize, iteration: &Iteration) -> Vec<usize> {
        let mut current = vec![from];
        for step in &iteration.steps {
            current = current.into_iter().flat_map(|p| self.step(p, step)).collect();
        }
        current
    }

    fn step(&self, from: usize, step: &Step) -> Vec<usize> {
        let found: Vec<usize> = self
            .axis(from, step.axis)
            .into_iter()
            .filter(|&p| {
                self.point(p).is_some_and(|p| {
                    matches(p.kind, step.point_type) && !(step.hide_last_transition && p.last_transition)
                })
            })
            .collect();
        let len = i64::try_from(found.len()).unwrap_or(i64::MAX);
        let mut at = if step.start > 0 {
            step.start - 1
        } else {
            len + step.start
        };
        let stride = if step.step == 0 { 1 } else { step.step };
        let mut out = Vec::new();
        while let Some(&p) = usize::try_from(at).ok().and_then(|a| found.get(a)) {
            if step.count != 0 && out.len() >= step.count {
                break;
            }
            out.push(p);
            at += stride;
        }
        out
    }

    fn axis(&self, from: usize, axis: Axis) -> Vec<usize> {
        let Some(point) = self.point(from) else {
            return Vec::new();
        };
        let siblings = point
            .parent
            .and_then(|p| self.point(p))
            .map(|p| p.children.as_slice())
            .unwrap_or_default();
        let place = siblings.iter().position(|&s| s == from).unwrap_or_default();
        let ancestors = || std::iter::successors(point.parent, |&p| self.point(p).and_then(|p| p.parent));
        match axis {
            Axis::None => Vec::new(),
            Axis::Itself => vec![from],
            Axis::Children => point.children.clone(),
            Axis::Descendants => (from + 1..point.end).collect(),
            Axis::DescendantsOrSelf => (from..point.end).collect(),
            Axis::Parent => point.parent.into_iter().collect(),
            Axis::Ancestors => ancestors().collect(),
            Axis::AncestorsOrSelf => std::iter::once(from).chain(ancestors()).collect(),
            Axis::FollowingSiblings => siblings.iter().skip(place + 1).copied().collect(),
            Axis::PrecedingSiblings => siblings.iter().take(place).rev().copied().collect(),
            Axis::Following => (point.end..self.points.len()).collect(),
            Axis::Preceding => {
                let up: HashSet<usize> = ancestors().collect();
                (0..from).rev().filter(|p| !up.contains(p)).collect()
            }
            Axis::Root => vec![0],
        }
    }
}

/// Whether a point of `kind` passes `filter`.
fn matches(kind: PointKind, filter: PointFilter) -> bool {
    use PointKind as K;
    match filter {
        PointFilter::All => true,
        PointFilter::Document => kind == K::Document,
        PointFilter::Node => matches!(kind, K::Node | K::Assistant),
        PointFilter::Normal => kind == K::Node,
        PointFilter::NonNormal | PointFilter::Assistant => kind == K::Assistant,
        PointFilter::NonAssistant => kind != K::Assistant,
        PointFilter::ParentTransition => kind == K::ParentTransition,
        PointFilter::SiblingTransition => kind == K::SiblingTransition,
        PointFilter::Presentation => kind == K::Presentation,
    }
}
