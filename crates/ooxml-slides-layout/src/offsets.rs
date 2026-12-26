//! Owns: the offset alike shapes share ([`Offsets`], [`decide`]; decision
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
//! A slide may draw hundreds of alike shapes (a heat map), each near a line: what stands in line
//! with a shape, and its place among its own kind, are worked out once, whoever asks.
//!
//! Must not: choose which shapes are siblings, or say a fact.

use crate::items::Rect;
use std::collections::HashMap;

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

/// Values in order, to count those equal to one without looking at each.
pub(crate) struct Counted(Vec<f64>);

impl Counted {
    pub(crate) fn of(values: impl Iterator<Item = f64>) -> Counted {
        let mut values: Vec<f64> = values.collect();
        values.sort_by(f64::total_cmp);
        work::add(values.len());
        Counted(values)
    }

    /// How many are `value`, to [`SAME`].
    pub(crate) fn on(&self, value: f64) -> usize {
        work::add(1);
        let upto = self.0.partition_point(|v| v - value <= SAME);
        upto - self.0.partition_point(|v| v - value < -SAME)
    }
}

/// A shape's seat among its own kind, and how many of them come before it in its line.
type Place = Option<(Seat, usize)>;

/// The patterns among a slide's shapes (or one group's), what each asks worked out once.
pub struct Offsets<'a> {
    shapes: Vec<Placed<'a>>,
    /// By shape and whether across: the plain shapes in line with it, nearest first.
    beside: HashMap<(usize, bool), Vec<usize>>,
    /// By shape and edge.
    places: HashMap<(usize, &'static str), Place>,
}

impl<'a> Offsets<'a> {
    /// The patterns among `shapes`.
    #[must_use]
    pub fn of(shapes: Vec<Placed<'a>>) -> Offsets<'a> {
        Offsets {
            shapes,
            beside: HashMap::new(),
            places: HashMap::new(),
        }
    }

    /// The pattern of the shape `of` set off the line of `from` by its `edge`, if its offset is
    /// one: the alike shapes' offsets within `band`.
    pub fn shared(&mut self, of: usize, from: usize, edge: &'static str, band: f64) -> Option<Shared<Seat>> {
        let (mine, line) = (*self.shapes.get(of)?, *self.shapes.get(from)?);
        if !mine.plain || !line.plain {
            return None;
        }
        work::add(self.shapes.len());
        let own = same_kind(&mine, &line);
        let (mut kin, mut lines) = (Vec::new(), Vec::new());
        for (index, p) in self.shapes.iter().enumerate() {
            if p.plain
                && (if own {
                    same_kind(&mine, p)
                } else {
                    alike(&mine, p) && !same_kind(&line, p)
                })
            {
                kin.push(index);
            }
            lines.push(alike(&line, p) && !same_kind(&mine, p));
        }
        let seats: Vec<Seat> = if own {
            let before = self.place(of, edge)?.1;
            let places = kin.into_iter().filter_map(|index| self.place(index, edge));
            places.filter(|(_, b)| *b == before).map(|(seat, _)| seat).collect()
        } else {
            kin.into_iter()
                .filter_map(|index| self.seat(index, &lines, edge))
                .collect()
        };
        let by = seats.iter().find(|s| s.shape == of)?.by;
        if by.abs() <= SAME {
            return None;
        }
        decide(seats.into_iter().map(|s| (s, s.by)).collect(), by, band)
    }

    /// The shape `of` off the nearest in line with it of those that are `lines`.
    fn seat(&mut self, of: usize, lines: &[bool], edge: &str) -> Option<Seat> {
        let is_line = |v: &usize| {
            work::add(1);
            lines.get(*v) == Some(&true)
        };
        let line = self.beside(of, across(edge)).iter().copied().find(is_line)?;
        self.seat_off(of, line, edge)
    }

    fn seat_off(&self, of: usize, line: usize, edge: &str) -> Option<Seat> {
        Some(Seat {
            shape: of,
            line,
            by: edge_of(edge, self.shapes.get(of)?.bounds) - edge_of(edge, self.shapes.get(line)?.bounds),
        })
    }

    /// The plain shapes in line with `of`, nearest first (the first of those as near).
    fn beside(&mut self, of: usize, across: bool) -> &[usize] {
        let shapes = &self.shapes;
        self.beside.entry((of, across)).or_insert_with(|| {
            work::add(shapes.len());
            let Some(mine) = shapes.get(of).map(|p| p.bounds) else {
                return Vec::new();
            };
            let others = shapes.iter().enumerate().filter(|(index, p)| *index != of && p.plain);
            let mut found: Vec<(usize, f64)> = others
                .filter(|(_, p)| in_line(mine, p.bounds, across))
                .map(|(index, p)| (index, gap(mine, p.bounds, across)))
                .collect();
            found.sort_by(|a, b| a.1.total_cmp(&b.1));
            found.into_iter().map(|(index, _)| index).collect()
        })
    }

    /// The shape `of` among its own kind in its column or row: off the line most of the others
    /// are on (the nearest of those tied), and how many of them come before it.
    fn place(&mut self, of: usize, edge: &'static str) -> Place {
        if let Some(known) = self.places.get(&(of, edge)) {
            return *known;
        }
        let found = self.placed(of, edge);
        self.places.insert((of, edge), found);
        found
    }

    fn placed(&mut self, of: usize, edge: &str) -> Place {
        let mine = *self.shapes.get(of)?;
        let beside = self.beside(of, across(edge)).to_vec();
        let near = beside
            .into_iter()
            .filter_map(|index| Some((index, self.shapes.get(index)?)));
        let others: Vec<(usize, Rect)> = near
            .filter(|(_, p)| same_kind(&mine, p))
            .map(|(index, p)| (index, p.bounds))
            .collect();
        let edges = Counted::of(others.iter().map(|(_, b)| edge_of(edge, *b)));
        // (the first of those most are on: the nearest)
        let (line, _) = others
            .iter()
            .map(|(index, b)| (*index, edges.on(edge_of(edge, *b))))
            .min_by_key(|(_, on)| std::cmp::Reverse(*on))?;
        let along = |b: Rect| if across(edge) { b.1 } else { b.0 };
        let before = others.iter().filter(|(_, b)| along(*b) < along(mine.bounds)).count();
        Some((self.seat_off(of, line, edge)?, before))
    }
}

/// How many shapes and values were looked at, for the tests that hold it down.
pub(crate) mod work {
    #[cfg(test)]
    std::thread_local!(static DONE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

    #[cfg(test)]
    pub(crate) fn add(count: usize) {
        DONE.set(DONE.get() + count);
    }

    #[cfg(not(test))]
    pub(crate) fn add(_: usize) {}

    /// The work `of` does.
    #[cfg(test)]
    pub(crate) fn done(of: impl FnOnce()) -> usize {
        let before = DONE.get();
        of();
        DONE.get() - before
    }
}

#[cfg(test)]
mod tests;
