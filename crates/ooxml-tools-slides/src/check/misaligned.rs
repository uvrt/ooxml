//! Owns: `check`'s deck alignment fact (`misaligned`, decision
//! `deck-check-misaligned-2026-12-06`): shapes that nearly line up with a sibling but are off
//! by a little -- an edge or centre more than 0.05 pt and at most [`BAND_PT`] from the line
//! its siblings share -- one entry per shape and axis, measured by the design facts' one
//! engine (`ooxml_slides_layout::facts::alignment`) among the shapes of one parent (the
//! slide's top level, or one group's members).
//!
//! The band is the render-width study's (2026-12-06): a card shifted 4 to 8 pt was missed when
//! the check said nothing. A near miss is advisory (an indented sub-item is one on purpose),
//! so it is said, never counted among the problems.
//!
//! Must not: judge an offset or move a shape.

use crate::checks::Measuring;
use crate::read::design_facts::leaves;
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

/// `check`'s alignment fact of slides `ids`: `misaligned` (with its note and
/// `misaligned_left_out`) only where any shape is.
pub(crate) fn misaligned_json(deck: &Deck, ids: &[u32], measuring: Measuring<'_>) -> Map<String, Value> {
    let (mut found, mut left_out) = (Vec::new(), 0);
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let Ok(all) = leaves(deck, entry, measuring) else {
            continue;
        };
        let entries = near_misses(&all, deck.size());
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
/// first shape comes), one per shape and axis.
pub(crate) fn near_misses(leaves: &[Leaf], (width, height): (i64, i64)) -> Vec<Value> {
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
    let mut parents: Vec<&[usize]> = Vec::new();
    for leaf in &shown {
        let parent = leaf.item.path.split_last().map_or(&[][..], |(_, p)| p);
        if !parents.contains(&parent) {
            parents.push(parent);
        }
    }
    let mut out = Vec::new();
    let mut said: Vec<(String, &'static str)> = Vec::new();
    for parent in parents {
        let group: Vec<Leaf> = shown
            .iter()
            .filter(|l| l.item.path.split_last().map_or(&[][..], |(_, p)| p) == parent)
            .map(|l| (*l).clone())
            .collect();
        let (_, misses) = alignment(&group, BAND_PT * EMU_PER_POINT);
        for miss in misses {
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
