//! Owns: a connector's end on a group. A group has no connection sites, and PowerPoint leaves
//! a line that names a group's own id where it was when the group moves; one glued to a
//! member follows it. So the end is glued to one of the group's members ([`joined`]): of the
//! members with a site on the side that faces the other end (or the side named), not covered
//! by another member there, the one whose site is nearest the other end. A group none of
//! whose members has a site gets a free end, in the middle of that side of the group. The
//! reply says which.
//!
//! Must not: route or glue (its parent does), or change the group.

use super::sites::{Side, Sited};
use super::{auto_sides, internal, Given};
use crate::args::Side as SideArg;
use crate::text::Found;
use ooxml_fonts::OfficeTables;
use ooxml_slides::Deck;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

/// A box on the slide: left, top, width, height, EMU.
type Box4 = (i64, i64, i64, i64);

/// What a reply says of an end left free at a group's edge.
const FREE: &str = "no member has a connection site: a free end at the group's edge, which does not follow it";

/// `ends` with each on a group put on one of its members, or at its edge; and what the reply
/// says of each (`end`, `group`, and `shape` or `free`). Without a group: as they are.
///
/// # Errors
/// Both ends in one group, one of them naming it.
pub(super) fn joined(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    ends: [Given; 2],
    field: &str,
) -> Result<([Given; 2], Vec<Value>), ToolError> {
    let sited = |end: &Given| match end {
        Given::Shape(found, _) => Sited::of(deck, office, found),
        Given::Point(..) => None,
    };
    let [first, second] = [sited(&ends[0]), sited(&ends[1])];
    let is_group = |s: &Option<Sited>| s.as_ref().is_some_and(Sited::is_group);
    let groups = [is_group(&first), is_group(&second)];
    if groups == [false, false] {
        return Ok((ends, Vec::new()));
    }
    apart(deck, &ends, groups, field)?;
    let boxes = [box_of(&ends[0], first.as_ref()), box_of(&ends[1], second.as_ref())];
    let facing = auto_sides(boxes[0], boxes[1]);
    let [from, to] = ends;
    let sides = [side_of(&from, facing.0), side_of(&to, facing.1)];
    let mut said = Vec::new();
    let mut put = |end: Given, k: usize| -> Result<Given, ToolError> {
        let (Given::Shape(found, _), Some(side)) = (&end, sides[k]) else {
            return Ok(end);
        };
        if !groups[k] {
            return Ok(Given::Shape(found.clone(), side));
        }
        let own = boxes[k].ok_or_else(|| internal("a group without a box"))?;
        let other = boxes[1 - k].map(|b| edge(b, sides[1 - k]));
        let goal = other.unwrap_or_else(|| edge(own, Some(side)));
        let name = ["from", "to"][k];
        let group = format!("{}.{}", found.sheet, found.local);
        Ok(match member(deck, office, found, side, goal) {
            Some((member, address)) => {
                said.push(json!({"end": name, "group": group, "shape": address}));
                Given::Shape(member, side)
            }
            None => {
                said.push(json!({"end": name, "group": group, "free": FREE}));
                let (x, y) = edge(own, Some(side));
                #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
                Given::Point(x as f64, y as f64)
            }
        })
    };
    let ends = [put(from, 0)?, put(to, 1)?];
    Ok((ends, said))
}

/// Refuses two ends in one group, one of them naming the group: a line from a group to itself.
fn apart(deck: &Deck, ends: &[Given; 2], groups: [bool; 2], field: &str) -> Result<(), ToolError> {
    let path = |end: &Given| match end {
        Given::Shape(found, _) => {
            let index = deck.shape_index(&found.part).ok()?;
            Some(index.find(&found.local)?.path.clone())
        }
        Given::Point(..) => None,
    };
    let (Some(a), Some(b)) = (path(&ends[0]), path(&ends[1])) else {
        return Ok(());
    };
    if !(groups[0] && b.starts_with(&a) || groups[1] && a.starts_with(&b)) {
        return Ok(());
    }
    Err(ToolError::refusal(
        Refusal::InvalidArguments,
        "both ends are in one group: name two of its members, or another shape",
        WayOut::one(Value::from("shape")),
    )
    .at(format!("{field}.to.shape")))
}

/// The box an end takes on the slide: its shape's, a point's own.
fn box_of(end: &Given, sited: Option<&Sited>) -> Option<Box4> {
    match end {
        #[allow(clippy::cast_possible_truncation, reason = "a point given in whole EMU")]
        Given::Point(x, y) => Some((*x as i64, *y as i64, 0, 0)),
        Given::Shape(..) => sited?.drawn,
    }
}

/// The side an end is put on: the one it names, else the one that `faces` the other end;
/// none for a point.
fn side_of(end: &Given, faces: SideArg) -> Option<SideArg> {
    match end {
        Given::Point(..) => None,
        Given::Shape(_, SideArg::Auto) => Some(faces),
        Given::Shape(_, side) => Some(*side),
    }
}

/// The middle of a box's side; of a point's box, the point.
fn edge((x, y, w, h): Box4, side: Option<SideArg>) -> (i64, i64) {
    match side {
        Some(SideArg::Top) => (x + w / 2, y),
        Some(SideArg::Bottom) => (x + w / 2, y + h),
        Some(SideArg::Left) => (x, y + h / 2),
        Some(SideArg::Right) => (x + w, y + h / 2),
        Some(SideArg::Auto) | None => (x + w / 2, y + h / 2),
    }
}

/// The member of the group `found` an end on `side` is glued to, and its address: the one
/// whose site there is nearest `goal`, of those not covered there by another member.
fn member(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    found: &Found,
    side: SideArg,
    goal: (i64, i64),
) -> Option<(Found, String)> {
    let index = deck.shape_index(&found.part).ok()?;
    let group = &index.find(&found.local)?.path;
    let members: Vec<(Found, Sited)> = index
        .shapes()
        .iter()
        .filter(|entry| entry.path.len() > group.len() && entry.path.starts_with(group))
        .filter_map(|entry| {
            let member = Found {
                part: found.part.clone(),
                sheet: found.sheet.clone(),
                local: entry.local.clone(),
            };
            let sited = Sited::at(deck, office, &member, &entry.path)?;
            (!sited.is_group()).then_some((member, sited))
        })
        .collect();
    let named = match side {
        SideArg::Top => Side::Top,
        SideArg::Bottom => Side::Bottom,
        SideArg::Left => Side::Left,
        SideArg::Right | SideArg::Auto => Side::Right,
    };
    let inside = |(px, py): (i64, i64), b: Option<Box4>| {
        b.is_some_and(|(x, y, w, h)| px > x && px < x + w && py > y && py < y + h)
    };
    let sites: Vec<(usize, bool, i128)> = members
        .iter()
        .enumerate()
        .filter_map(|(k, (_, sited))| {
            let at = sited.gluable(named)?;
            let covered = members
                .iter()
                .enumerate()
                .any(|(other, (_, s))| other != k && inside(at, s.drawn));
            let (dx, dy) = (i128::from(at.0 - goal.0), i128::from(at.1 - goal.1));
            Some((k, covered, dx * dx + dy * dy))
        })
        .collect();
    let (best, ..) = sites.into_iter().min_by_key(|(_, covered, far)| (*covered, *far))?;
    let (member, sited) = members.into_iter().nth(best)?;
    Some((member, sited.address))
}
