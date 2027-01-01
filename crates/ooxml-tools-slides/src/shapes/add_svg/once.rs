//! Owns: what of a drawing's reply says one fault once. `overflow` names a group too small: a text
//! of it past its own panel, or on what stands beside it, is that fault. Else `edges` names a text
//! past its form. What either tells is left out of the same reply's collisions ([`told`]).
//!
//! A text that also runs out another way, or further than the group is short, stays told: a line
//! too many costs less than a fault not seen.
//!
//! Must not: decide what `overflow` or `edges` find (`svg_design` and `listing` do).

use super::listing::SEEN;
use super::words::Words;
use super::{bounds, Box4, Kind, Node};
use crate::checks::Told;
use ooxml_drawingml::svg_design::{Form, Overflow};
use serde_json::Value;

/// The part of a line's height above its capitals and below its baseline, about.
const BARE: f64 = 0.2;

/// A text at or past an edge, as `edges` says it.
pub(super) struct Edge<'n> {
    pub text: &'n Node,
    /// What it stands on; `None`: the slide.
    pub form: Option<&'n Node>,
    /// Whether the edge is the bottom; else a side.
    pub down: bool,
    /// How far it is past.
    pub past: Option<f64>,
    pub said: Value,
}

/// How far the letters of `words` leave `room`, across and down, points.
fn leaves(words: &Words, room: Box4) -> [f64; 2] {
    let [left, top, right, bottom] = words.shown();
    let bare = words.size() * BARE;
    [
        (room[0] - left).max(right - room[2]),
        (room[1] - top - bare).max(bottom - bare - room[3]),
    ]
}

/// How much less room `group` has than it needs, across and down.
fn short(group: &Overflow) -> [f64; 2] {
    [group.needs.0 - group.has.0, group.needs.1 - group.has.1]
}

/// Whether a text that leaves a group's room by `by` does so no further than the group is short.
fn within(by: [f64; 2], group: &Overflow) -> bool {
    let fits = |(by, short): (f64, f64)| by <= SEEN || by <= short + 2.0 * SEEN;
    by.iter().any(|by| *by > SEEN) && by.into_iter().zip(short(group)).all(fits)
}

/// The group too small that `text` is in and `form` is the panel of.
fn group_of<'o>(text: &Node, form: &Node, overflow: &'o [Overflow]) -> Option<&'o Overflow> {
    let own = text
        .place
        .short
        .filter(|_| form.place.panel && form.place.short == text.place.short);
    overflow.get(own?)
}

/// Whether `overflow` tells `edge`.
pub(super) fn by_overflow(edge: &Edge<'_>, overflow: &[Overflow]) -> bool {
    let group = edge.form.and_then(|form| group_of(edge.text, form, overflow));
    group.zip(edge.past).is_some_and(|(group, past)| {
        let [across, down] = short(group);
        let short = if edge.down { down } else { across };
        past <= short + 2.0 * SEEN
    })
}

/// The collisions that `overflow` and the first of `edges`, which the reply lists, tell; the texts of
/// the others are told by their collisions.
pub(super) fn told(
    all: &[&Node],
    overflow: &[Overflow],
    (listed, more): (&[Edge<'_>], &[Edge<'_>]),
    address: &dyn Fn(&Node) -> String,
) -> Vec<Told> {
    let pair = |text: &Node, other: &Node, over_text: bool| Told {
        text: address(text),
        other: address(other),
        over_text,
    };
    let mut out = Vec::new();
    for edge in listed.iter().filter(|e| e.past.is_some()) {
        let (Some(form), Kind::Text(words)) = (edge.form, &edge.text.kind) else {
            continue;
        };
        let [across, down] = leaves(words, bounds(form));
        let other_way = if edge.down { across } else { down };
        // (`edges` goes by a form's box: how far past a round one it is, or where, the collision says)
        let boxed = matches!(&form.kind, Kind::Shape(s, _) if matches!(s.form, Form::Preset { name: "rect" | "roundRect", .. }));
        if boxed && other_way <= SEEN {
            out.push(pair(edge.text, form, false));
        }
    }
    for text in all {
        let (Kind::Text(words), Some(group)) = (&text.kind, text.place.short) else {
            continue;
        };
        let Some(group) = overflow.get(group).filter(|_| words.block.degrees == 0.0) else {
            continue;
        };
        let panel = all.iter().find(|form| group_of(text, form, overflow).is_some());
        if let Some(panel) = panel.filter(|p| within(leaves(words, bounds(p)), group)) {
            out.push(pair(text, panel, false));
        }
        // (one that is past another form too has a fault of its own)
        let past = |e: &Edge<'_>| e.text.id == text.id && e.past.is_some();
        let Some(room) = group.room.filter(|_| !listed.iter().chain(more).any(past)) else {
            continue;
        };
        let by = leaves(words, room);
        if !within(by, group) {
            continue;
        }
        // what a larger group would move away
        let moves = |other: &Node| {
            let stays = |place: [bool; 2]| by.iter().zip(place).any(|(by, stays)| *by > SEEN && stays);
            let beside = text.place.root.is_some() && other.place.root == text.place.root;
            beside && other.place.short != text.place.short && !stays(text.place.stays) && !stays(other.place.stays)
        };
        let apart = |b: Box4| b[0] >= room[2] || b[2] <= room[0] || b[1] >= room[3] || b[3] <= room[1];
        // (a text it runs over, or the next card, which hides it)
        let others = all.iter().filter(|n| !matches!(n.kind, Kind::Group(_)));
        let others = others.filter(|n| moves(n) && apart(bounds(n)));
        out.extend(others.map(|other| pair(text, other, true)));
    }
    out
}
