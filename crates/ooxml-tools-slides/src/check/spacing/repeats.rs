//! Owns: which of a slide's spacings the reply lists, and in what form. A gap that repeats is
//! one entry, so that a small gap repeated on purpose (each dot to its text) does not fill
//! the list before the one crowded gap:
//! - the same gap: of one kind, on one axis, edge or frame, within [`SAME`] of the group's
//!   smallest, and for two neighbours of the same make (text with text, text with a shape
//!   without, two shapes without);
//! - [`REPEATS`] or more are one entry with `count` and the nearest [`SHOWN`];
//! - the gaps that do not repeat and those that do are capped apart ([`Caps`]): a repeated
//!   gap never takes the place of another.
//!
//! Must not: say that a repeated gap is meant (it is a fact, not a judgement).

use super::{points, Spacing};
use serde_json::{Map, Value};

/// Gaps within this (EMU, a quarter of a point) of a group's smallest are the same.
const SAME: i64 = 3175;
/// So many of the same gap are one entry.
const REPEATS: usize = 3;
/// The places a repeated gap's entry names, nearest first.
const SHOWN: usize = 3;

/// The entries listed of one slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Caps {
    /// The gaps that do not repeat.
    single: usize,
    /// The repeated gaps.
    repeated: usize,
}

impl Caps {
    /// The entries of each slide in a check of `slides` of them: more where it is one.
    pub(super) fn of(slides: usize) -> Self {
        if slides == 1 {
            Self {
                single: 40,
                repeated: 20,
            }
        } else {
            Self {
                single: 12,
                repeated: 6,
            }
        }
    }
}

/// The entries of one slide.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Listed {
    /// As the reply has them, nearest first.
    pub entries: Vec<Value>,
    /// Whether one of them is a repeated gap.
    pub repeated: bool,
    /// The spacings that are in none of them.
    pub left_out: usize,
}

/// What the reply lists of a slide's spacings `found` (nearest first), as `caps` allow.
pub(super) fn listed(found: &[Spacing], caps: Caps) -> Listed {
    let mut out = Listed::default();
    let (mut single, mut repeated) = (0, 0);
    for line in lines(found) {
        let many = line.len() > 1;
        let (taken, cap) = if many {
            (&mut repeated, caps.repeated)
        } else {
            (&mut single, caps.single)
        };
        if *taken == cap {
            out.left_out += line.len();
            continue;
        }
        *taken += 1;
        out.repeated |= many;
        out.entries.extend(match line.as_slice() {
            [only] => Some(only.to_json()),
            all => repeated_json(all),
        });
    }
    out
}

/// `found` with each repeated gap's together, in the order found (a repeated gap where its
/// smallest is).
fn lines(found: &[Spacing]) -> Vec<Vec<&Spacing>> {
    let mut groups: Vec<Vec<(usize, &Spacing)>> = Vec::new();
    for one in found.iter().enumerate() {
        let same = |g: &Vec<(usize, &Spacing)>| g.first().is_some_and(|(_, first)| alike(first, one.1));
        match groups.iter_mut().find(|g| same(g)) {
            Some(group) => group.push(one),
            None => groups.push(vec![one]),
        }
    }
    let mut placed: Vec<Vec<(usize, &Spacing)>> = Vec::new();
    for group in groups {
        if group.len() < REPEATS {
            placed.extend(group.into_iter().map(|one| vec![one]));
        } else {
            placed.push(group);
        }
    }
    placed.sort_by_key(|line| line.first().map(|(at, _)| *at));
    placed
        .into_iter()
        .map(|line| line.into_iter().map(|(_, one)| one).collect())
        .collect()
}

/// Whether `one` is the same gap as the smallest of a group, `first`.
fn alike(first: &Spacing, one: &Spacing) -> bool {
    first.kind == one.kind
        && first.place == one.place
        && first.frame == one.frame
        && first.texts == one.texts
        && one.gap - first.gap <= SAME
}

/// A repeated gap's entry: how often, where, the smallest gap and the nearest places.
fn repeated_json(all: &[&Spacing]) -> Option<Value> {
    let first = all.first()?;
    let shown = all.iter().take(SHOWN);
    let mut out = Map::new();
    out.insert("count".into(), Value::from(all.len()));
    if let Some(frame) = first.frame {
        out.insert("clearance".into(), Value::from(frame));
    }
    if let Some(place) = first.place {
        let name = if first.kind == "between" { "axis" } else { "edge" };
        out.insert(name.into(), Value::from(place));
    }
    let gap = if first.kind == "inside" { "padding" } else { "gap" };
    out.insert(gap.into(), points(first.gap));
    if first.kind == "clearance" {
        let shapes: Vec<Value> = shown.flat_map(|s| s.shapes.first()).cloned().map(Value::from).collect();
        out.insert("shapes".into(), Value::from(shapes));
    } else {
        let pairs: Vec<Value> = shown.map(|s| Value::from(s.shapes.clone())).collect();
        out.insert("pairs".into(), Value::from(pairs));
    }
    Some(Value::Object(out))
}

#[cfg(test)]
mod tests;
