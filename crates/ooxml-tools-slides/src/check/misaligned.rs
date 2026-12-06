//! Owns: `check`'s deck alignment fact (`misaligned`, decision
//! `deck-check-misaligned-2026-12-06`): shapes that nearly line up with a sibling but are off
//! by a little -- an edge or centre more than 0.05 pt and at most [`BAND_PT`] from the line
//! its siblings share -- one entry per shape and axis, measured by the design facts' one
//! engine (`ooxml_slides_layout::facts::alignment`) among siblings: the shapes of one parent
//! (the slide's top level, or one group's members) held by one container (spacing's rule: the
//! innermost filled or outlined shape or picture behind a shape whose drawn extent it holds),
//! so a container is never measured against what it holds. A near miss between two
//! placeholders that both stand where their layout puts them (no frame of their own on the
//! slide) is the template's geometry, not the author's, and is left out; so is one between
//! shapes that are not neighbours on the line (side by side in a row for top, middle and
//! bottom; one above the other in a column for left, centre and right).
//!
//! The band is the render-width study's (2026-12-06): a card shifted 4 to 8 pt was missed when
//! the check said nothing. A near miss is advisory (an indented sub-item is one on purpose),
//! so it is said, never counted among the problems.
//!
//! Must not: judge an offset or move a shape.

use crate::check::spacing::{boxed, nest};
use crate::checks::Measuring;
use crate::read::design_facts::leaves;
use crate::read::sheet::Sheet;
use ooxml_base::pyfmt;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::facts::{alignment, Leaf};
use serde_json::{Map, Value};

/// The band, pt: an offset above 0.05 pt and up to this is a near miss.
pub(crate) const BAND_PT: f64 = 8.0;

/// Entries listed per slide; `misaligned_left_out` counts the rest.
const PER_SLIDE: usize = 12;

/// A shape covering the slide to within this share of each side is a background.
const BLEED: f64 = 0.02;

/// Said with the entries.
const NOTE: &str = "misaligned: a shape whose edge or centre is off the line its siblings share by more \
than 0.05 pt and at most 8 pt (the band a reader misses on a render: the render-width study); off: pt \
from the line (line: its first shape). Advisory: an intended offset (an indent) is fine; align with \
ppt_arrange where it is not";

/// The edges of one axis.
fn axis_of(edge: &str) -> &'static str {
    match edge {
        "left" | "center" | "right" => "x",
        _ => "y",
    }
}

/// Below this (EMU, 0.1 pt) two edges touch (the collision measurement's noise).
const TOUCH: f64 = 1270.0;

/// Whether two boxes (left, top, right, bottom) line up on `axis` as neighbours do: side by
/// side in a row for `y` (apart across, overlapping down), one above the other in a column for
/// `x`.
fn in_line(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), axis: &str) -> bool {
    let over_x = a.2.min(b.2) - a.0.max(b.0);
    let over_y = a.3.min(b.3) - a.1.max(b.1);
    if axis == "y" {
        over_x <= TOUCH && over_y > 0.0
    } else {
        over_y <= TOUCH && over_x > 0.0
    }
}

/// `check`'s alignment fact of slides `ids`: `misaligned` (with its note and
/// `misaligned_left_out`) only where any shape is.
pub(crate) fn misaligned_json(deck: &Deck, ids: &[u32], measuring: Measuring<'_>) -> Map<String, Value> {
    let (mut found, mut left_out) = (Vec::new(), 0);
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let Ok(all) = leaves(deck, entry, measuring) else {
            continue;
        };
        let Ok(sheet) = Sheet::of(deck, &entry.part) else {
            continue;
        };
        // the placeholders that stand where their layout or master puts them
        let inherited: Vec<String> = sheet
            .shapes()
            .into_iter()
            .filter(|s| s.placeholder.is_some() && s.xfrm().is_none())
            .filter_map(|s| Some(format!("{}.{}", entry.id, s.local?)))
            .collect();
        let entries = near_misses(&all, deck.size(), &inherited);
        left_out += entries.len().saturating_sub(PER_SLIDE);
        found.extend(entries.into_iter().take(PER_SLIDE));
    }
    let mut out = Map::new();
    if !found.is_empty() {
        out.insert("misaligned".into(), Value::from(found));
        if left_out > 0 {
            out.insert("misaligned_left_out".into(), Value::from(left_out));
        }
        out.insert("misaligned_note".into(), Value::from(NOTE));
    }
    out
}

/// The near misses among `leaves`, sibling group by sibling group (in the order their
/// first shape comes), one per shape and axis; none between two of the `inherited`
/// placeholders (where their layout puts them).
pub(crate) fn near_misses(leaves: &[Leaf], (width, height): (i64, i64), inherited: &[String]) -> Vec<Value> {
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let (width, height) = (width as f64, height as f64);
    let shown: Vec<&Leaf> = leaves
        .iter()
        .filter(|l| {
            let (x0, y0, x1, y1) = l.item.bounds;
            !(x0 <= width * BLEED
                && y0 <= height * BLEED
                && x1 >= width * (1.0 - BLEED)
                && y1 >= height * (1.0 - BLEED))
        })
        .collect();
    // each shape's sibling group: its parent path and its innermost container
    let boxes: Vec<Option<_>> = shown.iter().map(|l| boxed(&l.item, &l.id, None, true)).collect();
    let measured: Vec<_> = boxes.iter().flatten().collect();
    let held = nest(&measured);
    let mut holders = boxes.iter().map(|_| None::<String>).collect::<Vec<_>>();
    let mut k = 0;
    for (i, found) in boxes.iter().enumerate() {
        if found.is_some() {
            if let (Some(Some(h)), Some(slot)) = (held.get(k), holders.get_mut(i)) {
                *slot = measured.get(*h).map(|b| b.address.clone());
            }
            k += 1;
        }
    }
    let key = |i: usize| {
        let leaf = shown
            .get(i)
            .map(|l| l.item.path.split_last().map_or(&[][..], |(_, p)| p));
        (leaf, holders.get(i).cloned().flatten())
    };
    let mut groups: Vec<(Option<&[usize]>, Option<String>)> = Vec::new();
    for i in 0..shown.len() {
        if !groups.contains(&key(i)) {
            groups.push(key(i));
        }
    }
    let mut out = Vec::new();
    let mut said: Vec<(String, &'static str)> = Vec::new();
    for group_key in &groups {
        let group: Vec<Leaf> = shown
            .iter()
            .enumerate()
            .filter(|(i, _)| &key(*i) == group_key)
            .map(|(_, l)| (*l).clone())
            .collect();
        let (_, misses) = alignment(&group, BAND_PT * EMU_PER_POINT);
        for miss in misses {
            if inherited.contains(&miss.shape) && inherited.contains(&miss.other) {
                continue; // the template's geometry
            }
            let bounds = |id: &str| group.iter().find(|l| l.id == id).map(|l| l.item.bounds);
            let (Some(mine), Some(theirs)) = (bounds(&miss.shape), bounds(&miss.other)) else {
                continue;
            };
            if !in_line(mine, theirs, axis_of(miss.edge)) {
                continue; // not a row's or a column's neighbours: their edges meet by chance
            }
            let key = (miss.shape.clone(), axis_of(miss.edge));
            if said.contains(&key) {
                continue;
            }
            said.push(key);
            let mut entry = Map::new();
            entry.insert("shape".into(), Value::from(miss.shape));
            entry.insert("edge".into(), Value::from(miss.edge));
            entry.insert("line".into(), Value::from(miss.other));
            entry.insert("off".into(), Value::from(pyfmt::round(miss.offset / EMU_PER_POINT, 1)));
            out.push(Value::Object(entry));
        }
    }
    out
}
