//! Owns: the offset alike shapes share ([`shared`], [`decide`]; decision
//! equal-differences-once-2026-12-26): a row of labels all 4 pt in from their boxes is a design,
//! or one slip made on each, and either way one fact. A pattern is an offset at least [`LEAST`]
//! shapes have alike, equal to [`SAME`], and at least three quarters of the alike shapes that are
//! near their line at all; the ones near it that are not so depart from it. The one rule the
//! check's `misaligned` and a changing call's `layout` facts have.
//!
//! - A shape set beside another kind (a label over its box) is measured from the nearest of
//!   that kind it lines up with. One among its own kind (the third bar of a column) is measured
//!   from the line most of its column or row is on, and is alike the third of the other columns.
//! - Alike is the same preset and fill, and the same width or height to within 12%.
//! - A shape that is turned, in a group or a placeholder is in no pattern ([`Placed::plain`]):
//!   its box is not where a fix's `x` and `y` put it. A flipped one's is.
//!
//! Must not: choose which shapes are siblings, or say a fact.

use crate::items::Rect;

/// EMU per point.
const PT: f64 = 12_700.0;
/// Offsets are equal within this.
const SAME: f64 = 0.1 * PT;
/// The fewest shapes that make a pattern.
const LEAST: usize = 3;
/// Sizes are alike within this fraction.
const LIKE: f64 = 0.12;
/// Below this two edges touch.
const TOUCH: f64 = 0.1 * PT;

/// A shape as patterns are found among.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed<'a> {
    /// The box it draws, EMU.
    pub bounds: Rect,
    /// Its preset, or what else it is.
    pub preset: Option<&'a str>,
    /// Its fill as compared.
    pub fill: Option<&'a str>,
    /// Whether its box is its own frame on the slide.
    pub plain: bool,
}

/// A shape's offset from its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    /// The shape, by its place among the shapes given.
    pub shape: usize,
    /// The shape whose edge is its line.
    pub line: usize,
    /// Its edge less the line's, EMU.
    pub by: f64,
}

/// An offset several alike shapes have, and the alike shapes near their line that have another.
#[derive(Debug, Clone, PartialEq)]
pub struct Shared<T> {
    /// The offset.
    pub by: f64,
    /// Those that have it.
    pub members: Vec<T>,
    /// Those that depart from it.
    pub departing: Vec<T>,
}

/// Whether `by`, one of the offsets of `all` (each with its offset), is a pattern: those within
/// `band` of their line, or of the shared offset, are weighed; one farther off is placed
/// somewhere else altogether.
#[must_use]
pub fn decide<T>(all: Vec<(T, f64)>, by: f64, band: f64) -> Option<Shared<T>> {
    let near = all
        .into_iter()
        .filter(|(_, o)| o.abs() <= band + SAME || (o - by).abs() <= band + SAME);
    let (members, departing): (Vec<_>, Vec<_>) = near.partition(|(_, o)| (o - by).abs() <= SAME);
    let weighed = members.len() + departing.len();
    (members.len() >= LEAST && members.len() * 4 >= weighed * 3).then(|| Shared {
        by,
        members: members.into_iter().map(|(t, _)| t).collect(),
        departing: departing.into_iter().map(|(t, _)| t).collect(),
    })
}

/// Where a box has an edge (`left`, `center`, `right`, `top`, `middle`, `bottom`).
fn edge_of(edge: &str, (x0, y0, x1, y1): Rect) -> f64 {
    match edge {
        "left" => x0,
        "center" => f64::midpoint(x0, x1),
        "right" => x1,
        "top" => y0,
        "middle" => f64::midpoint(y0, y1),
        _ => y1,
    }
}

/// Whether an edge is one across the slide (`left`, `center`, `right`).
#[must_use]
pub fn across(edge: &str) -> bool {
    matches!(edge, "left" | "center" | "right")
}

/// Whether two boxes line up as neighbours do: one above the other in a column for an edge
/// `across` the slide, side by side in a row for one down it.
#[must_use]
pub fn in_line(a: Rect, b: Rect, across: bool) -> bool {
    let over_x = a.2.min(b.2) - a.0.max(b.0);
    let over_y = a.3.min(b.3) - a.1.max(b.1);
    if across {
        over_y <= TOUCH && over_x > 0.0
    } else {
        over_x <= TOUCH && over_y > 0.0
    }
}

/// Whether two widths or heights are alike.
pub(crate) fn close(p: f64, q: f64) -> bool {
    (p - q).abs() <= LIKE * p.max(q)
}

/// Whether two shapes are alike in (width, height), or `None` for another kind.
fn sizes_alike(a: &Placed<'_>, b: &Placed<'_>) -> Option<(bool, bool)> {
    let size = |p: &Placed<'_>| (p.bounds.2 - p.bounds.0, p.bounds.3 - p.bounds.1);
    let (a_size, b_size) = (size(a), size(b));
    (a.preset == b.preset && a.fill == b.fill).then(|| (close(a_size.0, b_size.0), close(a_size.1, b_size.1)))
}

fn alike(a: &Placed<'_>, b: &Placed<'_>) -> bool {
    sizes_alike(a, b).is_some_and(|(w, h)| w || h)
}

fn same_kind(a: &Placed<'_>, b: &Placed<'_>) -> bool {
    sizes_alike(a, b).is_some_and(|(w, h)| w && h)
}

/// How far apart two boxes in a line are along it.
fn gap(a: Rect, b: Rect, across: bool) -> f64 {
    if across {
        (b.1 - a.3).max(a.1 - b.3)
    } else {
        (b.0 - a.2).max(a.0 - b.2)
    }
}

/// The pattern of the shape `of` set off the line of `from` by its `edge`, if its offset is
/// one: the alike shapes' offsets within `band`.
#[must_use]
pub fn shared(shapes: &[Placed<'_>], of: usize, from: usize, edge: &str, band: f64) -> Option<Shared<Seat>> {
    let (mine, line) = (shapes.get(of)?, shapes.get(from)?);
    if !mine.plain || !line.plain {
        return None;
    }
    let plain = || shapes.iter().enumerate().filter(|(_, p)| p.plain);
    let seats: Vec<Seat> = if same_kind(mine, line) {
        let place = place_in_line(shapes, of, edge)?;
        plain()
            .filter(|(_, u)| same_kind(mine, u))
            .filter_map(|(index, _)| place_in_line(shapes, index, edge))
            .filter(|(_, before)| *before == place.1)
            .map(|(seat, _)| seat)
            .collect()
    } else {
        let lines: Vec<(usize, &Placed<'_>)> = plain().filter(|(_, v)| alike(line, v) && !same_kind(mine, v)).collect();
        plain()
            .filter(|(_, u)| alike(mine, u) && !same_kind(line, u))
            .filter_map(|(index, u)| {
                let beside = lines
                    .iter()
                    .filter(|(v, at)| *v != index && in_line(u.bounds, at.bounds, across(edge)));
                let distance = |at: &Placed<'_>| gap(u.bounds, at.bounds, across(edge));
                let (v, at) = beside.min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
                Some(Seat {
                    shape: index,
                    line: *v,
                    by: edge_of(edge, u.bounds) - edge_of(edge, at.bounds),
                })
            })
            .collect()
    };
    let by = seats.iter().find(|s| s.shape == of)?.by;
    if by.abs() <= SAME {
        return None;
    }
    decide(seats.into_iter().map(|s| (s, s.by)).collect(), by, band)
}

/// The shape `of` among its own kind in its column or row: off the line most of the others are
/// on (the nearest of those tied), and how many of them come before it.
fn place_in_line(shapes: &[Placed<'_>], of: usize, edge: &str) -> Option<(Seat, usize)> {
    let mine = shapes.get(of)?;
    let others: Vec<(usize, Rect)> = shapes
        .iter()
        .enumerate()
        .filter(|(index, p)| *index != of && p.plain && same_kind(mine, p))
        .map(|(index, p)| (index, p.bounds))
        .filter(|(_, bounds)| in_line(mine.bounds, *bounds, across(edge)))
        .collect();
    let on = |at: Rect| {
        let same = |b: &&(usize, Rect)| (edge_of(edge, b.1) - edge_of(edge, at)).abs() <= SAME;
        others.iter().filter(same).count()
    };
    let (line, at) = others.iter().copied().min_by(|a, b| {
        let distance = |at: Rect| gap(mine.bounds, at, across(edge));
        on(b.1)
            .cmp(&on(a.1))
            .then_with(|| distance(a.1).total_cmp(&distance(b.1)))
    })?;
    let along = |b: Rect| if across(edge) { b.1 } else { b.0 };
    let before = others.iter().filter(|(_, b)| along(*b) < along(mine.bounds)).count();
    let seat = Seat {
        shape: of,
        line,
        by: edge_of(edge, mine.bounds) - edge_of(edge, at),
    };
    Some((seat, before))
}

#[cfg(test)]
mod tests;
