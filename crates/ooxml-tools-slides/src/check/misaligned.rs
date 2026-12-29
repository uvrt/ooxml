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
//! bottom; one above the other in a column for left, centre and right), and an icon tied to a table's
//! cell, which stands by its row.
//!
//! An offset that three or more alike siblings share ([`ooxml_slides_layout::offsets`]: labels
//! all 4 pt in from their boxes) is one entry that counts the others (`more`); an alike shape
//! near its line with another offset, none included, is told first, with the offset the others
//! have (`others_off`) and the `fix` that gives it that. A shape turned, in a group or a
//! placeholder is in no pattern and keeps an entry of its own.
//!
//! Two shapes centred on each other ([`centred`]) have their edges apart by design: neither is a
//! near miss of the other, and how far apart they are is no offset to share. One that strayed from
//! the middle its likes are on ([`strays`]: each title is level with its icon, the third 2 pt low)
//! is told first too, by its middle, with the `fix` that takes it back; what is near one of its
//! edges is not told beside it.
//!
//! The band is the render-width study's (2026-12-06): a card shifted 4 to 8 pt was missed when
//! the check said nothing. A near miss is advisory (an indented sub-item is one on purpose),
//! so it is said, never counted among the problems.
//!
//! Must not: judge an offset or move a shape.

use self::centred::{centred, strays};
use crate::check::spacing::{boxed, nest};
use crate::checks::Measuring;
use crate::read::design_facts::leaves;
use crate::read::sheet::Sheet;
use ooxml_base::pyfmt;
use ooxml_slides::cell_bond::CellBond;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_slides_layout::facts::{alignment, Leaf, NearMiss};
use ooxml_slides_layout::offsets::{across, in_line, Offsets, Seat};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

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

/// Said after it where an offset is shared.
const SHARED_NOTE: &str = ". more: others alike with the same offset: likely the design. others_off: what those \
alike are off by, as the fix makes this one";

/// The edges of one axis.
fn axis_of(edge: &str) -> &'static str {
    if across(edge) {
        "x"
    } else {
        "y"
    }
}

/// `check`'s alignment fact of slides `ids`: `misaligned` (with its note and
/// `misaligned_left_out`) only where any shape is.
pub(crate) fn misaligned_json(deck: &Deck, ids: &[u32], measuring: Measuring<'_>) -> Map<String, Value> {
    let (mut found, mut left_out) = (Vec::new(), 0);
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let Ok(mut all) = leaves(deck, entry, measuring) else {
            continue;
        };
        let Ok(sheet) = Sheet::of(deck, &entry.part) else {
            continue;
        };
        // (an icon in a table's cell stands by its row: `cell_icons`)
        let shapes = sheet.shapes().into_iter();
        let icons: Vec<Vec<usize>> = shapes
            .filter(|s| CellBond::of(s.element).is_some())
            .map(|s| s.path)
            .collect();
        all.retain(|leaf| !icons.iter().any(|icon| leaf.item.path.starts_with(icon)));
        // the placeholders that stand where their layout or master puts them
        let inherited: Vec<String> = sheet
            .shapes()
            .into_iter()
            .filter(|s| s.placeholder.is_some() && s.xfrm().is_none())
            .filter_map(|s| Some(format!("{}.{}", entry.id, s.local?)))
            .collect();
        let entries = near_misses(&all, deck.size(), &inherited);
        left_out += entries.iter().skip(PER_SLIDE).map(shapes_told).sum::<usize>();
        found.extend(entries.into_iter().take(PER_SLIDE));
    }
    let mut out = Map::new();
    if !found.is_empty() {
        let is_shared = |e: &Value| e.get("more").is_some() || e.get("others_off").is_some();
        let note = if found.iter().any(is_shared) {
            format!("{NOTE}{SHARED_NOTE}")
        } else {
            NOTE.to_owned()
        };
        out.insert("misaligned".into(), Value::from(found));
        if left_out > 0 {
            out.insert("misaligned_left_out".into(), Value::from(left_out));
        }
        out.insert("misaligned_note".into(), Value::from(note));
    }
    out
}

/// How many shapes an entry tells of.
pub(crate) fn shapes_told(entry: &Value) -> usize {
    let more = entry.get("more").and_then(Value::as_u64).unwrap_or_default();
    1 + usize::try_from(more).unwrap_or(usize::MAX - 1)
}

/// The near misses among `leaves`, sibling group by sibling group (in the order their
/// first shape comes), one per shape and axis, those
/// that depart from what others share first; none between two of the `inherited`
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
    let mut found = Vec::new();
    for group_key in &groups {
        let group: Vec<Leaf> = shown
            .iter()
            .enumerate()
            .filter(|(i, _)| &key(*i) == group_key)
            .map(|(_, l)| (*l).clone())
            .collect();
        let (_, mut misses) = alignment(&group, BAND_PT * EMU_PER_POINT);
        let leaf = |id: &str| group.iter().find(|l| l.id == id);
        misses.retain(|miss| {
            // the template's geometry; edges that meet by chance (no row's or column's neighbours);
            // those of two shapes centred on each other
            let inherited = inherited.contains(&miss.id) && inherited.contains(&miss.other);
            let across = across(miss.edge);
            let apart = |a: &Leaf, b: &Leaf| in_line(a.item.bounds, b.item.bounds, across) && !centred(a, b, across);
            !inherited && matches!((leaf(&miss.id), leaf(&miss.other)), (Some(a), Some(b)) if apart(a, b))
        });
        found.push((group, misses));
    }
    let strays = strays(&shown, found.iter().flat_map(|(_, misses)| misses));
    let (mut said, mut departing): (Vec<Of>, Vec<Value>) = strays.into_iter().unzip();
    let strayed: HashSet<Of> = said.iter().cloned().collect();
    let mut out = Vec::new();
    for (group, misses) in found {
        let patterns = patterns(&group, &misses, &mut said);
        departing.extend(patterns.departing);
        out.extend(patterns.shared);
        for miss in misses {
            let key = (miss.id.clone(), axis_of(miss.edge));
            let same = patterns.lines.contains(&(miss.id.clone(), miss.edge))
                && patterns.told.contains(&(miss.other.clone(), miss.edge));
            let off_a_stray = strayed.contains(&(miss.other.clone(), axis_of(miss.edge)));
            if same || off_a_stray || said.contains(&key) {
                continue;
            }
            said.push(key);
            out.push(entry(&miss.id, miss.edge, &miss.other, miss.offset));
        }
    }
    departing.extend(out);
    departing
}

/// What an entry is of: a shape and an axis.
type Of = (String, &'static str);

/// An entry: the shape, its edge, the shape on the line it is off, and by how much.
fn entry(shape: &str, edge: &str, line: &str, off: f64) -> Value {
    json!({"shape": shape, "edge": edge, "line": line, "off": pyfmt::round(off / EMU_PER_POINT, 1)})
}

/// The entry of a shape that is `off` where its likes are off by `others`, with the `fix` that gives
/// it their offset.
fn departing(leaf: &Leaf, edge: &str, line: &str, off: f64, others: f64) -> Value {
    let mut told = entry(&leaf.id, edge, line, off);
    if let Value::Object(told) = &mut told {
        let by = pyfmt::round(others / EMU_PER_POINT, 1);
        told.insert("others_off".into(), Value::from(by));
        let axis = axis_of(edge);
        let start = if axis == "x" {
            leaf.item.bounds.0
        } else {
            leaf.item.bounds.1
        };
        let to = pyfmt::round2((start - off + others) / EMU_PER_POINT);
        let fix = format!("ppt_set_shape {} {axis}={}", leaf.id, pyfmt::fixed6_trimmed(to));
        told.insert("fix".into(), Value::from(fix));
    }
    told
}

/// The offsets alike shapes of a sibling group share.
#[derive(Default)]
struct Patterns {
    /// An entry each.
    shared: Vec<Value>,
    /// The alike shapes that depart from one, an entry each.
    departing: Vec<Value>,
    /// The shapes whose edges the patterns are off, and those told of: a miss of one of the
    /// first off one of the second is the same fact.
    lines: HashSet<(String, &'static str)>,
    told: HashSet<(String, &'static str)>,
}

/// The patterns `misses` of `group` make, the shapes they tell of `said`.
fn patterns(group: &[Leaf], misses: &[NearMiss], said: &mut Vec<(String, &'static str)>) -> Patterns {
    let mut out = Patterns::default();
    let mut offsets = Offsets::of(group.iter().map(Leaf::placed).collect());
    let at = |id: &str| group.iter().position(|l| l.id == id);
    let id = |index: usize| group.get(index).map_or("", |l| l.id.as_str());
    for miss in misses {
        let axis = axis_of(miss.edge);
        if said.iter().any(|(id, a)| *id == miss.id && *a == axis) {
            continue;
        }
        let (Some(of), Some(from)) = (at(&miss.id), at(&miss.other)) else {
            continue;
        };
        let Some(pattern) = offsets.shared(of, from, miss.edge, BAND_PT * EMU_PER_POINT) else {
            continue;
        };
        // (one centred on its line's shape is off nothing)
        let free = |seat: &&Seat| {
            let pair = (group.get(seat.shape), group.get(seat.line));
            let level = matches!(pair, (Some(a), Some(b)) if centred(a, b, across(miss.edge)));
            !level && !said.iter().any(|(s, a)| s == id(seat.shape) && *a == axis)
        };
        let members: Vec<_> = pattern.members.iter().filter(free).collect();
        let Some(first) = members.first() else {
            continue;
        };
        let mut told = entry(id(first.shape), miss.edge, id(first.line), pattern.by);
        if let (Value::Object(told), true) = (&mut told, members.len() > 1) {
            told.insert("more".into(), Value::from(members.len() - 1));
        }
        out.shared.push(told);
        let others: Vec<_> = pattern.departing.iter().filter(free).collect();
        for seat in &others {
            let leaf = group.get(seat.shape);
            let told = leaf.map(|leaf| departing(leaf, miss.edge, id(seat.line), seat.by, pattern.by));
            out.departing.extend(told);
        }
        let settled: Vec<_> = members.into_iter().chain(others).copied().collect();
        for seat in settled {
            said.push((id(seat.shape).to_owned(), axis));
            out.lines.insert((id(seat.line).to_owned(), miss.edge));
            out.told.insert((id(seat.shape).to_owned(), miss.edge));
        }
    }
    out
}

mod centred;
