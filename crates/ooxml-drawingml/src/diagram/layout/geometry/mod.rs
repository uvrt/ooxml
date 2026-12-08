//! Owns: a diagram's geometry as PowerPoint lays it out from its presentation tree: each
//! node's constraints evaluated, its algorithm (`composite`, `lin`, `snake`, `tx`, `sp`) placing its
//! children, and the rules relaxed until the text fits. Gives each presentation node its box,
//! rotation, text box (`txXfrm`) and font size.
//!
//! Measured from PowerPoint 16.106's saves (the corpus' cached drawings, the repository's
//! decks and R3c-4b-2's made-up layouts):
//! - lengths are millimetres, font sizes and margins points; a margin computed from a length
//!   (`lMarg` from `w`) takes the number as points;
//! - a constraint reads the node that states it (`refFor` self), a child or a descendant, and
//!   constraints are evaluated until none changes, whatever their order (list1 reads
//!   `primFontSz` before it sets it);
//! - an `h` rule towards infinity grows a text node: its height doubles from the constraint's
//!   until the text fits, then five halvings narrow it, keeping the last height that fits;
//! - a font size rule lowers the size a point at a time, down to its `val`, while a node it
//!   names has text that does not fit;
//! - `lin` stacks its children; where they overrun its box along the stacking direction, it
//!   scales them along it only (vList5's widths stay), by a multiple of 1/4096.
//!
//! Must not: draw, style or colour a shape, or choose its text's runs.

mod composite;
mod fit;
mod hier;
mod lin;
mod snake;

use super::constraints::{Constraint, Op, Relation, Rule, Target};
use super::definition::PointFilter;
use super::points::{DataModel, PointKind};
use super::presentation::Presentation;
use super::text::{paragraphs, TextParagraph, TextStyle};
use fit::{quarter_turned, turn};
use ooxml_text::{DrawingMeasure, Faces};
use std::collections::{HashMap, HashSet};

/// EMU per millimetre.
const EMU_PER_MM: f64 = 36_000.0;
/// EMU per point.
const EMU_PER_PT: f64 = 12_700.0;
/// Millimetres per point.
const MM_PER_PT: f64 = 25.4 / 72.0;
/// A `tx` node's margin where no constraint sets it, of its primary size (list1's `bIns`,
/// vList2's `rIns`).
const DEFAULT_MARGIN: f64 = 0.56;
/// A `tx` node's margins, in the order `[l, t, r, b]`.
const MARGINS: [&str; 4] = ["lMarg", "tMarg", "rMarg", "bMarg"];
/// The halvings that narrow a growing height.
const HALVINGS: usize = 5;
/// The most a growing height doubles.
const DOUBLINGS: usize = 24;
/// A `lin` scales its children by a whole number of these parts (twelve halvings: vList5's
/// 787/4096, lProcess2's 1300/4096).
const SCALE_STEPS: f64 = 4096.0;
/// The most rounds of lowering font sizes.
const ROUNDS: usize = 400;

/// The algorithms this layout has (`sp` places nothing); a diagram with another (`pyra`,
/// `cycle` ...) is not laid out ([`lays_out`]).
pub const ALGORITHMS: [&str; 8] = ["composite", "conn", "hierChild", "hierRoot", "lin", "snake", "sp", "tx"];

/// Whether every node of `p` takes an algorithm this layout has.
#[must_use]
pub fn lays_out(p: &Presentation<'_, '_>) -> bool {
    p.resolved
        .iter()
        .all(|r| r.algorithm.is_none_or(|a| ALGORITHMS.contains(&a.kind.as_str())))
}

/// What the layout measures text with.
#[derive(Clone, Copy)]
pub struct Measuring<'a> {
    /// The measure.
    pub measure: &'a dyn DrawingMeasure,
    /// The faces the diagram's text is set in (the theme's minor font, or as the style gives).
    pub faces: Faces<'a>,
}

/// A rectangle, EMU.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A presentation node laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its shape's box (`a:xfrm`), before rotation.
    pub frame: Rect,
    /// Its shape's rotation, degrees.
    pub rotation: f64,
    /// Its text box (`dsp:txXfrm`), upright; `None` for a node without text.
    pub text: Option<Rect>,
    /// Its primary font size, points (a `tx` node's).
    pub font_size: Option<f64>,
    /// Its margins `[l, t, r, b]`, EMU (a `tx` node's).
    pub margins: Option<[f64; 4]>,
    /// How its paragraphs are set: the sizes fitted and the `tx` parameters (a `tx` node's).
    pub style: Option<TextStyle>,
    /// Its line's points in its box, EMU (a connector's).
    pub path: Option<Vec<(f64, f64)>>,
}

/// The geometry of every presentation node, by the tree's indexes: `None` for a node the
/// layout gives no box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Geometry {
    /// The nodes.
    pub nodes: Vec<Option<Placed>>,
}

/// A box in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Mm {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// A node's text: its paragraphs.
struct NodeText {
    paragraphs: Vec<TextParagraph>,
}

struct Engine<'p, 'd, 'e, 'm> {
    p: &'p Presentation<'d, 'e>,
    data: &'p DataModel<'e>,
    m: Measuring<'m>,
    parent: Vec<Option<usize>>,
    ids: HashMap<&'p str, usize>,
    texts: Vec<Option<NodeText>>,
    values: Vec<HashMap<&'d str, f64>>,
    /// Font sizes the rules have lowered, by node and kind.
    caps: HashMap<(usize, &'d str), f64>,
    boxes: Vec<Option<Mm>>,
    /// Nodes whose text did not fit in the last pass.
    overflow: Vec<usize>,
    /// Nodes whose constraints were applied in this pass.
    applied: Vec<bool>,
    /// Each `equ` constraint's nodes, by kind.
    equal: Vec<(&'d str, Vec<usize>)>,
    /// Values that follow a font size: set from one, or grown to fit text.
    driven: HashSet<(usize, &'d str)>,
    /// The values a plain constraint (`op` unstated) set.
    stated: HashSet<(usize, &'d str)>,
    /// The margins a constraint set from the node's own `primFontSz`, by node and kind: their
    /// factors.
    font_margins: HashMap<(usize, &'d str), f64>,
    /// The scale a stack gave a hierarchy node, by node.
    scales: HashMap<usize, f64>,
    /// Each connector's line, millimetres in its box.
    paths: Vec<Option<Vec<(f64, f64)>>>,
}

/// The geometry of `p`, laid out in a frame `size` (EMU) as PowerPoint lays it out.
#[must_use]
pub fn geometry(p: &Presentation<'_, '_>, data: &DataModel<'_>, size: (f64, f64), m: Measuring<'_>) -> Geometry {
    let count = p.tree.nodes.len();
    let mut parent = vec![None; count];
    for (i, node) in p.tree.nodes.iter().enumerate() {
        for &c in &node.children {
            if let Some(slot) = parent.get_mut(c) {
                *slot = Some(i);
            }
        }
    }
    let ids: HashMap<&str, usize> = data.points.iter().enumerate().map(|(i, pt)| (pt.id, i)).collect();
    let texts = p
        .resolved
        .iter()
        .zip(&p.tree.nodes)
        .map(|(r, node)| {
            (r.algorithm.is_some_and(|a| a.kind == "tx")).then(|| {
                let own = data.depth(r.point);
                let points = node.presents.iter().filter_map(|(id, _)| {
                    let at = *ids.get(id.as_str())?;
                    let point = data.point(at)?;
                    Some((point.element, data.depth(at).saturating_sub(own)))
                });
                NodeText {
                    paragraphs: paragraphs(points),
                }
            })
        })
        .collect();
    let mut engine = Engine {
        p,
        data,
        m,
        parent,
        ids,
        texts,
        values: vec![HashMap::new(); count],
        caps: HashMap::new(),
        boxes: vec![None; count],
        overflow: Vec::new(),
        applied: vec![false; count],
        equal: Vec::new(),
        driven: HashSet::new(),
        stated: HashSet::new(),
        font_margins: HashMap::new(),
        scales: HashMap::new(),
        paths: vec![None; count],
    };
    let frame = Mm {
        x: 0.0,
        y: 0.0,
        w: size.0 / EMU_PER_MM,
        h: size.1 / EMU_PER_MM,
    };
    for _ in 0..ROUNDS {
        engine.pass(frame);
        if engine.overflow.is_empty() || !engine.relax() {
            break;
        }
    }
    engine.placed()
}

impl<'d> Engine<'_, 'd, '_, '_> {
    fn pass(&mut self, frame: Mm) {
        self.values.iter_mut().for_each(HashMap::clear);
        self.boxes.iter_mut().for_each(|b| *b = None);
        self.applied.iter_mut().for_each(|a| *a = false);
        self.overflow.clear();
        self.equal.clear();
        self.driven.clear();
        self.font_margins.clear();
        self.stated.clear();
        self.scales.clear();
        self.paths.iter_mut().for_each(|p| *p = None);
        if !self.p.tree.nodes.is_empty() {
            self.lay(0, frame);
        }
    }

    /// The kind of the first point `node` presents (`None`: it presents none). A `ptType`
    /// names nodes by what they present: equation1's spacers, made for a sibling transition
    /// and presenting nothing, are not its `sibTrans` nodes.
    fn kind_of(&self, node: usize) -> Option<PointKind> {
        let (id, _) = self.p.tree.nodes.get(node)?.presents.first()?;
        let at = *self.ids.get(id.as_str())?;
        self.data.point(at).map(|p| p.kind)
    }

    fn name_of(&self, node: usize) -> &str {
        self.p.tree.nodes.get(node).map_or("", |n| n.name.as_str())
    }

    fn children(&self, node: usize) -> &[usize] {
        self.p.tree.nodes.get(node).map_or(&[], |n| n.children.as_slice())
    }

    fn matches(&self, node: usize, target: &Target) -> bool {
        target.name.as_deref().is_none_or(|n| n == self.name_of(node))
            && (target.point_type == PointFilter::All
                || self.kind_of(node).is_some_and(|k| point_matches(target.point_type, k)))
    }

    /// The nodes `target` names from `owner`.
    fn targets(&self, owner: usize, target: &Target) -> Vec<usize> {
        match target.relation {
            Relation::Itself => vec![owner],
            Relation::Children => self
                .children(owner)
                .iter()
                .copied()
                .filter(|&c| self.matches(c, target))
                .collect(),
            Relation::Descendants => {
                let mut out = Vec::new();
                let mut stack: Vec<usize> = self.children(owner).iter().rev().copied().collect();
                while let Some(n) = stack.pop() {
                    if self.matches(n, target) {
                        out.push(n);
                    }
                    stack.extend(self.children(n).iter().rev());
                }
                out
            }
        }
    }

    fn value(&self, node: usize, kind: &str) -> Option<f64> {
        if let Some(v) = self.values.get(node).and_then(|v| v.get(kind)) {
            return Some(*v);
        }
        if let Some(v) = self.edge(node, kind) {
            return Some(v);
        }
        let b = self.boxes.get(node).copied().flatten()?;
        match kind {
            "w" => Some(b.w),
            "h" => Some(b.h),
            _ => None,
        }
    }

    /// An edge or centre of `node` (`l`, `r`, `ctrX`, `t`, `b`, `ctrY`) from those its
    /// parent's constraints set (target1's `text2` at `text1`'s `b`, its `t` plus `h`).
    fn edge(&self, node: usize, kind: &str) -> Option<f64> {
        let (low, high, centre, size) = match kind {
            "l" | "r" | "ctrX" => ("l", "r", "ctrX", "w"),
            "t" | "b" | "ctrY" => ("t", "b", "ctrY", "h"),
            _ => return None,
        };
        let v = |k| self.value_set(node, k);
        let size = v(size).or_else(|| Some(v(high)? - v(low)?))?;
        let start = v(low)
            .or_else(|| Some(v(high)? - size))
            .or_else(|| Some(v(centre)? - size / 2.0))?;
        Some(match kind {
            "l" | "t" => start,
            "r" | "b" => start + size,
            _ => start + size / 2.0,
        })
    }

    fn set(&mut self, node: usize, kind: &'d str, value: f64, op: Op) {
        let value = match self.caps.get(&(node, kind)) {
            Some(cap) => value.min(*cap),
            None => value,
        };
        if op == Op::Set {
            self.stated.insert((node, kind));
        }
        let Some(values) = self.values.get_mut(node) else {
            return;
        };
        match op {
            Op::Set | Op::Equal => {
                values.insert(kind, value);
            }
            Op::AtLeast => {
                let v = values.entry(kind).or_insert(value);
                *v = v.max(value);
            }
            Op::AtMost => {
                let v = values.entry(kind).or_insert(value);
                *v = v.min(value);
            }
        }
    }

    /// `owner`'s constraints, evaluated until none changes; `self_only`: only those that set
    /// `owner` itself (its size, before its parent places it).
    fn apply(&mut self, owner: usize, self_only: bool) {
        let Some(resolved) = self.p.resolved.get(owner) else {
            return;
        };
        let list: Vec<&'d Constraint> = resolved
            .constraints
            .iter()
            .copied()
            .filter(|c| !self_only || c.target.relation == Relation::Itself)
            .collect();
        let mut done = vec![false; list.len()];
        loop {
            let mut progressed = false;
            for (n, c) in list.iter().enumerate() {
                if done.get(n).copied().unwrap_or(true) {
                    continue;
                }
                let (value, driven, source) = match &c.reference {
                    None => (Some(c.value), false, None),
                    Some((kind, from)) => {
                        let source = self.targets(owner, from).first().copied();
                        let value = source.and_then(|r| self.value(r, kind)).map(|v| v * c.factor);
                        let driven = is_font(kind) || source.is_some_and(|r| self.driven.contains(&(r, kind.as_str())));
                        (value, driven, source.filter(|_| kind == "primFontSz"))
                    }
                };
                let Some(value) = value else { continue };
                let targets = self.targets(owner, &c.target);
                // An inequality bounds only a value no plain constraint (`op` unstated) set:
                // list1's `tMarg = 1.64 primFontSz` stands against `tMarg >= 3.28 h` and
                // `<= 3.28 h`, and its `negativeSpace` height against its bounds, in
                // PowerPoint 16.106's saves; equation1's `sibTrans` font, `equ` 55, is held to
                // 0.8 of the node's.
                let bounds_only = matches!(c.op, Op::AtLeast | Op::AtMost);
                for &t in &targets {
                    if bounds_only && self.stated.contains(&(t, c.kind.as_str())) {
                        continue;
                    }
                    // A node's own constraint stating no value keeps the one an ancestor's
                    // set (hierarchy6's `rectComp` `userA`, `spComp` `userB`).
                    if c.bare && !matches!(c.kind.as_str(), "w" | "h") && self.value_set(t, &c.kind).is_some() {
                        continue;
                    }
                    self.set(t, &c.kind, value, c.op);
                    if driven {
                        self.driven.insert((t, c.kind.as_str()));
                    }
                    if MARGINS.contains(&c.kind.as_str()) {
                        if source == Some(t) && c.op == Op::Set {
                            self.font_margins.insert((t, c.kind.as_str()), c.factor);
                        } else {
                            self.font_margins.remove(&(t, c.kind.as_str()));
                        }
                    }
                }
                if !self_only && c.op == Op::Equal && targets.len() > 1 {
                    self.equal.push((&c.kind, targets));
                }
                if let Some(d) = done.get_mut(n) {
                    *d = true;
                }
                progressed = true;
            }
            if !progressed {
                break;
            }
        }
    }

    fn param(&self, node: usize, name: &str) -> Option<&'d str> {
        self.p
            .resolved
            .get(node)?
            .algorithm?
            .params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn algorithm(&self, node: usize) -> &'d str {
        self.p
            .resolved
            .get(node)
            .and_then(|r| r.algorithm)
            .map_or("", |a| a.kind.as_str())
    }

    fn lay(&mut self, node: usize, frame: Mm) {
        let frame = if self.algorithm(node) == "composite" {
            self.aspect(node, frame)
        } else {
            frame
        };
        if let Some(b) = self.boxes.get_mut(node) {
            *b = Some(frame);
        }
        if let Some(values) = self.values.get_mut(node) {
            values.insert("w", frame.w);
            values.insert("h", frame.h);
        }
        self.apply(node, false);
        if let Some(a) = self.applied.get_mut(node) {
            *a = true;
        }
        if let Some(values) = self.values.get_mut(node) {
            values.insert("w", frame.w);
            values.insert("h", frame.h);
        }
        match self.algorithm(node) {
            "lin" => self.lin(node, frame),
            "composite" => self.composite(node, frame),
            "snake" => self.snake(node, frame),
            "hierRoot" | "hierChild" => self.hier(node, frame),
            "tx" => self.check_text(node, frame),
            _ => {
                for c in self.children(node).to_vec() {
                    self.lay(c, frame);
                }
            }
        }
    }

    /// Values an `equ` constraint of `node` or its ancestors states from another node's,
    /// stated again from that node's values now: after a stack scales a hierarchy, the
    /// lengths stated equal to its shapes' follow them (hierarchy6's `sp`, `sibSp`, `userA`
    /// and `userB`), as do those stated from these. Laid sizes stay.
    pub(super) fn restate_equal(&mut self, node: usize) {
        let mut owners = Vec::new();
        let mut at = Some(node);
        while let Some(n) = at {
            owners.push(n);
            at = self.parent.get(n).copied().flatten();
        }
        for _ in 0..owners.len() + 2 {
            let mut changed = false;
            for &owner in &owners {
                let Some(resolved) = self.p.resolved.get(owner) else {
                    continue;
                };
                for c in resolved.constraints.iter().copied() {
                    let Some((kind, from)) = &c.reference else { continue };
                    if c.op != Op::Equal || matches!(c.kind.as_str(), "w" | "h") || is_font(&c.kind) {
                        continue;
                    }
                    let source = self.targets(owner, from).first().copied();
                    let Some(value) = source.and_then(|r| self.value(r, kind)).map(|v| v * c.factor) else {
                        continue;
                    };
                    for t in self.targets(owner, &c.target) {
                        if self.value_set(t, &c.kind).is_none_or(|v| (v - value).abs() > 1e-9) {
                            if let Some(values) = self.values.get_mut(t) {
                                values.insert(&c.kind, value);
                                changed = true;
                            }
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn value_set(&self, node: usize, kind: &str) -> Option<f64> {
        self.values.get(node).and_then(|v| v.get(kind)).copied()
    }

    /// Every rule that names `node`, with the node that states it: its own and its
    /// ancestors' that reach it.
    fn rules_for(&self, node: usize) -> Vec<(usize, &'d Rule)> {
        let mut out = Vec::new();
        let mut at = Some(node);
        let mut depth = 0;
        while let Some(owner) = at {
            if let Some(r) = self.p.resolved.get(owner) {
                for rule in &r.rules {
                    let reaches = match rule.target.relation {
                        Relation::Itself => depth == 0,
                        Relation::Children => depth == 1,
                        Relation::Descendants => depth >= 1,
                    };
                    if reaches && (depth == 0 || self.matches(node, &rule.target)) {
                        out.push((owner, *rule));
                    }
                }
            }
            at = self.parent.get(owner).copied().flatten();
            depth += 1;
        }
        out
    }

    /// Lower the font sizes the rules name for the nodes whose text overflowed; whether any
    /// changed.
    fn relax(&mut self) -> bool {
        let mut changed = false;
        let overflow = std::mem::take(&mut self.overflow);
        for node in overflow {
            for (owner, rule) in self.rules_for(node) {
                if !matches!(rule.kind.as_str(), "primFontSz" | "secFontSz") {
                    continue;
                }
                let Some(current) = self.value_set(node, &rule.kind) else {
                    continue;
                };
                let floor = if rule.value.is_finite() { rule.value } else { 1.0 };
                if current - 1.0 < floor - 1e-9 {
                    continue;
                }
                let lowered = current - 1.0;
                // A rule stated for other nodes lowers them all as one (list1's parentText).
                let mut members = if owner == node {
                    vec![node]
                } else {
                    self.targets(owner, &rule.target)
                };
                for (kind, group) in &self.equal {
                    if *kind == rule.kind && group.contains(&node) {
                        members.extend(group.iter().copied());
                    }
                }
                for m in members {
                    let cap = self.caps.entry((m, rule.kind.as_str())).or_insert(f64::INFINITY);
                    if lowered < *cap {
                        *cap = lowered;
                        changed = true;
                    }
                }
                break;
            }
        }
        changed
    }

    fn placed(&self) -> Geometry {
        let nodes = (0..self.p.tree.nodes.len())
            .map(|n| {
                let b = self.boxes.get(n).copied().flatten()?;
                let shape = self.p.resolved.get(n).and_then(|r| r.shape);
                let rotation = shape.map_or(0.0, |s| s.rotation);
                let emu = |v: f64| v * EMU_PER_MM;
                let upright = Rect {
                    x: emu(b.x),
                    y: emu(b.y),
                    width: emu(b.w),
                    height: emu(b.h),
                };
                let turned = quarter_turned(rotation);
                let frame = if turned {
                    Rect {
                        x: upright.x + (upright.width - upright.height) / 2.0,
                        y: upright.y + (upright.height - upright.width) / 2.0,
                        width: upright.height,
                        height: upright.width,
                    }
                } else {
                    upright
                };
                let is_text = self.algorithm(n) == "tx";
                let text = is_text.then(|| {
                    let (l, t, r, bottom) = self.text_box(n, b.w, b.h);
                    let (cw, ch) = if turned { (b.h, b.w) } else { (b.w, b.h) };
                    // The text box's centre, turned with the shape about its centre.
                    let (dx, dy) = ((l + r) / 2.0 - cw / 2.0, (t + bottom) / 2.0 - ch / 2.0);
                    let (dx, dy) = turn(dx, dy, rotation);
                    let (tw, th) = if turned {
                        (bottom - t, r - l)
                    } else {
                        (r - l, bottom - t)
                    };
                    Rect {
                        x: emu(b.x + b.w / 2.0 + dx - tw / 2.0),
                        y: emu(b.y + b.h / 2.0 + dy - th / 2.0),
                        width: emu(tw),
                        height: emu(th),
                    }
                });
                Some(Placed {
                    frame,
                    rotation,
                    text,
                    font_size: is_text.then(|| self.largest_size(n)),
                    margins: is_text.then(|| self.margins(n).map(|v| v * EMU_PER_PT)),
                    style: is_text.then(|| self.style(n)),
                    path: self
                        .paths
                        .get(n)
                        .cloned()
                        .flatten()
                        .map(|p| p.into_iter().map(|(x, y)| (emu(x), emu(y))).collect()),
                })
            })
            .collect();
        Geometry { nodes }
    }
}

fn is_font(kind: &str) -> bool {
    matches!(kind, "primFontSz" | "secFontSz")
}

fn point_matches(filter: PointFilter, kind: PointKind) -> bool {
    match filter {
        PointFilter::All => true,
        PointFilter::Document => kind == PointKind::Document,
        PointFilter::Node | PointFilter::NonAssistant | PointFilter::Normal => {
            matches!(kind, PointKind::Node) || (filter == PointFilter::Node && kind == PointKind::Assistant)
        }
        PointFilter::Assistant | PointFilter::NonNormal => kind == PointKind::Assistant,
        PointFilter::ParentTransition => kind == PointKind::ParentTransition,
        PointFilter::SiblingTransition => kind == PointKind::SiblingTransition,
        PointFilter::Presentation => kind == PointKind::Presentation,
    }
}
