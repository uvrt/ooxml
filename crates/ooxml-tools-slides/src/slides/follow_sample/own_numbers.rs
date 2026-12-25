//! Owns: which numbers a shape is drawn by are one but for rounding ([`near`], under a tenth of
//! a point), and which of them a copy has of its own ([`own_names`]), unlike what its sample's
//! shape had when recorded. On an axis a size is told with the edge, or the middle, the copy
//! left where it was ([`Edge`]).
//!
//! Must not: decide whose a copy ends with ([`super::boxes`]).

use super::table::row_map;
use ooxml_slides::sample_boxes::Placed;
use std::collections::{BTreeMap, BTreeSet};

/// Under a tenth of a point (EMU): no change.
const TENTH: i64 = 1270;
/// The names of a box, taken together where only some of the slides state one.
pub(super) const BOX: [&str; 7] = ["x", "y", "w", "h", "rot", "fh", "fv"];

/// A number some slides have of their own, by the sample's shape's id and its name, with the
/// slides that do. A size's name says the edge it is measured from: `w@End`.
pub(super) type Own = BTreeMap<(String, String), BTreeSet<u32>>;

/// The place on an axis a copy left where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    Start,
    End,
    /// The middle, doubled.
    Middle,
}

pub(super) const EDGES: [Edge; 3] = [Edge::Start, Edge::End, Edge::Middle];

impl Edge {
    pub(super) fn at(self, start: i64, size: i64) -> i64 {
        match self {
            Edge::Start => start,
            Edge::End => start + size,
            Edge::Middle => 2 * start + size,
        }
    }

    /// The start of a `size` whose edge is `at`.
    pub(super) fn start(self, at: i64, size: i64) -> i64 {
        match self {
            Edge::Start => at,
            Edge::End => at - size,
            Edge::Middle => (at - size) / 2,
        }
    }

    pub(super) fn size(self, name: &str) -> String {
        format!("{name}@{self:?}")
    }

    /// Whether two places of it are one but for rounding.
    pub(super) fn same(self, a: i64, b: i64) -> bool {
        (a - b).abs() < if self == Edge::Middle { 2 * TENTH } else { TENTH }
    }

    /// The one that lies the same in the axes (start, size) `a` and `b`.
    pub(super) fn held(a: (i64, i64), b: (i64, i64)) -> Option<Edge> {
        EDGES.into_iter().find(|e| e.same(e.at(a.0, a.1), e.at(b.0, b.1)))
    }
}

/// Whether two values of `name` are one but for rounding.
pub(super) fn near(name: &str, a: &str, b: &str) -> bool {
    let by = match name {
        "x" | "y" | "w" | "h" => TENTH,
        // (a hundredth of a degree)
        "rot" => 600,
        _ if name.starts_with("a:") => 2,
        _ if is_numbered(name, 'c') || is_numbered(name, 'r') => TENTH,
        _ => return a == b,
    };
    let within = |a: &str, b: &str, by: i64| {
        let number = |v: &str| match v {
            "" if name == "rot" => Some(0),
            v => v.strip_prefix("val ").unwrap_or(v).trim().parse::<i64>().ok(),
        };
        number(a).zip(number(b)).is_some_and(|(a, b)| (a - b).abs() < by)
    };
    match (a.split_once(':'), b.split_once(':')) {
        // a group's offset and scale
        (Some((a, s)), Some((b, t))) => within(a, b, by) && within(s, t, 100),
        _ => a == b || within(a, b, by),
    }
}

/// Whether `name` is a column's (`c`) or a row's (`r`).
fn is_numbered(name: &str, of: char) -> bool {
    let number = name.strip_prefix(of).unwrap_or_default();
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}

/// `placed`'s start and size on an axis, where it states both.
pub(super) fn axis(placed: &Placed, (start, size): (&str, &str)) -> Option<(i64, i64)> {
    Some((placed.get(start).parse().ok()?, placed.get(size).parse().ok()?))
}

pub(super) fn has_box(placed: &Placed) -> bool {
    ["x", "y"].iter().all(|n| !placed.get(n).is_empty())
}

/// The names of the preset and its adjustments `placed` states.
pub(super) fn geometry(placed: &Placed) -> BTreeSet<&str> {
    placed.names().filter(|n| *n == "g" || n.starts_with("a:")).collect()
}

/// How many columns (`c`) or rows (`r`) are stated.
pub(super) fn count(placed: &Placed, of: char) -> usize {
    placed.names().filter(|n| is_numbered(n, of)).count()
}

/// The numbers the copy's `now` has of its own, unlike what its sample's `was` when recorded;
/// `rows` maps a table's rows to the sample's.
pub(super) fn own_names(now: &Placed, was: &Placed, rows: (bool, bool)) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut alone: BTreeSet<&str> = BTreeSet::from(["g", "lw", "lh", "lt", "crop"]);
    if has_box(now) && has_box(was) {
        alone.extend(["rot", "fh", "fv"]);
        for (start, size) in [("x", "w"), ("y", "h")] {
            let (Some(new), Some(old)) = (axis(now, (start, size)), axis(was, (start, size))) else {
                alone.insert(start);
                continue;
            };
            let resized = !Edge::Start.same(new.1, old.1);
            let edge = Edge::held(new, old).filter(|_| resized).unwrap_or(Edge::Start);
            if resized {
                out.push(edge.size(size));
            }
            if !edge.same(edge.at(new.0, new.1), edge.at(old.0, old.1)) {
                out.push(start.to_owned());
            }
        }
    } else if BOX.iter().any(|n| !near(n, now.get(n), was.get(n))) {
        out.push("box".to_owned());
    }
    if now.get("g") == was.get("g") {
        alone.extend(geometry(now));
        alone.extend(geometry(was));
    }
    let unlike = |n: &&str| !near(n, now.get(n), was.get(n));
    out.extend(alone.into_iter().filter(unlike).map(str::to_owned));
    if count(now, 'c') == count(was, 'c') {
        let columns = (0..count(now, 'c')).map(|n| format!("c{n}"));
        out.extend(columns.filter(|n| unlike(&n.as_str())));
        let from = row_map(count(was, 'r'), count(now, 'r'), rows.0, rows.1);
        for (n, source) in from.into_iter().enumerate() {
            let source = format!("r{source}");
            if !near(&source, now.get(&format!("r{n}")), was.get(&source)) {
                out.push(source);
            }
        }
    }
    out
}
