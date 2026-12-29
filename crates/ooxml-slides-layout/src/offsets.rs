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

/// Whether two widths or heights are alike: to within 12% of the larger.
#[must_use]
pub fn close(p: f64, q: f64) -> bool {
    (p - q).abs() <= LIKE * p.max(q)
}

/// What decides what a shape is alike to: a number for its preset and fill, and its size.
#[derive(Clone, Copy)]
struct Look {
    kind: usize,
    width: f64,
    height: f64,
    /// A number for all of it: the same for shapes of exactly the same look.
    number: usize,
}

fn alike(a: &Look, b: &Look) -> bool {
    a.kind == b.kind && (close(a.width, b.width) || close(a.height, b.height))
}

fn same_kind(a: &Look, b: &Look) -> bool {
    a.kind == b.kind && close(a.width, b.width) && close(a.height, b.height)
}

fn looks(shapes: &[Placed<'_>]) -> Vec<Look> {
    let (mut kinds, mut numbers) = (HashMap::new(), HashMap::new());
    let mut out = Vec::with_capacity(shapes.len());
    for p in shapes {
        let next = kinds.len();
        let kind = *kinds.entry((p.preset, p.fill)).or_insert(next);
        let (width, height) = (p.bounds.2 - p.bounds.0, p.bounds.3 - p.bounds.1);
        let next = numbers.len();
        let number = *numbers.entry((kind, width.to_bits(), height.to_bits())).or_insert(next);
        out.push(Look {
            kind,
            width,
            height,
            number,
        });
    }
    out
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

/// Every shape's seat among its own kind by one edge.
#[derive(Default)]
struct Places {
    /// By shape: how many of its kind come before it, where it is in a line of them.
    before: Vec<Option<usize>>,
    /// By how many come before: the seats, in the shapes' order.
    seats: Vec<Vec<Seat>>,
}

/// The patterns among a slide's shapes (or one group's), what each asks worked out once.
pub struct Offsets<'a> {
    shapes: Vec<Placed<'a>>,
    looks: Vec<Look>,
    /// By whether across, and shape: the plain shapes in line with it, nearest first.
    beside: HashMap<bool, Vec<Vec<usize>>>,
    /// By edge.
    places: HashMap<&'static str, Places>,
    /// By a look, its line's look and an edge: the seats of the shapes alike the first, off
    /// those alike the second.
    seats: HashMap<(usize, usize, &'static str), Vec<Seat>>,
}

impl<'a> Offsets<'a> {
    /// The patterns among `shapes`.
    #[must_use]
    pub fn of(shapes: Vec<Placed<'a>>) -> Offsets<'a> {
        Offsets {
            looks: looks(&shapes),
            shapes,
            beside: HashMap::new(),
            places: HashMap::new(),
            seats: HashMap::new(),
        }
    }

    /// The pattern of the shape `of` set off the line of `from` by its `edge`, if its offset is
    /// one: the alike shapes' offsets within `band`.
    pub fn shared(&mut self, of: usize, from: usize, edge: &'static str, band: f64) -> Option<Shared<Seat>> {
        if !self.shapes.get(of)?.plain || !self.shapes.get(from)?.plain {
            return None;
        }
        let (mine, line) = (*self.looks.get(of)?, *self.looks.get(from)?);
        let seats: Vec<Seat> = if same_kind(&mine, &line) {
            self.places
                .entry(edge)
                .or_insert_with(|| places(&self.shapes, &self.looks, edge));
            let places = self.places.get(edge)?;
            let there = places.seats.get((*places.before.get(of)?)?)?;
            work::add(there.len());
            let kin = |s: &&Seat| self.looks.get(s.shape).is_some_and(|look| same_kind(&mine, look));
            there.iter().filter(kin).copied().collect()
        } else {
            let asked = (mine.number, line.number, edge);
            if !self.seats.contains_key(&asked) {
                let seats = self.off_another(&mine, &line, edge);
                self.seats.insert(asked, seats);
            }
            let seats = self.seats.get(&asked)?;
            work::add(seats.len());
            seats.clone()
        };
        let by = seats.iter().find(|s| s.shape == of)?.by;
        if by.abs() <= SAME {
            return None;
        }
        decide(seats.into_iter().map(|s| (s, s.by)).collect(), by, band)
    }

    /// The seats of the shapes alike `mine`, each off the nearest in line with it of those
    /// alike `line`.
    fn off_another(&mut self, mine: &Look, line: &Look, edge: &str) -> Vec<Seat> {
        work::add(self.shapes.len());
        self.beside(across(edge));
        let is_line: Vec<bool> = self
            .looks
            .iter()
            .map(|v| alike(line, v) && !same_kind(mine, v))
            .collect();
        let beside = self.beside.get(&across(edge)).into_iter().flatten();
        let mut out = Vec::new();
        for (of, (look, beside)) in self.looks.iter().zip(beside).enumerate() {
            if !alike(mine, look) || same_kind(line, look) {
                continue;
            }
            let nearest = beside.iter().position(|v| is_line.get(*v) == Some(&true));
            work::add(nearest.unwrap_or(beside.len()));
            let nearest = nearest.and_then(|at| beside.get(at));
            out.extend(nearest.and_then(|line| seat(&self.shapes, of, *line, edge)));
        }
        out
    }

    /// For each shape the plain shapes in line with it, nearest first (the first of those as
    /// near); a shape that is not plain has none.
    fn beside(&mut self, across: bool) -> &[Vec<usize>] {
        let shapes = &self.shapes;
        self.beside.entry(across).or_insert_with(|| {
            let plain: Vec<(usize, Rect)> = shapes
                .iter()
                .enumerate()
                .filter(|(_, p)| p.plain)
                .map(|(index, p)| (index, p.bounds))
                .collect();
            let of = |(of, mine): (usize, &Placed<'_>)| {
                if !mine.plain {
                    return Vec::new();
                }
                work::add(plain.len());
                let others = plain
                    .iter()
                    .filter(|(index, at)| *index != of && in_line(mine.bounds, *at, across));
                let mut found: Vec<(usize, f64)> = others
                    .map(|(index, at)| (*index, gap(mine.bounds, *at, across)))
                    .collect();
                found.sort_by(|a, b| a.1.total_cmp(&b.1));
                found.into_iter().map(|(index, _)| index).collect()
            };
            shapes.iter().enumerate().map(of).collect()
        })
    }
}

fn seat(shapes: &[Placed<'_>], of: usize, line: usize, edge: &str) -> Option<Seat> {
    Some(Seat {
        shape: of,
        line,
        by: edge_of(edge, shapes.get(of)?.bounds) - edge_of(edge, shapes.get(line)?.bounds),
    })
}

/// Every shape's place among its own kind by `edge`.
fn places(shapes: &[Placed<'_>], looks: &[Look], edge: &str) -> Places {
    // sorted once: those in line with any shape then come in the order of their edges
    let all = shapes.iter().zip(looks).enumerate();
    let mut plain: Vec<Edged<'_>> = all
        .filter(|(_, (p, _))| p.plain)
        .map(|(index, (p, look))| (edge_of(edge, p.bounds), index, p.bounds, look))
        .collect();
    plain.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Places::default();
    let mut others = Vec::new();
    for (of, (mine, look)) in shapes.iter().zip(looks).enumerate() {
        let place = if mine.plain {
            place((of, mine.bounds, look), &plain, across(edge), &mut others)
        } else {
            None
        };
        out.before.push(place.map(|(_, before)| before));
        let Some((line, before)) = place else {
            continue;
        };
        if out.seats.len() <= before {
            out.seats.resize_with(before + 1, Vec::new);
        }
        if let Some(seats) = out.seats.get_mut(before) {
            seats.extend(seat(shapes, of, line, edge));
        }
    }
    out
}

/// A shape's edge, the shape, its box and its look.
type Edged<'l> = (f64, usize, Rect, &'l Look);

/// The shape whose edge is the line of `of` among its own kind in its column or row, and how
/// many of them come before it: the line most of the others are on, the nearest of those tied.
/// `plain` are in the order of their edges; `others` is room to work in.
fn place(
    (of, mine, look): (usize, Rect, &Look),
    plain: &[Edged<'_>],
    across: bool,
    others: &mut Vec<(f64, f64, usize)>,
) -> Option<(usize, usize)> {
    let along = |b: Rect| if across { b.1 } else { b.0 };
    others.clear();
    let mut before = 0;
    work::add(plain.len());
    for (edge, index, at, its) in plain {
        if *index != of && in_line(mine, *at, across) && same_kind(look, its) {
            others.push((*edge, gap(mine, *at, across), *index));
            before += usize::from(along(*at) < along(mine));
        }
    }
    // those on the line of each: from `first` up to `end`
    let (mut first, mut end) = (0, 0);
    let mut best: Option<(usize, f64, usize)> = None;
    for (at, away, index) in others.iter() {
        while others.get(first).is_some_and(|o| o.0 - at < -SAME) {
            first += 1;
        }
        while others.get(end).is_some_and(|o| o.0 - at <= SAME) {
            end += 1;
        }
        let on = end - first;
        let better = |(most, nearest, which): (usize, f64, usize)| {
            on > most || (on == most && away.total_cmp(&nearest).then(index.cmp(&which)).is_lt())
        };
        if best.is_none_or(better) {
            best = Some((on, *away, *index));
        }
    }
    Some((best?.2, before))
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
