//! Owns: whether two shapes are centred on each other on an axis ([`centred`]): an icon and the
//! title beside it, a number over its label, a row's label and its lower bar. Their edges there are
//! off by half of what their sizes differ, which is no near miss. And which shape strayed from such
//! a middle, its likes being on theirs ([`strays`]). Decision `centred-no-near-miss-2026-12-29`; the
//! bounds are from the pairs of some 1,950 slides looked at.
//!
//! - Two shapes are centred where their boxes share a middle, to [`MIDDLE`] and to a quarter of what
//!   their sizes differ: two captions of one size half a point apart are off each other.
//! - What is seen of them must too, to [`LETTERS`]. Of a text drawn with neither fill nor outline
//!   that is its letters: a left-aligned one in a wide frame has them beside the frame's middle.
//! - Their sizes must say that it is meant: one is such a text, whose words made its size, or they
//!   are not alike ([`close`]). Boxes of 100 and 94 pt on one middle may be a slip.
//! - A text and its neighbour, the nearest shape in line with it, strayed from each other where they
//!   are off each other's middle and [`LIKES`] others like the two are centred, as far from each
//!   other. Those may be anywhere on the slide: each card holds a title of its own.
//!
//! Must not: judge a near miss that is no matter of a middle.

use super::{axis_of, departing, Of, BAND_PT};
use ooxml_slides::EMU_PER_POINT;
use ooxml_slides_layout::facts::{Leaf, NearMiss};
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::offsets::{across, close, in_line};
use ooxml_slides_layout::ItemKind;
use serde_json::Value;
use std::collections::HashMap;

/// Middles no farther apart are one (EMU, 0.8 pt): a web page's pixel is 0.75 pt, and a deck made
/// of one has its shapes on whole pixels.
const MIDDLE: f64 = 0.8 * EMU_PER_POINT;

/// Letters no farther off a middle look as if on it (EMU, 2 pt): up to 1.45 pt did, from 3.6 pt
/// on they did not.
const LETTERS: f64 = 2.0 * EMU_PER_POINT;

/// So many centred on their neighbours say that one like them strayed.
const LIKES: usize = 2;

/// Shapes are on one line, or as far apart as others, to this (EMU, a tenth of a point and a point).
const LEVEL: f64 = 0.1 * EMU_PER_POINT;
const APART: f64 = EMU_PER_POINT;

/// Where a box begins and ends `across` the slide, or down it.
fn span((left, top, right, bottom): Rect, across: bool) -> (f64, f64) {
    if across {
        (left, right)
    } else {
        (top, bottom)
    }
}

fn middle(rect: Rect, across: bool) -> f64 {
    let (from, to) = span(rect, across);
    f64::midpoint(from, to)
}

fn size(leaf: &Leaf, across: bool) -> f64 {
    let (from, to) = span(leaf.item.bounds, across);
    to - from
}

/// Whether a shape is a text drawn with neither fill nor outline.
fn bare(leaf: &Leaf) -> bool {
    let item = &leaf.item;
    item.kind == ItemKind::Shape && item.text && !item.opaque && !item.outlined
}

/// Whether `a` and `b` are centred on each other `across` the slide (one above the other), or down
/// it (side by side).
pub(super) fn centred(a: &Leaf, b: &Leaf, across: bool) -> bool {
    let seen = |leaf: &Leaf| leaf.item.line_boxes.unwrap_or(leaf.item.bounds);
    let apart = |p: Rect, q: Rect| (middle(p, across) - middle(q, across)).abs();
    let (p, q) = (size(a, across), size(b, across));
    apart(a.item.bounds, b.item.bounds) <= MIDDLE.min((p - q).abs() / 4.0)
        && apart(seen(a), seen(b)) <= LETTERS
        && (bare(a) || bare(b) || !close(p, q))
}

/// Whether two shapes have one look: the same preset and fill, and a width or a height alike.
fn alike(a: &Leaf, b: &Leaf) -> bool {
    (close(size(a, true), size(b, true)) || close(size(a, false), size(b, false)))
        && a.item.kind == b.item.kind
        && a.preset == b.preset
        && a.fill.as_ref().map(|f| &f.text) == b.fill.as_ref().map(|f| &f.text)
}

/// How far apart two shapes in line are.
fn away(a: &Leaf, b: &Leaf, across: bool) -> f64 {
    let (a, b) = (span(a.item.bounds, !across), span(b.item.bounds, !across));
    (b.0 - a.1).max(a.0 - b.1)
}

/// The place of the shape nearest to `shapes[of]` in line with it.
fn nearest(shapes: &[&Leaf], of: usize, across: bool) -> Option<usize> {
    let mine = shapes.get(of)?;
    let others = shapes.iter().enumerate().filter(|(i, _)| *i != of);
    let beside = others.filter(|(_, l)| in_line(mine.item.bounds, l.item.bounds, across));
    let far = |l: &Leaf| away(mine, l, across);
    let first = beside.min_by(|(_, a), (_, b)| far(a).total_cmp(&far(b)));
    first.map(|(i, _)| i)
}

/// The shapes that strayed from the middle their likes are on, among those a slide's near `misses` tell
/// of, each once with its entry; `shown` are the slide's shapes.
pub(super) fn strays<'m>(shown: &[&Leaf], misses: impl Iterator<Item = &'m NearMiss>) -> Vec<(Of, Value)> {
    // (those a fix can place: Leaf::placed)
    let shapes: Vec<&Leaf> = shown.iter().copied().filter(|l| l.placed().plain).collect();
    if !shapes.iter().any(|l| bare(l)) {
        return Vec::new();
    }
    let mut known: HashMap<(usize, bool), Option<usize>> = HashMap::new();
    let mut out: Vec<(Of, Value)> = Vec::new();
    for miss in misses.filter(|m| matches!(m.edge, "center" | "middle") && m.offset.abs() > MIDDLE) {
        let across = across(miss.edge);
        let mut neighbours = |of: usize| {
            let at = *known
                .entry((of, across))
                .or_insert_with(|| nearest(&shapes, of, across));
            Some((*shapes.get(of)?, *shapes.get(at?)?))
        };
        let of = shapes.iter().position(|l| l.id == miss.id);
        let pair = of.and_then(&mut neighbours).filter(|(a, b)| bare(a) || bare(b));
        let Some((it, other)) = pair else {
            continue;
        };
        let far = away(it, other, across);
        let like_it = (0..shapes.len()).filter(|i| shapes.get(*i).is_some_and(|l| alike(l, it)));
        let as_these = |(a, b): &(&Leaf, &Leaf)| {
            alike(b, other) && (away(a, b, across) - far).abs() <= APART && centred(a, b, across)
        };
        if like_it.filter_map(neighbours).filter(as_these).take(LIKES).count() < LIKES {
            continue;
        }
        // of the two the one that is level with a like of its own did not stray; else the text did
        let at = |l: &Leaf| middle(l.item.bounds, across);
        let level = |l: &Leaf| {
            let beside = |c: &Leaf| c.id != l.id && in_line(c.item.bounds, l.item.bounds, across);
            shapes
                .iter()
                .any(|c| (at(c) - at(l)).abs() <= LEVEL && beside(c) && alike(c, l))
        };
        let (stray, from) = match (level(it), level(other)) {
            (true, true) => continue,
            (true, false) => (other, it),
            (false, false) if bare(other) && !bare(it) => (other, it),
            _ => (it, other),
        };
        let (of, off) = ((stray.id.clone(), axis_of(miss.edge)), at(stray) - at(from));
        let near = off.abs() > MIDDLE && off.abs() <= BAND_PT * EMU_PER_POINT;
        if near && !out.iter().any(|(told, _)| *told == of) {
            out.push((of, departing(stray, miss.edge, &from.id, off, 0.0)));
        }
    }
    out
}
