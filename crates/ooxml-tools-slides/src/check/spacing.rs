//! Owns: `check`'s `spacing` on a deck (pptx-agent 0.1's `Slide.spacing` and
//! `spacing_json`): each slide's tightest spacings below a threshold, nearest first, measured
//! on what is drawn ([`spacings`]):
//! - **between**: two neighbours in the same container (or both on the slide) whose drawn
//!   extents face each other on one axis and overlap on the other, each shape's nearest on
//!   each side;
//! - **inside**: the padding from the content of a filled or outlined shape (or a picture)
//!   to each of its edges, the innermost container only, the nearest content per edge
//!   (`also` those within half a point of it);
//! - **clearance**: the nearest content to each footer, slide-number and date placeholder,
//!   and content passing the edge of the layout's content area (`gap` negative).
//!
//! A gap that repeats is one entry ([`repeats`]).
//!
//! What is drawn is the overlap check's measurement (`ooxml_slides_layout::measured_items`):
//! a shape with text and neither fill nor outline is its text's region, anything else its
//! box. Left out: overlaps (collisions), lines and connectors, shapes that draw nothing, a
//! shape covering the slide to within 2% of each side, a placeholder where its layout puts
//! it (to the content area).
//!
//! Must not: measure or judge a gap (a gap's meaning is the application's).

use self::repeats::Caps;
use crate::checks::{measured_slide, Measuring};
use crate::read::describe::slide_content_area;
use crate::read::sheet::Sheet;
use ooxml_base::pyfmt;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::{measured_items, Item, ItemKind};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// A rectangle on the slide, EMU: left, top, right, bottom.
type Rect = (f64, f64, f64, f64);

/// Said with the spacings: what an entry measures.
const NOTE: &str = "spacing: measured, nearest first, pt: between two neighbours on an axis; \
inside a filled or outlined shape, the content's padding to an edge; clearance to a footer, \
slide_number or date, or past the layout's content_area (gap < 0). Text as drawn, not its box. \
Overlaps are collisions; backgrounds, lines and connectors are left out. Cite the gap";
/// Added where a repeated gap is listed.
const REPEATED: &str = "; count: how often the same gap (within 0.25 pt) occurs, with its nearest pairs or shapes: \
measured, not judged";
/// Added where a check of several slides leaves some out.
const MORE: &str = "; spacing_left_out: a check of one slide lists more";

/// Below this (EMU, 0.1 pt) two edges touch: the collision measurement's noise.
const TOUCH: f64 = 1270.0;
/// Content this close (EMU, half a point) to an edge's nearest is listed with it.
const TIE: f64 = 6350.0;
/// A shape covering the slide to within this share of each side is a background.
const BLEED: f64 = 0.02;

/// The edges of a box, in the order they are measured.
const EDGES: [&str; 4] = ["left", "top", "right", "bottom"];

/// What a frame placeholder's type is called in an entry.
fn frame_name(kind: &str) -> Option<&'static str> {
    match kind {
        "ftr" => Some("footer"),
        "sldNum" => Some("slide_number"),
        "dt" => Some("date"),
        _ => None,
    }
}

/// A shape as spacing measures it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Boxed {
    /// Its address (`256.5`).
    pub address: String,
    /// Its place back to front.
    pub order: usize,
    /// What it draws: left, top, right, bottom.
    pub extent: Rect,
    /// Its box.
    pub bounds: Rect,
    /// Filled, outlined, or a picture: it can hold content.
    pub container: bool,
    /// A footer, slide-number or date placeholder: its name in an entry.
    pub frame: Option<&'static str>,
    /// Not a placeholder where its layout puts it.
    pub own_place: bool,
    /// Holds text.
    pub text: bool,
}

/// One spacing measured, EMU.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spacing {
    /// `between`, `clearance` or `inside`.
    kind: &'static str,
    /// The two neighbours; the container and its content; the content alone.
    shapes: Vec<String>,
    /// The distance, negative only past the content area's edge.
    gap: i64,
    /// The axis (`x`, `y`) or the edge.
    place: Option<&'static str>,
    /// The frame a clearance is to.
    frame: Option<&'static str>,
    /// Other content as near the edge.
    also: Vec<String>,
    /// Of two neighbours, how many hold text.
    texts: u8,
}

/// EMU as an entry says them: points, to a tenth.
fn points(gap: i64) -> Value {
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    Value::from(pyfmt::round(gap as f64 / EMU_PER_POINT, 1))
}

impl Spacing {
    /// The entry as the reply lists it, in points.
    fn to_json(&self) -> Value {
        let gap = points(self.gap);
        let mut out = Map::new();
        match (self.kind, self.shapes.as_slice()) {
            ("between", _) => {
                out.insert("between".into(), Value::from(self.shapes.clone()));
                out.insert("axis".into(), Value::from(self.place));
                out.insert("gap".into(), gap);
            }
            ("inside", [holder, shape]) => {
                out.insert("inside".into(), Value::from(holder.clone()));
                out.insert("shape".into(), Value::from(shape.clone()));
                out.insert("edge".into(), Value::from(self.place));
                out.insert("padding".into(), gap);
                if !self.also.is_empty() {
                    out.insert("also".into(), Value::from(self.also.clone()));
                }
            }
            _ => {
                out.insert("clearance".into(), Value::from(self.frame));
                out.insert("shape".into(), Value::from(self.shapes.first().cloned()));
                if let Some(edge) = self.place {
                    out.insert("edge".into(), Value::from(edge));
                }
                out.insert("gap".into(), gap);
            }
        }
        Value::Object(out)
    }
}

/// `check`'s `spacing` of slides `ids`: each slide's spacings below `below` points, nearest
/// first, a repeated gap once, as many as [`Caps`] says (`spacing_left_out` the rest), with
/// the note when any is listed.
pub(crate) fn spacing_json(deck: &Deck, ids: &[u32], measuring: Measuring<'_>, below: f64) -> Map<String, Value> {
    let below = (below * EMU_PER_POINT).round_ties_even();
    let caps = Caps::of(ids.len());
    let (mut found, mut left_out, mut repeated) = (Vec::new(), 0, false);
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let slide = repeats::listed(&slide_spacings(deck, entry, measuring, below), caps);
        left_out += slide.left_out;
        repeated |= slide.repeated;
        found.extend(slide.entries);
    }
    let mut out = Map::new();
    let listed = !found.is_empty();
    out.insert("spacing".into(), Value::from(found));
    if left_out > 0 {
        out.insert("spacing_left_out".into(), Value::from(left_out));
    }
    if listed {
        let mut note = NOTE.to_owned();
        if repeated {
            note.push_str(REPEATED);
        }
        if left_out > 0 && ids.len() > 1 {
            note.push_str(MORE);
        }
        out.insert("spacing_note".into(), Value::from(note));
    }
    out
}

/// The spacings `data`'s repeated gaps hold beyond one an entry.
pub(crate) fn repeats_more(data: &Map<String, Value>) -> usize {
    let entries = data.get("spacing").and_then(Value::as_array);
    let count = |e: &Value| e.get("count")?.as_u64().and_then(|n| usize::try_from(n).ok());
    entries
        .into_iter()
        .flatten()
        .filter_map(count)
        .map(|n| n.saturating_sub(1))
        .sum()
}

/// The spacings of the slide `entry` below `below` EMU; none where it cannot be resolved.
fn slide_spacings(deck: &Deck, entry: &SlideEntry, measuring: Measuring<'_>, below: f64) -> Vec<Spacing> {
    let Ok(sheet) = Sheet::of(deck, &entry.part) else {
        return Vec::new();
    };
    let shapes: HashMap<Vec<usize>, (String, Option<&'static str>, bool)> = sheet
        .shapes()
        .into_iter()
        .filter_map(|s| {
            let address = format!("{}.{}", entry.id, s.local.as_deref()?);
            let frame = s.placeholder_type().and_then(frame_name);
            let own_place = s.placeholder.is_none() || s.xfrm().is_some();
            Some((s.path.clone(), (address, frame, own_place)))
        })
        .collect();
    let Some(items) = measured_slide(deck, entry, measuring, |fitting, slide, context| {
        measured_items(fitting, slide, context)
    }) else {
        return Vec::new();
    };
    let boxes: Vec<Boxed> = items
        .iter()
        .filter_map(|item| {
            let (address, frame, own_place) = shapes.get(&item.path)?;
            boxed(item, address, *frame, *own_place)
        })
        .collect();
    let (width, height) = deck.size();
    let area = slide_content_area(deck, entry)
        .ok()
        .map(|(x, y, w, h)| rect_of(x, y, w, h));
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    spacings(&boxes, (width as f64, height as f64), area, below)
}

#[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
fn rect_of(x: i64, y: i64, w: i64, h: i64) -> Rect {
    (x as f64, y as f64, (x + w) as f64, (y + h) as f64)
}

/// `item` as spacing measures it; `None` for a line, a connector, or a shape that draws
/// nothing.
pub(crate) fn boxed(item: &Item, address: &str, frame: Option<&'static str>, own_place: bool) -> Option<Boxed> {
    if item.route.is_some() || item.kind == ItemKind::Connector {
        return None;
    }
    let visible = item.opaque || item.outlined;
    if !visible && !item.text && item.kind == ItemKind::Shape {
        return None;
    }
    let extent = match item.region {
        Some(region) if item.text && !visible => region,
        _ => item.bounds,
    };
    Some(Boxed {
        address: address.to_owned(),
        order: item.order,
        extent,
        bounds: item.bounds,
        container: visible && matches!(item.kind, ItemKind::Shape | ItemKind::Picture),
        frame,
        own_place,
        text: item.text,
    })
}

/// The spacings among `boxes` (back to front) on a slide of `size`, with the layout's
/// content `area`, below `below` EMU, nearest first.
pub(crate) fn spacings(boxes: &[Boxed], size: (f64, f64), area: Option<Rect>, below: f64) -> Vec<Spacing> {
    let shown: Vec<&Boxed> = boxes.iter().filter(|b| !background(b.bounds, size)).collect();
    let frames: Vec<&Boxed> = shown.iter().copied().filter(|b| b.frame.is_some()).collect();
    let content: Vec<&Boxed> = shown.iter().copied().filter(|b| b.frame.is_none()).collect();
    let parents = nest(&content);
    let mut found = between(&content, &parents, below);
    found.extend(padding(&content, &parents, below));
    found.extend(clearances(&frames, &content, below));
    if let Some(area) = area {
        found.extend(past_area(&content, &parents, area));
    }
    found.sort_by(|a, b| {
        a.gap
            .cmp(&b.gap)
            .then_with(|| a.kind.cmp(b.kind))
            .then_with(|| a.shapes.cmp(&b.shapes))
    });
    found
}

fn background(bounds: Rect, (width, height): (f64, f64)) -> bool {
    let (x0, y0, x1, y1) = bounds;
    x0 <= width * BLEED && y0 <= height * BLEED && x1 >= width * (1.0 - BLEED) && y1 >= height * (1.0 - BLEED)
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.0 >= outer.0 - TOUCH && inner.1 >= outer.1 - TOUCH && inner.2 <= outer.2 + TOUCH && inner.3 <= outer.3 + TOUCH
}

fn area_of(rect: Rect) -> f64 {
    (rect.2 - rect.0) * (rect.3 - rect.1)
}

/// Each shape's innermost container (by index into `boxes`): a container behind it whose
/// box holds what it draws, the smallest (the first of those tied).
pub(crate) fn nest(boxes: &[&Boxed]) -> Vec<Option<usize>> {
    boxes
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut best: Option<(usize, f64)> = None;
            for (j, other) in boxes.iter().enumerate() {
                if j == i
                    || !other.container
                    || other.order >= item.order
                    || !inside(item.extent, other.bounds)
                    || area_of(other.bounds) <= area_of(item.extent)
                {
                    continue;
                }
                let area = area_of(other.bounds);
                if best.is_none_or(|(_, held)| area < held) {
                    best = Some((j, area));
                }
            }
            best.map(|(j, _)| j)
        })
        .collect()
}

/// `(axis, gap)` where `a` and `b` face each other on one axis and overlap on the other;
/// `None` where they overlap or face on neither.
fn facing(a: Rect, b: Rect) -> Option<(&'static str, f64)> {
    let over_x = a.2.min(b.2) - a.0.max(b.0);
    let over_y = a.3.min(b.3) - a.1.max(b.1);
    if over_x > TOUCH && over_y > TOUCH {
        None
    } else if over_x > TOUCH {
        Some(("y", -over_y))
    } else if over_y > TOUCH {
        Some(("x", -over_x))
    } else {
        None
    }
}

#[allow(clippy::cast_possible_truncation, reason = "a slide's EMU are far below 2^53")]
fn whole(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// An axis and a gap on it, EMU.
type Gap = (&'static str, f64);
/// An axis and the side of it (1 after, -1 before).
type Side = (&'static str, i8);

fn between(boxes: &[&Boxed], parents: &[Option<usize>], below: f64) -> Vec<Spacing> {
    // each pair once, at the place it was first found (0.1's dict)
    let mut nearest: Vec<((String, String), Gap, u8)> = Vec::new();
    for (i, (item, parent)) in boxes.iter().zip(parents).enumerate() {
        let mut best: Vec<(Side, (f64, &Boxed))> = Vec::new();
        for (j, (other, theirs)) in boxes.iter().zip(parents).enumerate() {
            if j == i || theirs != parent {
                continue;
            }
            let Some((axis, gap)) = facing(item.extent, other.extent) else {
                continue;
            };
            let (mine, theirs) = if axis == "x" {
                (item.extent.0, other.extent.0)
            } else {
                (item.extent.1, other.extent.1)
            };
            let key = (axis, if theirs >= mine { 1 } else { -1 });
            match best.iter_mut().find(|(k, _)| *k == key) {
                Some((_, held)) if gap < held.0 => *held = (gap, *other),
                Some(_) => {}
                None => best.push((key, (gap, *other))),
            }
        }
        for ((axis, _), (gap, other)) in best {
            if gap >= below {
                continue;
            }
            let order = |b: &Boxed| {
                if axis == "y" {
                    (b.extent.1, b.extent.0)
                } else {
                    (b.extent.0, b.extent.1)
                }
            };
            let (first, second) = if order(other) < order(item) {
                (other, *item)
            } else {
                (*item, other)
            };
            let key = (first.address.clone(), second.address.clone());
            match nearest.iter_mut().find(|(k, ..)| *k == key) {
                Some((_, held, _)) => *held = (axis, gap),
                None => nearest.push((key, (axis, gap), u8::from(first.text) + u8::from(second.text))),
            }
        }
    }
    nearest
        .into_iter()
        .map(|((a, b), (axis, gap), texts)| Spacing {
            kind: "between",
            shapes: vec![a, b],
            gap: whole(gap.max(0.0)),
            place: Some(axis),
            frame: None,
            also: Vec::new(),
            texts,
        })
        .collect()
}

fn edge_gap(inner: Rect, outer: Rect, edge: &str) -> f64 {
    match edge {
        "left" => inner.0 - outer.0,
        "top" => inner.1 - outer.1,
        "right" => outer.2 - inner.2,
        _ => outer.3 - inner.3,
    }
}

fn padding(boxes: &[&Boxed], parents: &[Option<usize>], below: f64) -> Vec<Spacing> {
    let mut out = Vec::new();
    for (h, holder) in boxes.iter().enumerate() {
        let held: Vec<&Boxed> = boxes
            .iter()
            .zip(parents)
            .filter(|(_, p)| **p == Some(h))
            .map(|(b, _)| *b)
            .collect();
        if held.is_empty() {
            continue;
        }
        for edge in EDGES {
            let mut gaps: Vec<(f64, usize, &Boxed)> = held
                .iter()
                .map(|item| (edge_gap(item.extent, holder.bounds, edge), item.order, *item))
                .collect();
            gaps.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let Some(((gap, _, item), rest)) = gaps.split_first() else {
                continue;
            };
            let (gap, item) = (*gap, *item);
            if gap >= below {
                continue;
            }
            let also = rest
                .iter()
                .filter(|(g, _, _)| g - gap <= TIE)
                .map(|(_, _, other)| other.address.clone())
                .collect();
            out.push(Spacing {
                kind: "inside",
                shapes: vec![holder.address.clone(), item.address.clone()],
                gap: whole(gap.max(0.0)),
                place: Some(edge),
                frame: None,
                also,
                texts: 0,
            });
        }
    }
    out
}

fn clearances(frames: &[&Boxed], content: &[&Boxed], below: f64) -> Vec<Spacing> {
    let mut out = Vec::new();
    for frame in frames {
        let mut best: Option<(f64, &Boxed)> = None;
        for item in content {
            if let Some((_, gap)) = facing(item.extent, frame.bounds) {
                if best.is_none_or(|(held, _)| gap < held) {
                    best = Some((gap, item));
                }
            }
        }
        if let Some((gap, item)) = best.filter(|(gap, _)| *gap < below) {
            out.push(Spacing {
                kind: "clearance",
                shapes: vec![item.address.clone()],
                gap: whole(gap.max(0.0)),
                place: None,
                frame: frame.frame,
                also: Vec::new(),
                texts: 0,
            });
        }
    }
    out
}

fn past_area(content: &[&Boxed], parents: &[Option<usize>], area: Rect) -> Vec<Spacing> {
    let mut out = Vec::new();
    for (item, parent) in content.iter().zip(parents) {
        if parent.is_some() || !item.own_place {
            continue;
        }
        let over_x = item.extent.2.min(area.2) - item.extent.0.max(area.0);
        let over_y = item.extent.3.min(area.3) - item.extent.1.max(area.1);
        if over_x <= TOUCH || over_y <= TOUCH {
            continue; // beside the area, not in it: a title, a note
        }
        for edge in EDGES {
            let gap = edge_gap(item.extent, area, edge);
            if gap < -TOUCH {
                out.push(Spacing {
                    kind: "clearance",
                    shapes: vec![item.address.clone()],
                    gap: whole(gap),
                    place: Some(edge),
                    frame: Some("content_area"),
                    also: Vec::new(),
                    texts: 0,
                });
            }
        }
    }
    out
}

mod repeats;
#[cfg(test)]
mod tests;
