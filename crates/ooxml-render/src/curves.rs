//! Owns: path data as lines and cubic curves, for what needs a path's shape and not its text:
//! the box a geometry's painted paths take ([`painted_bounds`]), a path's subpaths and
//! which of them are open ([`subpaths`]), and one cut back from its end ([`Cut`]).
//!
//! Reads the commands this crate writes: absolute `M L Q C A Z`, an arc never turned.
//!
//! Must not: draw anything, or know what a head or a fill is.

use crate::fill::Box4;
use ooxml_scene::markup::{Child, Command, Element, Tag, Value};
use std::f64::consts::{FRAC_PI_2, TAU};

/// A point, px.
pub type Point = (f64, f64);

/// Ends nearer than this, px, are one point.
const SAME: f64 = 1e-6;
/// Steps a curve is searched in for where it enters a circle.
const STEPS: u32 = 64;

/// A line or a cubic curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// From, to.
    Line(Point, Point),
    /// From, its two control points, to.
    Curve([Point; 4]),
}

/// A path's piece from one `M` to the next.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Subpath {
    /// Its segments, in order.
    pub segments: Vec<Segment>,
    /// Whether it states `Z`.
    pub closed: bool,
}

fn mix(a: Point, b: Point, t: f64) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn far(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

impl Segment {
    fn from(&self) -> Point {
        match self {
            Segment::Line(from, _) | Segment::Curve([from, ..]) => *from,
        }
    }

    fn to(&self) -> Point {
        match self {
            Segment::Line(_, to) | Segment::Curve([.., to]) => *to,
        }
    }

    fn at(&self, t: f64) -> Point {
        self.until(t).to()
    }

    /// Its part up to `t` (0 to 1).
    fn until(&self, t: f64) -> Segment {
        match self {
            Segment::Line(from, to) => Segment::Line(*from, mix(*from, *to, t)),
            Segment::Curve([a, b, c, d]) => {
                let (ab, bc, cd) = (mix(*a, *b, t), mix(*b, *c, t), mix(*c, *d, t));
                let (abc, bcd) = (mix(ab, bc, t), mix(bc, cd, t));
                Segment::Curve([*a, ab, abc, mix(abc, bcd, t)])
            }
        }
    }

    fn reversed(&self) -> Segment {
        match self {
            Segment::Line(from, to) => Segment::Line(*to, *from),
            Segment::Curve([a, b, c, d]) => Segment::Curve([*d, *c, *b, *a]),
        }
    }

    /// The last place on it `radius` from `tip`, `None` where all of it is nearer.
    fn enters(&self, tip: Point, radius: f64) -> Option<f64> {
        let outside = |t: f64| far(self.at(t), tip) >= radius;
        let step = (0..STEPS).rev().find(|n| outside(f64::from(*n) / f64::from(STEPS)))?;
        let (mut out, mut inside) = (
            f64::from(step) / f64::from(STEPS),
            f64::from(step + 1) / f64::from(STEPS),
        );
        for _ in 0..40 {
            let middle = (out + inside) / 2.0;
            if outside(middle) {
                out = middle;
            } else {
                inside = middle;
            }
        }
        Some(out)
    }

    /// The points its box is of: its ends, and where a curve turns back along an axis.
    fn extremes(&self) -> Vec<Point> {
        let mut out = vec![self.from(), self.to()];
        if let Segment::Curve([a, b, c, d]) = self {
            for [p0, p1, p2, p3] in [[a.0, b.0, c.0, d.0], [a.1, b.1, c.1, d.1]] {
                // the derivative's roots: qa t^2 + qb t + qc
                let (qa, qb, qc) = (p3 - 3.0 * p2 + 3.0 * p1 - p0, 2.0 * (p2 - 2.0 * p1 + p0), p1 - p0);
                let root = (qb * qb - 4.0 * qa * qc).max(0.0).sqrt();
                let roots = if qa.abs() < 1e-9 {
                    [-qc / qb, f64::NAN]
                } else {
                    [(-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa)]
                };
                out.extend(roots.into_iter().filter(|t| *t > 0.0 && *t < 1.0).map(|t| self.at(t)));
            }
        }
        out
    }
}

impl Subpath {
    /// Its first and last points; `None` for one that draws nothing.
    pub fn ends(&self) -> Option<(Point, Point)> {
        Some((self.segments.first()?.from(), self.segments.last()?.to()))
    }

    /// Whether it is drawn with two ends: not closed, nor back where it started.
    pub fn open(&self) -> bool {
        !self.closed && self.ends().is_some_and(|(a, b)| far(a, b) > SAME)
    }

    /// The points it is drawn through: its corners, and each curve cut in `pieces`; back at its
    /// start where it is closed.
    pub fn points(&self, pieces: u32) -> Vec<Point> {
        let mut out: Vec<Point> = self.segments.first().map(Segment::from).into_iter().collect();
        for segment in &self.segments {
            match segment {
                Segment::Line(_, to) => out.push(*to),
                Segment::Curve(_) => {
                    out.extend((1..=pieces).map(|n| segment.at(f64::from(n) / f64::from(pieces))));
                }
            }
        }
        if let (true, Some(first)) = (self.closed, out.first().copied()) {
            out.push(first);
        }
        out
    }

    /// It from its end to its start.
    #[must_use]
    pub fn reversed(&self) -> Subpath {
        Subpath {
            segments: self.segments.iter().rev().map(Segment::reversed).collect(),
            closed: self.closed,
        }
    }

    /// Its path data.
    pub fn commands(&self) -> Vec<Command> {
        let Some((start, _)) = self.ends() else {
            return Vec::new();
        };
        let mut out = vec![Command::new('M', vec![start.0, start.1])];
        out.extend(self.segments.iter().map(|segment| match segment {
            Segment::Line(_, to) => Command::new('L', vec![to.0, to.1]),
            Segment::Curve([_, b, c, d]) => Command::new('C', vec![b.0, b.1, c.0, c.1, d.0, d.1]),
        }));
        if self.closed {
            out.push(Command::new('Z', Vec::new()));
        }
        out
    }
}

/// A path cut back from its end `radius` away, and the direction its end is drawn in: from
/// where it was cut to the end it had.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// Where the path ended.
    pub tip: Point,
    /// The unit direction from the cut to the tip.
    pub direction: Point,
    kept: Option<Vec<Segment>>,
}

impl Cut {
    /// `path` cut where it last comes within `radius` of its end; `None` for one that draws
    /// nothing. One wholly within keeps nothing, and points from its start.
    pub fn of(path: &Subpath, radius: f64) -> Option<Cut> {
        let (start, tip) = path.ends()?;
        let found = path
            .segments
            .iter()
            .enumerate()
            .rev()
            .find_map(|(n, segment)| Some((n, segment, segment.enters(tip, radius)?)));
        let (from, kept) = match found {
            Some((n, segment, t)) => {
                let part = segment.until(t);
                let mut kept = path.segments.get(..n).unwrap_or_default().to_vec();
                kept.push(part);
                (part.to(), Some(kept))
            }
            None => (start, None),
        };
        let length = far(from, tip);
        (length > SAME).then_some(Cut {
            tip,
            direction: ((tip.0 - from.0) / length, (tip.1 - from.1) / length),
            kept,
        })
    }

    /// The path that is left, drawn straight on to `setback` before the tip: from the cut on a
    /// curve, from the last corner before it on a line.
    pub fn drawn_to(&self, setback: f64) -> Subpath {
        let mut segments = self.kept.clone().unwrap_or_default();
        let end = (
            self.tip.0 - self.direction.0 * setback,
            self.tip.1 - self.direction.1 * setback,
        );
        match segments.last_mut() {
            Some(Segment::Line(_, to)) => *to = end,
            Some(curve) => {
                let from = curve.to();
                segments.push(Segment::Line(from, end));
            }
            None => {}
        }
        Subpath {
            segments,
            closed: false,
        }
    }
}

/// An arc of `radii`, never turned, from `from` to `to`, as cubic curves of a quarter turn at most.
fn arc(from: Point, radii: Point, (large, sweep): (bool, bool), to: Point) -> Vec<Segment> {
    let (rx, ry) = (radii.0.abs(), radii.1.abs());
    if rx < SAME || ry < SAME {
        return vec![Segment::Line(from, to)];
    }
    // on the unit circle: the two ends, and the centre a side's height from their middle
    let (a, b) = ((from.0 / rx, from.1 / ry), (to.0 / rx, to.1 / ry));
    let (middle, half) = (mix(a, b, 0.5), far(a, b) / 2.0);
    if half < SAME {
        return Vec::new();
    }
    let grown = half.max(1.0);
    let height = (grown * grown - half * half).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let across = ((b.0 - a.0) / (2.0 * half), (b.1 - a.1) / (2.0 * half));
    let centre = (middle.0 - across.1 * height, middle.1 + across.0 * height);
    let start = (a.1 - centre.1).atan2(a.0 - centre.0);
    let mut turn = (b.1 - centre.1).atan2(b.0 - centre.0) - start;
    if sweep && turn < 0.0 {
        turn += TAU;
    } else if !sweep && turn > 0.0 {
        turn -= TAU;
    }
    // a small whole number of quarter turns
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = (turn.abs() / FRAC_PI_2 - 1e-9).ceil().max(1.0) as u32;
    let step = turn / f64::from(count);
    let reach = 4.0 / 3.0 * (step / 4.0).tan() * grown;
    let place = |(x, y): Point| (x * rx, y * ry);
    (0..count)
        .map(|n| {
            let (s0, c0) = (start + step * f64::from(n)).sin_cos();
            let (s1, c1) = (start + step * f64::from(n + 1)).sin_cos();
            let on = |c: f64, s: f64| (centre.0 + grown * c, centre.1 + grown * s);
            let ((x0, y0), (x1, y1)) = (on(c0, s0), on(c1, s1));
            Segment::Curve([
                place((x0, y0)),
                place((x0 - s0 * reach, y0 + c0 * reach)),
                place((x1 + s1 * reach, y1 - c1 * reach)),
                place((x1, y1)),
            ])
        })
        .collect()
}

/// The subpaths of path data.
pub fn subpaths(d: &[Command]) -> Vec<Subpath> {
    let mut out: Vec<Subpath> = Vec::new();
    let (mut pen, mut start) = ((0.0, 0.0), (0.0, 0.0));
    for command in d {
        let values: Vec<f64> = command.groups.iter().flatten().copied().collect();
        if command.letter == 'M' || out.last().is_none_or(|s| s.closed) {
            out.push(Subpath::default());
        }
        let Some(current) = out.last_mut() else { continue };
        let added = match (command.letter, values.as_slice()) {
            ('M', [x, y, ..]) => {
                pen = (*x, *y);
                start = pen;
                continue;
            }
            ('Z', _) => {
                current.closed = true;
                pen = start;
                continue;
            }
            ('L', [x, y, ..]) => vec![Segment::Line(pen, (*x, *y))],
            ('Q', [bx, by, x, y, ..]) => {
                let (b, to) = ((*bx, *by), (*x, *y));
                vec![Segment::Curve([pen, mix(pen, b, 2.0 / 3.0), mix(to, b, 2.0 / 3.0), to])]
            }
            ('C', [bx, by, cx, cy, x, y, ..]) => vec![Segment::Curve([pen, (*bx, *by), (*cx, *cy), (*x, *y)])],
            ('A', [rx, ry, _, large, sweep, x, y, ..]) => {
                arc(pen, (*rx, *ry), (*large != 0.0, *sweep != 0.0), (*x, *y))
            }
            _ => continue,
        };
        pen = added.last().map_or(pen, Segment::to);
        current.segments.extend(added);
    }
    out
}

/// The path data of an element: a path's own, or a line's.
pub fn path_data(element: &Element) -> Option<Vec<Command>> {
    if element.tag == Tag::Line {
        let at = |name| number(element, name);
        return Some(vec![
            Command::new('M', vec![at("x1"), at("y1")]),
            Command::new('L', vec![at("x2"), at("y2")]),
        ]);
    }
    element.attrs.iter().find_map(|a| match &a.value {
        Value::Path(d) if a.name == "d" => Some(d.clone()),
        _ => None,
    })
}

fn number(element: &Element, name: &str) -> f64 {
    let value = element.attrs.iter().find(|a| a.name == name).map(|a| &a.value);
    if let Some(Value::Num(n)) = value {
        *n
    } else {
        0.0
    }
}

/// Whether `element` says itself that it has no `paint` (`fill` or `stroke`).
pub fn without(element: &Element, paint: &str) -> bool {
    let none = |value: &Value| matches!(value, Value::Word(w) if w == "none");
    element.attrs.iter().any(|a| a.name == paint && none(&a.value))
}

/// An ellipse, or a rectangle whose corners are quarters of one, as a closed subpath: `frame` its
/// box (left, top, right, bottom), `radii` its corners'.
fn rounded((x0, y0, x1, y1): Box4, (rx, ry): Point) -> Subpath {
    let (rx, ry) = (rx.min((x1 - x0) / 2.0), ry.min((y1 - y0) / 2.0));
    let corners = [
        ((x0, y0 + ry), (x0 + rx, y0)),
        ((x1 - rx, y0), (x1, y0 + ry)),
        ((x1, y1 - ry), (x1 - rx, y1)),
        ((x0 + rx, y1), (x0, y1 - ry)),
    ];
    let mut segments = Vec::new();
    for (n, (from, to)) in corners.into_iter().enumerate() {
        segments.extend(arc(from, (rx, ry), (false, true), to));
        let next = corners.get((n + 1) % 4).map_or(to, |c| c.0);
        if far(to, next) > SAME {
            segments.push(Segment::Line(to, next));
        }
    }
    Subpath { segments, closed: true }
}

/// The subpaths a geometry paints with `paint` (`fill` or `stroke`), without the parts that say
/// they have none.
pub fn painted(element: &Element, paint: &str) -> Vec<Subpath> {
    if without(element, paint) {
        return Vec::new();
    }
    let at = |name| number(element, name);
    let mut out = match element.tag {
        Tag::Rect => {
            let (x, y) = (at("x"), at("y"));
            vec![rounded((x, y, x + at("width"), y + at("height")), (at("rx"), at("ry")))]
        }
        Tag::Ellipse => {
            let (x, y, rx, ry) = (at("cx"), at("cy"), at("rx"), at("ry"));
            vec![rounded((x - rx, y - ry, x + rx, y + ry), (rx, ry))]
        }
        Tag::Polygon => element
            .attrs
            .iter()
            .filter_map(|a| match &a.value {
                Value::Points(p) => Some(Subpath {
                    segments: p
                        .windows(2)
                        .filter_map(|w| Some(Segment::Line(*w.first()?, *w.last()?)))
                        .collect(),
                    closed: true,
                }),
                _ => None,
            })
            .collect(),
        _ => subpaths(&path_data(element).unwrap_or_default()),
    };
    for child in element.children.iter().flatten() {
        if let Child::Element(child) = child {
            out.extend(painted(child, paint));
        }
    }
    out
}

/// The box around what a geometry paints with `paint` (`fill` or `stroke`): its outline's exact box,
/// without the parts that say they have none. `None` where nothing is painted.
pub fn painted_bounds(element: &Element, paint: &str) -> Option<Box4> {
    fn points(element: &Element, paint: &str, out: &mut Vec<Point>) {
        if without(element, paint) {
            return;
        }
        let at = |name| number(element, name);
        match element.tag {
            Tag::Rect => out.extend([(at("x"), at("y")), (at("x") + at("width"), at("y") + at("height"))]),
            Tag::Ellipse => out.extend([
                (at("cx") - at("rx"), at("cy") - at("ry")),
                (at("cx") + at("rx"), at("cy") + at("ry")),
            ]),
            Tag::Polygon => out.extend(element.attrs.iter().flat_map(|a| match &a.value {
                Value::Points(p) => p.as_slice(),
                _ => &[],
            })),
            _ => {
                let segments = subpaths(&path_data(element).unwrap_or_default());
                out.extend(segments.iter().flat_map(|s| &s.segments).flat_map(Segment::extremes));
            }
        }
        for child in element.children.iter().flatten() {
            if let Child::Element(child) = child {
                points(child, paint, out);
            }
        }
    }
    let mut all = Vec::new();
    points(element, paint, &mut all);
    let first = *all.first()?;
    let (x0, y0, x1, y1) = all.iter().fold((first.0, first.1, first.0, first.1), |b, p| {
        (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1))
    });
    Some((x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn d(text: &[(char, &[f64])]) -> Vec<Command> {
        text.iter().map(|(l, v)| Command::new(*l, v.to_vec())).collect()
    }

    fn near(a: Box4, b: Box4) -> bool {
        [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3]
            .iter()
            .all(|v| v.abs() < 0.02)
    }

    fn bounds(commands: Vec<Command>) -> Box4 {
        painted_bounds(&Element::empty(Tag::Path).with("d", Value::Path(commands)), "fill").unwrap()
    }

    #[test]
    fn a_curves_box_is_what_it_draws_and_not_its_controls() {
        let bow = d(&[('M', &[0.0, 100.0]), ('C', &[0.0, 0.0, 100.0, 0.0, 100.0, 100.0])]);
        assert!(near(bounds(bow), (0.0, 25.0, 100.0, 75.0)));
        let half = d(&[('M', &[0.0, 0.0]), ('Q', &[50.0, 100.0, 100.0, 0.0])]);
        assert!(near(bounds(half), (0.0, 0.0, 100.0, 50.0)));
        // half an ellipse either way round, and three quarters of one
        for (sweep, top) in [(1.0, -20.0), (0.0, 0.0)] {
            let arc = d(&[('M', &[0.0, 0.0]), ('A', &[50.0, 20.0, 0.0, 0.0, sweep, 100.0, 0.0])]);
            assert!(near(bounds(arc), (0.0, top, 100.0, 20.0)), "{sweep}");
        }
        let most = d(&[('M', &[50.0, 0.0]), ('A', &[50.0, 50.0, 0.0, 1.0, 1.0, 0.0, 50.0])]);
        assert!(near(bounds(most), (0.0, 0.0, 100.0, 100.0)));
    }

    #[test]
    fn a_cut_drops_a_short_last_leg_and_points_along_the_chord() {
        let bent = subpaths(&d(&[('M', &[0.0, 0.0]), ('L', &[95.0, 0.0]), ('L', &[95.0, 6.0])]));
        let cut = Cut::of(&bent[0], 10.0).unwrap();
        assert!((cut.direction.0 - 0.8).abs() < 1e-9 && (cut.direction.1 - 0.6).abs() < 1e-9);
        let drawn = cut.drawn_to(5.0);
        let Segment::Line(from, to) = drawn.segments[0] else {
            panic!()
        };
        assert_eq!((drawn.segments.len(), from), (1, (0.0, 0.0)));
        assert!(far(to, (91.0, 3.0)) < 1e-9);
        assert!(Cut::of(&bent[0], 200.0).unwrap().drawn_to(5.0).segments.is_empty());
    }

    #[test]
    fn a_path_back_at_its_start_is_not_open() {
        let shut = d(&[
            ('M', &[0.0, 0.0]),
            ('L', &[9.0, 0.0]),
            ('L', &[9.0, 9.0]),
            ('L', &[0.0, 0.0]),
        ]);
        assert!(!subpaths(&shut)[0].open());
        let two = d(&[
            ('M', &[0.0, 0.0]),
            ('L', &[9.0, 0.0]),
            ('Z', &[]),
            ('M', &[1.0, 1.0]),
            ('L', &[5.0, 5.0]),
        ]);
        assert_eq!(
            subpaths(&two).iter().map(Subpath::open).collect::<Vec<_>>(),
            [false, true]
        );
    }
}
