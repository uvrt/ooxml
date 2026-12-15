//! Owns: the layout facts about the shapes an edit touched, each with the change that
//! resolves it (pptx-agent 0.1's `edit/feedback.py`, `layout_facts`), measured against the
//! slide's own other shapes, never against a rule of taste:
//! - `near_alignment`: a box (a shape with a fill or an outline) whose edge or centre is 1-3 pt
//!   off a line that two or more of its neighbours in the same column or row are exactly on,
//!   one of them a box like it, while it is exactly on none of theirs;
//! - `uneven_gap`: in a row or column of like boxes, one gap that differs (by 1-12 pt, or up
//!   to half the gap) from the gap the others agree on -- four or more boxes, or three boxes
//!   with text -- where moving the touched box alone makes them agree;
//! - `text_size`: a paragraph of a touched box whose size differs from the size every like
//!   box (same geometry, size and fill, as many paragraphs) has there -- unless the touched
//!   box states its size and the others inherit theirs;
//! - `label_distance`: a label (a one-line text box without fill) more than twice as far from
//!   its marker (a small box without text; matched one to one, nearest first) as the other
//!   labels of its kind are from theirs, and 8 pt more -- when at most a fifth of them are
//!   that far, and no line ends nearer.
//!
//! "Like" is the same preset with width and height within 12%. Each shape comes in as a
//! [`LayoutBox`] (lengths EMU), the slide's line ends beside them.
//!
//! Must not: read a part or resolve a size or a fill (the caller hands them in), or say a
//! fact in a reply's words beyond the fact's own text ([`LayoutFact::fix_text`]).

use ooxml_base::pyfmt::{fixed6_trimmed, repr_float, round2};
use std::collections::HashSet;

/// EMU per point.
const PT: f64 = 12_700.0;
/// Equal within this: the rounding of points a tool wrote.
const SAME: f64 = 0.1 * PT;
/// Edges and centres this close to a line, but not on it, are near-misses.
const ALIGN_MIN: f64 = PT;
const ALIGN_WITHIN: f64 = 3.0 * PT;
/// Neighbours farther apart than this are not checked for alignment.
const ALIGN_REACH: f64 = 36.0 * PT;
/// Gaps within this of each other agree.
const GAP_SAME: f64 = PT;
/// A gap that differs from the others by more than this share of theirs, and more than
/// [`GAP_CHOICE`], is a choice.
const GAP_SHARE: f64 = 0.5;
const GAP_CHOICE: f64 = 12.0 * PT;
/// Like shapes: width and height within this fraction of each other.
const LIKE: f64 = 0.12;
/// A label is far when its gap exceeds the usual by this factor and by [`LABEL_EXTRA`].
const LABEL_FACTOR: f64 = 2.0;
const LABEL_EXTRA: f64 = 8.0 * PT;
/// ... and only when at most this share of the set is that far.
const LABEL_OUTLIERS: f64 = 0.2;
/// The largest anchor, either side, and the largest label box.
const ANCHOR_MAX: f64 = 60.0 * PT;
const LABEL_MAX_HEIGHT: f64 = 40.0 * PT;

/// What a box is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxKind {
    /// `p:sp`.
    Shape,
    /// `p:pic`.
    Picture,
    /// A graphic frame.
    Frame,
}

/// One shape of the slide, as the facts weigh it (0.1's `_Box`): lines, connectors and
/// groups are not boxes.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBox {
    /// Its address (`256.5`).
    pub id: String,
    /// What it is.
    pub kind: BoxKind,
    /// Its drawn bounds: left, top, right, bottom, EMU.
    pub bounds: (f64, f64, f64, f64),
    /// Its text, trimmed (a shape's; empty for any other kind).
    pub text: String,
    /// Its preset (`picture` and `graphic_frame` for those kinds).
    pub preset: Option<String>,
    /// Whether it is a placeholder.
    pub placeholder: bool,
    /// Whether it is drawn with a fill or a visible outline.
    pub filled: bool,
    /// Each paragraph's size, points (the size most of its characters have; `None` for a
    /// paragraph without text); `None` for no text, or text autofit may shrink.
    pub sizes: Option<Vec<Option<f64>>>,
    /// Whether a run with text states its own size.
    pub explicit_size: bool,
    /// Its fill as compared (a solid fill's colour as written, else its kind).
    pub fill: Option<String>,
    /// The groups it is in, innermost first, by address.
    pub groups: Vec<String>,
}

impl LayoutBox {
    fn w(&self) -> f64 {
        self.bounds.2 - self.bounds.0
    }

    fn h(&self) -> f64 {
        self.bounds.3 - self.bounds.1
    }

    fn edge(&self, name: Edge) -> f64 {
        let (x0, y0, x1, y1) = self.bounds;
        match name {
            Edge::Left => x0,
            Edge::Center => f64::midpoint(x0, x1),
            Edge::Right => x1,
            Edge::Top => y0,
            Edge::Middle => f64::midpoint(y0, y1),
            Edge::Bottom => y1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

impl Edge {
    fn said(self) -> &'static str {
        match self {
            Edge::Center => "centre",
            Edge::Middle => "middle",
            Edge::Left => "left edge",
            Edge::Right => "right edge",
            Edge::Top => "top edge",
            Edge::Bottom => "bottom edge",
        }
    }
}

/// The kind of a fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FactKind {
    /// A label far from its marker.
    LabelDistance,
    /// A text size unlike its like shapes'.
    TextSize,
    /// An uneven gap in a row or column.
    UnevenGap,
    /// A near-miss of an alignment line.
    NearAlignment,
}

impl FactKind {
    /// Its name, as a reply says it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            FactKind::LabelDistance => "label_distance",
            FactKind::TextSize => "text_size",
            FactKind::UnevenGap => "uneven_gap",
            FactKind::NearAlignment => "near_alignment",
        }
    }
}

/// One fact: what, about which shape, and the change that resolves it.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutFact {
    /// Its kind.
    pub kind: FactKind,
    /// The shape (or paragraph) the fix changes.
    pub shape: String,
    /// How far off, EMU (text_size: points).
    pub amount: f64,
    /// The change: `x`/`y` (points, for `ppt_set_shape`) or `size` (`ppt_format_text`).
    pub fix: Vec<(&'static str, f64)>,
    /// The fact in words.
    pub text: String,
}

impl LayoutFact {
    /// The fix as the call that makes it: `ppt_set_shape 257.12 y=150`.
    #[must_use]
    pub fn fix_text(&self) -> String {
        let tool = if self.fix.iter().any(|(k, _)| *k == "size") {
            "ppt_format_text"
        } else {
            "ppt_set_shape"
        };
        let args: Vec<String> = self
            .fix
            .iter()
            .map(|(k, v)| format!("{k}={}", fixed6_trimmed(*v)))
            .collect();
        format!("{tool} {} {}", self.shape, args.join(" "))
    }
}

/// Points, two decimals, as 0.1 says a length.
fn pt(value: f64) -> f64 {
    round2(value / PT)
}

/// `value` as Python's `str` of a float says it.
fn said(value: f64) -> String {
    repr_float(value)
}

fn like(a: &LayoutBox, b: &LayoutBox) -> bool {
    if a.preset != b.preset {
        return false;
    }
    let close = |p: f64, q: f64| (p - q).abs() <= LIKE * p.max(q);
    close(a.w(), b.w()) && close(a.h(), b.h())
}

fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    a1.min(b1) - a0.max(b0)
}

/// The layout facts about the shapes `touched` (addresses) among `boxes`, largest first, at
/// most `limit`; `line_ends` the slide's lines' and connectors' end points. A touched group
/// counts its members as touched.
#[must_use]
pub fn layout_facts(
    boxes: &[LayoutBox],
    line_ends: &[(f64, f64)],
    touched: &[String],
    limit: usize,
) -> Vec<LayoutFact> {
    let wanted: HashSet<&str> = touched.iter().map(String::as_str).collect();
    let touched_ids: HashSet<&str> = boxes
        .iter()
        .filter(|b| wanted.contains(b.id.as_str()) || b.groups.iter().any(|g| wanted.contains(g.as_str())))
        .map(|b| b.id.as_str())
        .collect();
    if touched_ids.is_empty() {
        return Vec::new();
    }
    let touched_boxes: Vec<&LayoutBox> = boxes.iter().filter(|b| touched_ids.contains(b.id.as_str())).collect();
    let mut facts = label_distances(&touched_ids, boxes, line_ends);
    facts.extend(text_sizes(&touched_ids, boxes));
    facts.extend(uneven_gaps(&touched_ids, boxes));
    facts.extend(near_alignment(&touched_boxes, boxes));
    // one fact per shape (the first kind found, in the order above), largest first
    let mut out: Vec<LayoutFact> = Vec::new();
    for fact in facts {
        if out.iter().all(|f| f.shape != fact.shape) {
            out.push(fact);
        }
    }
    out.sort_by(|a, b| a.kind.cmp(&b.kind).then(b.amount.total_cmp(&a.amount)));
    out.truncate(limit);
    out
}

// -- near alignment ---------------------------------------------------------------------------

fn near_alignment(touched: &[&LayoutBox], boxes: &[LayoutBox]) -> Vec<LayoutFact> {
    let mut facts = Vec::new();
    for s in touched {
        // boxes with a fill or an outline: a plain text box goes where its text belongs
        if s.placeholder || !s.filled {
            continue;
        }
        for (axis, edges) in [
            (0, [Edge::Left, Edge::Center, Edge::Right]),
            (1, [Edge::Top, Edge::Middle, Edge::Bottom]),
        ] {
            let Some(neighbours) = column_of(s, boxes, axis) else {
                continue;
            };
            if edges
                .iter()
                .any(|&e| neighbours.iter().any(|t| (s.edge(e) - t.edge(e)).abs() <= SAME))
            {
                continue; // already on a line with a neighbour
            }
            let mut best: Option<(Edge, &LayoutBox, f64, Vec<&LayoutBox>)> = None;
            for &edge in &edges {
                for t in &neighbours {
                    let delta = s.edge(edge) - t.edge(edge);
                    if !(ALIGN_MIN..=ALIGN_WITHIN).contains(&delta.abs()) {
                        continue;
                    }
                    let on_line: Vec<&LayoutBox> = neighbours
                        .iter()
                        .copied()
                        .filter(|u| (u.edge(edge) - t.edge(edge)).abs() <= SAME)
                        .collect();
                    if on_line.len() < 2 || !on_line.iter().any(|u| like(s, u) && u.filled) {
                        continue; // not a line of shapes like this one
                    }
                    if best.as_ref().is_none_or(|b| delta.abs() < b.2.abs()) {
                        best = Some((edge, t, delta, on_line));
                    }
                }
            }
            let Some((edge, _, delta, on_line)) = best else {
                continue;
            };
            let (key, from) = if axis == 0 {
                ("x", s.bounds.0)
            } else {
                ("y", s.bounds.1)
            };
            let side = match (axis, delta > 0.0) {
                (0, true) => "right of",
                (0, false) => "left of",
                (_, true) => "below",
                (_, false) => "above",
            };
            let named: Vec<&str> = on_line.iter().take(3).map(|u| u.id.as_str()).collect();
            facts.push(LayoutFact {
                kind: FactKind::NearAlignment,
                shape: s.id.clone(),
                amount: delta.abs(),
                fix: vec![(key, pt(from - delta))],
                text: format!(
                    "{}: {} {} pt {side} the line {} are on",
                    s.id,
                    edge.said(),
                    said(pt(delta.abs())),
                    named.join(", ")
                ),
            });
        }
    }
    facts
}

/// The boxes in `s`'s column (axis 0: above and below it) or row (axis 1), at any distance,
/// placeholders left out; `None` with fewer than two, or none within reach.
fn column_of<'b>(s: &LayoutBox, boxes: &'b [LayoutBox], axis: usize) -> Option<Vec<&'b LayoutBox>> {
    let (sx0, sy0, sx1, sy1) = s.bounds;
    let mut neighbours: Vec<(&LayoutBox, f64)> = Vec::new();
    for t in boxes {
        if std::ptr::eq(t, s) || t.placeholder {
            continue;
        }
        let (tx0, ty0, tx1, ty1) = t.bounds;
        let (across, gap) = if axis == 0 {
            (overlap(sx0, sx1, tx0, tx1), (ty0 - sy1).max(sy0 - ty1))
        } else {
            (overlap(sy0, sy1, ty0, ty1), (tx0 - sx1).max(sx0 - tx1))
        };
        if across > 0.0 && gap >= 0.0 {
            neighbours.push((t, gap));
        }
    }
    let nearest = neighbours.iter().map(|(_, gap)| *gap).fold(f64::INFINITY, f64::min);
    (neighbours.len() >= 2 && nearest <= ALIGN_REACH).then(|| neighbours.into_iter().map(|(t, _)| t).collect())
}

// -- uneven gaps ------------------------------------------------------------------------------

fn gaps_of(members: &[&LayoutBox], axis: usize) -> Vec<f64> {
    members
        .windows(2)
        .filter_map(|w| match w {
            [p, m] if axis == 0 => Some(m.bounds.0 - p.bounds.2),
            [p, m] => Some(m.bounds.1 - p.bounds.3),
            _ => None,
        })
        .collect()
}

/// Rows (axis 0: left to right) or columns (axis 1) of like boxes, three or more.
fn lines_of(boxes: &[LayoutBox], axis: usize) -> Vec<Vec<&LayoutBox>> {
    let candidates: Vec<&LayoutBox> = boxes.iter().filter(|b| !b.placeholder && b.filled).collect();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for b in &candidates {
        if seen.contains(b.id.as_str()) {
            continue;
        }
        let mut members: Vec<&LayoutBox> = candidates
            .iter()
            .copied()
            .filter(|c| {
                like(b, c)
                    && if axis == 0 {
                        (c.edge(Edge::Middle) - b.edge(Edge::Middle)).abs() <= SAME * 5.0
                    } else {
                        (c.edge(Edge::Center) - b.edge(Edge::Center)).abs() <= SAME * 5.0
                    }
            })
            .collect();
        if members.len() < 3 {
            continue;
        }
        members.sort_by(|p, q| {
            let key = |c: &LayoutBox| if axis == 0 { c.bounds.0 } else { c.bounds.1 };
            key(p).total_cmp(&key(q))
        });
        if gaps_of(&members, axis).iter().any(|g| *g < 0.0) {
            continue;
        }
        seen.extend(members.iter().map(|m| m.id.as_str()));
        out.push(members);
    }
    out
}

fn uneven_gaps(touched: &HashSet<&str>, boxes: &[LayoutBox]) -> Vec<LayoutFact> {
    let mut facts = Vec::new();
    for axis in [0, 1] {
        for members in lines_of(boxes, axis) {
            let gaps = gaps_of(&members, axis);
            if gaps.len() == 2 {
                facts.extend(two_gaps(touched, &members, &gaps, axis));
                continue;
            }
            // the gap most others agree with (the first of the most); none: data positions
            let agreeing_with = |g: f64| gaps.iter().filter(|o| (g - **o).abs() <= GAP_SAME).count();
            let mut agree = match gaps.first() {
                Some(first) => *first,
                None => continue,
            };
            for &gap in &gaps {
                if agreeing_with(gap) > agreeing_with(agree) {
                    agree = gap;
                }
            }
            let agreeing = agreeing_with(agree);
            if agreeing < 2 || agreeing == gaps.len() || agreeing * 2 < gaps.len() {
                continue;
            }
            // the gaps that differ: (index, gap)
            let off: Vec<(usize, f64)> = gaps
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, g)| (g - agree).abs() > GAP_SAME)
                .collect();
            if off
                .iter()
                .any(|(_, g)| (g - agree).abs() > (GAP_SHARE * agree).max(GAP_CHOICE))
            {
                continue; // a different gap on purpose
            }
            let last = gaps.len() - 1;
            let fix = match off.as_slice() {
                [(only, g)] if *only == last => members.last().map(|m| (*m, agree - g)),
                [(0, g)] => members.first().map(|m| (*m, g - agree)),
                [(a, ga), (b, gb)] if *b == a + 1 && ((ga - agree) + (gb - agree)).abs() <= GAP_SAME => {
                    members.get(*b).map(|m| (*m, agree - ga))
                }
                _ => None,
            };
            let Some((mover, shift)) = fix else {
                continue;
            };
            if !touched.contains(mover.id.as_str()) {
                continue;
            }
            let (key, from) = if axis == 0 {
                ("x", mover.bounds.0)
            } else {
                ("y", mover.bounds.1)
            };
            let worst = off.iter().map(|(_, g)| (g - agree).abs()).fold(0.0, f64::max);
            let first_off = off.first().map_or(agree, |(_, g)| *g);
            facts.push(LayoutFact {
                kind: FactKind::UnevenGap,
                shape: mover.id.clone(),
                amount: worst,
                fix: vec![(key, pt(from + shift))],
                text: format!(
                    "{}: gap {} pt where its {} like shapes have {} pt",
                    mover.id,
                    said(pt(first_off)),
                    members.len(),
                    said(pt(agree))
                ),
            });
        }
    }
    facts
}

/// Three like boxes with text whose two gaps differ a little: the touched one moves to make
/// them equal.
fn two_gaps(touched: &HashSet<&str>, members: &[&LayoutBox], gaps: &[f64], axis: usize) -> Vec<LayoutFact> {
    let ([first, middle, last], [g0, g1]) = (members, gaps) else {
        return Vec::new();
    };
    if !members.iter().all(|m| !m.text.is_empty()) {
        return Vec::new();
    }
    let difference = g1 - g0;
    if !(GAP_SAME < difference.abs() && difference.abs() <= (GAP_SHARE * g0.min(*g1)).max(GAP_CHOICE)) {
        return Vec::new();
    }
    let (mover, shift, other) = if touched.contains(last.id.as_str()) {
        (last, -difference, *g0)
    } else if touched.contains(first.id.as_str()) {
        (first, difference, *g1)
    } else if touched.contains(middle.id.as_str()) {
        (middle, difference / 2.0, f64::midpoint(*g0, *g1))
    } else {
        return Vec::new();
    };
    let (key, from) = if axis == 0 {
        ("x", mover.bounds.0)
    } else {
        ("y", mover.bounds.1)
    };
    vec![LayoutFact {
        kind: FactKind::UnevenGap,
        shape: mover.id.clone(),
        amount: difference.abs(),
        fix: vec![(key, pt(from + shift))],
        text: format!(
            "{}: the gaps in its row of 3 like shapes are {} and {} pt; this makes both {}",
            mover.id,
            said(pt(*g0)),
            said(pt(*g1)),
            said(pt(other))
        ),
    }]
}

// -- text sizes -------------------------------------------------------------------------------

fn text_sizes(touched: &HashSet<&str>, boxes: &[LayoutBox]) -> Vec<LayoutFact> {
    let mut facts = Vec::new();
    // shapes with a fill or an outline: a plain text box's size goes with its role
    let texted: Vec<&LayoutBox> = boxes
        .iter()
        .filter(|b| !b.text.is_empty() && !b.placeholder && b.filled)
        .collect();
    for s in &texted {
        if !touched.contains(s.id.as_str()) {
            continue;
        }
        let Some(mine) = &s.sizes else {
            continue;
        };
        let others: Vec<(&LayoutBox, &Vec<Option<f64>>)> = texted
            .iter()
            .filter(|b| !std::ptr::eq(**b, *s) && like(s, b) && b.fill == s.fill)
            .filter_map(|b| b.sizes.as_ref().filter(|t| t.len() == mine.len()).map(|t| (*b, t)))
            .collect();
        if others.len() < 2 {
            continue;
        }
        if s.explicit_size && !others.iter().any(|(b, _)| b.explicit_size) {
            continue; // a size just set, the others inherited
        }
        for (index, size) in mine.iter().enumerate() {
            let column: Vec<Option<f64>> = others.iter().map(|(_, t)| t.get(index).copied().flatten()).collect();
            let (Some(size), Some(Some(common))) = (size, column.first()) else {
                continue;
            };
            if column.iter().any(|c| *c != Some(*common)) {
                continue; // the others do not agree
            }
            if (size - common).abs() < 0.5 {
                continue;
            }
            let target = if mine.len() == 1 {
                s.id.clone()
            } else {
                format!("{}/p{index}", s.id)
            };
            facts.push(LayoutFact {
                kind: FactKind::TextSize,
                text: format!(
                    "{target}: text {} pt where its {} like shapes have {} pt",
                    fixed6_trimmed(*size),
                    others.len(),
                    fixed6_trimmed(*common)
                ),
                shape: target,
                amount: (size - common).abs(),
                fix: vec![("size", *common)],
            });
            break;
        }
    }
    facts
}

// -- labels and anchors -----------------------------------------------------------------------

fn edge_gap(a: &LayoutBox, b: &LayoutBox) -> f64 {
    let dx = (b.bounds.0 - a.bounds.2).max(a.bounds.0 - b.bounds.2).max(0.0);
    let dy = (b.bounds.1 - a.bounds.3).max(a.bounds.1 - b.bounds.3).max(0.0);
    dx.hypot(dy)
}

fn gap_to_point(label: &LayoutBox, (x, y): (f64, f64)) -> f64 {
    let dx = (x - label.bounds.2).max(label.bounds.0 - x).max(0.0);
    let dy = (y - label.bounds.3).max(label.bounds.1 - y).max(0.0);
    dx.hypot(dy)
}

fn label_distances(touched: &HashSet<&str>, boxes: &[LayoutBox], line_ends: &[(f64, f64)]) -> Vec<LayoutFact> {
    let anchors: Vec<&LayoutBox> = boxes
        .iter()
        .filter(|b| {
            b.text.is_empty()
                && !b.placeholder
                && b.kind == BoxKind::Shape
                && b.filled
                && b.w() <= ANCHOR_MAX
                && b.h() <= ANCHOR_MAX
        })
        .collect();
    let labels: Vec<&LayoutBox> = boxes
        .iter()
        .filter(|b| {
            !b.text.is_empty()
                && !b.placeholder
                && b.kind == BoxKind::Shape
                && !b.filled
                && b.h() <= LABEL_MAX_HEIGHT
                && !b.text.contains('\n')
        })
        .collect();
    if anchors.len() < 3 || labels.len() < 3 {
        return Vec::new();
    }
    // labels are compared with labels of their own kind: one text size and height (in order
    // of first appearance)
    let mut kinds: Vec<((u64, i64), Vec<&LayoutBox>)> = Vec::new();
    for label in labels {
        let Some(Some(size)) = label.sizes.as_ref().and_then(|s| s.first()).copied() else {
            continue;
        };
        let key = (size.to_bits(), (label.h() / PT).round_ties_even() as i64);
        match kinds.iter_mut().find(|(k, _)| *k == key) {
            Some((_, group)) => group.push(label),
            None => kinds.push((key, vec![label])),
        }
    }
    let mut facts = Vec::new();
    for (_, group) in kinds {
        if group.len() >= 3 && group.iter().any(|l| touched.contains(l.id.as_str())) {
            facts.extend(far_labels(touched, &group, &anchors, line_ends));
        }
    }
    facts
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let at = |i: usize| values.get(i).copied().unwrap_or_default();
    if n % 2 == 1 {
        at(n / 2)
    } else {
        f64::midpoint(at((n / 2).saturating_sub(1)), at(n / 2))
    }
}

fn far_labels(
    touched: &HashSet<&str>,
    labels: &[&LayoutBox],
    anchors: &[&LayoutBox],
    line_ends: &[(f64, f64)],
) -> Vec<LayoutFact> {
    // labels and markers matched one to one, nearest first (a stable sort: ties keep the
    // label, then the marker, order)
    let mut candidates: Vec<(f64, usize, usize)> = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        for (j, anchor) in anchors.iter().enumerate() {
            candidates.push((edge_gap(label, anchor), i, j));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut used_labels, mut used_anchors) = (HashSet::new(), HashSet::new());
    let mut pairs: Vec<(&LayoutBox, &LayoutBox, f64)> = Vec::new();
    for (gap, i, j) in candidates {
        if used_labels.contains(&i) || used_anchors.contains(&j) {
            continue;
        }
        used_labels.insert(i);
        used_anchors.insert(j);
        if let (Some(label), Some(anchor)) = (labels.get(i), anchors.get(j)) {
            pairs.push((label, anchor, gap));
        }
    }
    if pairs.len() < 3 {
        return Vec::new();
    }
    let usual = median(&mut pairs.iter().map(|p| p.2).collect::<Vec<_>>());
    let far = pairs
        .iter()
        .filter(|p| p.2 > usual * LABEL_FACTOR && p.2 - usual >= LABEL_EXTRA)
        .count();
    if far as f64 > (LABEL_OUTLIERS * pairs.len() as f64).max(1.0) {
        return Vec::new(); // not one set of labels beside markers
    }
    let mut facts = Vec::new();
    for &(label, anchor, gap) in &pairs {
        if !touched.contains(label.id.as_str()) {
            continue;
        }
        if gap <= usual * LABEL_FACTOR || gap - usual < LABEL_EXTRA {
            continue;
        }
        let nearest = anchors.iter().copied().reduce(|best, a| {
            if edge_gap(label, a) < edge_gap(label, best) {
                a
            } else {
                best
            }
        });
        if !nearest.is_some_and(|n| std::ptr::eq(n, anchor)) {
            continue; // its nearest marker has another label
        }
        if line_ends.iter().any(|end| gap_to_point(label, *end) < gap) {
            continue; // it may label the end of a line
        }
        // move the label straight toward its anchor until the gap is the usual one
        let (lx, ly) = (label.edge(Edge::Center), label.edge(Edge::Middle));
        let (ax, ay) = (anchor.edge(Edge::Center), anchor.edge(Edge::Middle));
        let (dx, dy) = (ax - lx, ay - ly);
        let distance = Some(dx.hypot(dy)).filter(|d| *d != 0.0).unwrap_or(1.0);
        let step = gap - usual;
        let (nx, ny) = (
            label.bounds.0 + dx / distance * step,
            label.bounds.1 + dy / distance * step,
        );
        facts.push(LayoutFact {
            kind: FactKind::LabelDistance,
            shape: label.id.clone(),
            amount: gap - usual,
            fix: vec![("x", pt(nx)), ("y", pt(ny))],
            text: format!(
                "{}: {} pt from its marker {}; the other {} labels like it are about {} pt from theirs",
                label.id,
                said(pt(gap)),
                anchor.id,
                pairs.len() - 1,
                said(pt(usual))
            ),
        });
    }
    facts
}

#[cfg(test)]
mod tests;
