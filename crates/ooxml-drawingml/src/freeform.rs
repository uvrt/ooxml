//! Owns: a freeform made from path data and read back into it. SVG path data in points
//! ([`Freeform::parse`]: every command, relative or not, arcs as cubics) as the moves, lines,
//! curves and closes DrawingML has; the box its curve really takes ([`Freeform::extent`]);
//! moved and stretched ([`Freeform::mapped`]), or turned and slanted ([`Freeform::transformed`]); written as `a:custGeom` ([`Freeform::geometry`]:
//! the path in EMU from the box's corner, the text in the whole box, the places a connector
//! can be glued to as guides that scale with the shape); and a custom geometry as written, as
//! path data in a box's points ([`path_data`]), refused where that would not be exact.
//!
//! `svgtypes::PathParser` reads the grammar (numbers run together, arc flags, repeated
//! coordinates, where an error is); what the commands mean is here.
//!
//! Must not: know the shape that holds the geometry, or draw it.

use crate::guides::arc_segments;
use crate::shape_props::Transform;
use crate::source::{GeometrySpec, SpecPath};
use ooxml_xml::owned::Owned;
use ooxml_xml::Name;
use std::f64::consts::{FRAC_PI_4, PI};
use svgtypes::{PathParser, PathSegment};

/// The longest path data read, in characters.
pub const MAX_CHARACTERS: usize = 10_000;
/// The most moves, lines, curves and closes one path makes (an arc makes up to eight).
pub const MAX_STEPS: usize = 1_000;
/// How far from the slide's corner a coordinate may be, in points (a box's limit).
pub const MAX_COORDINATE: f64 = 10_000.0;
/// The most places a connector can be glued to; a path with more has its four extremes.
const MAX_SITES: usize = 60;
/// A size below this (points; an EMU is 1/12,700) is none.
const NO_SIZE: f64 = 1e-4;
const EMU: f64 = 12_700.0;

/// A place, in points.
pub type Point = (f64, f64);

/// One step of a path, its places absolute.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// A new subpath begins.
    Move(Point),
    /// A straight line to.
    Line(Point),
    /// A quadratic curve: its control point and its end.
    Quad(Point, Point),
    /// A cubic curve: its control points and its end.
    Cubic(Point, Point, Point),
    /// Back to where the subpath began.
    Close,
}

/// Why path data was not read: what is wrong, and the character (from 1) it is at.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct PathError {
    /// What is wrong, its place included.
    pub message: String,
    /// The character it is at, from 1; `None` where the whole path is wrong.
    pub position: Option<usize>,
}

fn wrong(message: impl Into<String>) -> PathError {
    PathError {
        message: message.into(),
        position: None,
    }
}

/// A path: one subpath or several, each a move and at least one line or curve.
#[derive(Debug, Clone, PartialEq)]
pub struct Freeform {
    steps: Vec<Step>,
}

/// The current point while path data is read.
#[derive(Default)]
struct Reader {
    steps: Vec<Step>,
    at: Point,
    start: Point,
    /// A subpath's move, not written until something is drawn from it.
    pending: Option<Point>,
    /// The last curve's second control point, for `S`; the last quadratic's, for `T`.
    cubic: Option<Point>,
    quad: Option<Point>,
}

impl Reader {
    fn draw(&mut self, step: Step, end: Point) {
        if let Some(start) = self.pending.take() {
            self.steps.push(Step::Move(start));
        }
        self.steps.push(step);
        self.at = end;
    }

    /// `p`, from the current point where relative.
    fn to(&self, abs: bool, p: Point) -> Point {
        if abs {
            p
        } else {
            (self.at.0 + p.0, self.at.1 + p.1)
        }
    }

    /// The current point's opposite of `control`; the current point itself without one.
    fn mirrored(&self, control: Option<Point>) -> Point {
        control.map_or(self.at, |c| (2.0 * self.at.0 - c.0, 2.0 * self.at.1 - c.1))
    }

    fn segment(&mut self, segment: PathSegment) {
        let (cubic, quad) = (self.cubic.take(), self.quad.take());
        match segment {
            PathSegment::MoveTo { abs, x, y } => {
                self.at = self.to(abs, (x, y));
                self.start = self.at;
                self.pending = Some(self.at);
            }
            PathSegment::LineTo { abs, x, y } => {
                let end = self.to(abs, (x, y));
                self.draw(Step::Line(end), end);
            }
            PathSegment::HorizontalLineTo { abs, x } => {
                let end = (self.to(abs, (x, 0.0)).0, self.at.1);
                self.draw(Step::Line(end), end);
            }
            PathSegment::VerticalLineTo { abs, y } => {
                let end = (self.at.0, self.to(abs, (0.0, y)).1);
                self.draw(Step::Line(end), end);
            }
            PathSegment::CurveTo {
                abs,
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let first = self.to(abs, (x1, y1));
                self.curve(first, self.to(abs, (x2, y2)), self.to(abs, (x, y)));
            }
            PathSegment::SmoothCurveTo { abs, x2, y2, x, y } => {
                let first = self.mirrored(cubic);
                self.curve(first, self.to(abs, (x2, y2)), self.to(abs, (x, y)));
            }
            PathSegment::Quadratic { abs, x1, y1, x, y } => {
                let control = self.to(abs, (x1, y1));
                self.quadratic(control, self.to(abs, (x, y)));
            }
            PathSegment::SmoothQuadratic { abs, x, y } => {
                let control = self.mirrored(quad);
                self.quadratic(control, self.to(abs, (x, y)));
            }
            PathSegment::EllipticalArc {
                abs,
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                x,
                y,
            } => {
                let end = self.to(abs, (x, y));
                self.arc(
                    (rx.abs(), ry.abs()),
                    x_axis_rotation.to_radians(),
                    (large_arc, sweep),
                    end,
                );
            }
            PathSegment::ClosePath { .. } => {
                // (closed twice, or with nothing drawn: nothing more to close)
                if self.pending.is_none() {
                    self.draw(Step::Close, self.start);
                    self.pending = Some(self.start);
                }
            }
        }
    }

    fn curve(&mut self, first: Point, second: Point, end: Point) {
        self.draw(Step::Cubic(first, second, end), end);
        self.cubic = Some(second);
    }

    fn quadratic(&mut self, control: Point, end: Point) {
        self.draw(Step::Quad(control, end), end);
        self.quad = Some(control);
    }

    /// An elliptical arc as cubics of at most an eighth of a turn (each within 5 millionths of
    /// the radius, whatever its size), by SVG's conversion from end points to a centre
    /// (implementation notes, F.6.5 and F.6.6): radii too small are scaled up, a radius of 0
    /// is a straight line, and an arc that ends where it begins is nothing.
    fn arc(&mut self, (mut rx, mut ry): (f64, f64), turn: f64, (large, sweep): (bool, bool), end: Point) {
        let from = self.at;
        if from == end {
            return;
        }
        if rx == 0.0 || ry == 0.0 {
            return self.draw(Step::Line(end), end);
        }
        let (sin, cos) = turn.sin_cos();
        let (dx, dy) = ((from.0 - end.0) / 2.0, (from.1 - end.1) / 2.0);
        let (x1, y1) = (cos * dx + sin * dy, cos * dy - sin * dx);
        let reach = (x1 / rx).hypot(y1 / ry);
        if reach > 1.0 {
            rx *= reach;
            ry *= reach;
        }
        let (u, v) = (x1 / rx, y1 / ry);
        let length = u * u + v * v;
        let mut to_centre = ((1.0 - length).max(0.0) / length).sqrt();
        if large == sweep {
            to_centre = -to_centre;
        }
        // the centre, in the ellipse's own frame as a unit circle; then the angles there
        let centre = (to_centre * v, -to_centre * u);
        let begin = (v - centre.1).atan2(u - centre.0);
        let mut swing = (-v - centre.1).atan2(-u - centre.0) - begin;
        if sweep && swing < 0.0 {
            swing += 2.0 * PI;
        } else if !sweep && swing > 0.0 {
            swing -= 2.0 * PI;
        }
        let middle = ((from.0 + end.0) / 2.0, (from.1 + end.1) / 2.0);
        let place = |(x, y): Point| {
            let (x, y) = ((x + centre.0) * rx, (y + centre.1) * ry);
            (cos * x - sin * y + middle.0, sin * x + cos * y + middle.1)
        };
        let count = (swing.abs() / FRAC_PI_4 - 1e-9).ceil().clamp(1.0, 8.0);
        let part = swing / count;
        let arm = 4.0 / 3.0 * (part / 4.0).tan();
        let mut angle = begin;
        let mut left = count;
        while left >= 1.0 {
            let (s0, c0) = angle.sin_cos();
            let (s1, c1) = (angle + part).sin_cos();
            let last = if left < 2.0 { end } else { place((c1, s1)) };
            let step = Step::Cubic(
                place((c0 - arm * s0, s0 + arm * c0)),
                place((c1 + arm * s1, s1 - arm * c1)),
                last,
            );
            self.draw(step, last);
            angle += part;
            left -= 1.0;
        }
    }
}

/// A segment with a coordinate farther out than [`MAX_COORDINATE`].
fn too_far(step: &Step) -> Option<f64> {
    let points: &[Point] = &match *step {
        Step::Move(p) | Step::Line(p) => [p, p, p],
        Step::Quad(c, p) => [c, p, p],
        Step::Cubic(c, d, p) => [c, d, p],
        Step::Close => return None,
    };
    points
        .iter()
        .flat_map(|p| [p.0, p.1])
        .find(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
}

/// What a grammar error says, at its place in `data`.
fn grammar(data: &str, error: &svgtypes::Error) -> PathError {
    let end = data.chars().count() + 1;
    let at = match *error {
        svgtypes::Error::UnexpectedData(at) | svgtypes::Error::InvalidNumber(at) => at.min(end),
        _ => end,
    };
    let found: String = data.chars().skip(at - 1).take(12).collect();
    let message = if at == end {
        format!("the path ends at character {at} where a number is missing")
    } else if at == data.chars().take_while(|c| c.is_whitespace()).count() + 1 {
        format!("character {at}: a path begins with M x y, not {found:?}")
    } else {
        format!("character {at}: a command (M L H V C S Q T A Z) or a number was expected, not {found:?}")
    };
    PathError {
        message,
        position: Some(at),
    }
}

impl Freeform {
    /// The path `data` says: SVG's path data, in points. Nothing is drawn of a path with
    /// anything wrong in it.
    ///
    /// # Errors
    /// What is wrong and where: the grammar, a coordinate past [`MAX_COORDINATE`], more than
    /// [`MAX_CHARACTERS`] or [`MAX_STEPS`], or a path that draws nothing.
    pub fn parse(data: &str) -> Result<Freeform, PathError> {
        let length = data.chars().take(MAX_CHARACTERS + 1).count();
        if length > MAX_CHARACTERS {
            return Err(wrong(format!("the path is longer than {MAX_CHARACTERS} characters")));
        }
        let mut reader = Reader::default();
        for (index, segment) in PathParser::from(data).enumerate() {
            let segment = segment.map_err(|error| grammar(data, &error))?;
            let before = reader.steps.len();
            reader.segment(segment);
            if reader.steps.len() > MAX_STEPS {
                return Err(wrong(format!(
                    "the path has more than {MAX_STEPS} lines and curves (an arc counts for up to 8)"
                )));
            }
            let moved = reader.pending.map(Step::Move);
            let made = reader.steps.get(before..).unwrap_or_default();
            if let Some(value) = made.iter().chain(&moved).find_map(too_far) {
                return Err(wrong(format!(
                    "segment {} of the path reaches {value:.0}: coordinates are points within ±{MAX_COORDINATE:.0}",
                    index + 1
                )));
            }
        }
        let path = Freeform { steps: reader.steps };
        let (x0, y0, x1, y1) = path.extent();
        if path.steps.is_empty() || (x1 - x0 < NO_SIZE && y1 - y0 < NO_SIZE) {
            return Err(wrong(
                "the path draws nothing: it needs a line or a curve from its M x y",
            ));
        }
        Ok(path)
    }

    /// It with every point (control points too) where `map` puts it: a turn, a slant or a
    /// stretch, under which a curve stays the same curve.
    ///
    /// # Errors
    /// A point past [`MAX_COORDINATE`], or nothing left to draw.
    pub fn transformed(&self, map: impl Fn(Point) -> Point) -> Result<Freeform, PathError> {
        let path = self.each(map);
        if let Some(value) = path.steps.iter().find_map(too_far) {
            return Err(wrong(format!(
                "the path reaches {value:.0}: coordinates are points within ±{MAX_COORDINATE:.0}"
            )));
        }
        let (x0, y0, x1, y1) = path.extent();
        if x1 - x0 < NO_SIZE && y1 - y0 < NO_SIZE {
            return Err(wrong("the path is too small to see"));
        }
        Ok(path)
    }

    /// Its subpaths, each a path of its own.
    #[must_use]
    pub fn subpaths(&self) -> Vec<Freeform> {
        let mut out: Vec<Freeform> = Vec::new();
        for step in &self.steps {
            match out.last_mut() {
                Some(path) if !matches!(step, Step::Move(_)) => path.steps.push(*step),
                _ => out.push(Freeform { steps: vec![*step] }),
            }
        }
        out
    }

    /// `paths` as the subpaths of one.
    #[must_use]
    pub fn joined(paths: &[Freeform]) -> Freeform {
        let steps = paths.iter().flat_map(|p| p.steps.iter().copied()).collect();
        Freeform { steps }
    }

    /// Its steps, in order.
    #[must_use]
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Whether any of its subpaths is closed: an area, rather than a line.
    #[must_use]
    pub fn closed(&self) -> bool {
        self.steps.contains(&Step::Close)
    }

    /// The box its lines and curves take, `(left, top, right, bottom)`: each curve's own
    /// extremes, not its control points.
    #[must_use]
    pub fn extent(&self) -> (f64, f64, f64, f64) {
        let mut out = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut take = |p: Point| {
            out = (out.0.min(p.0), out.1.min(p.1), out.2.max(p.0), out.3.max(p.1));
        };
        let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
        for step in &self.steps {
            // a quadratic is the cubic with its control point two thirds of the way
            let third = |from: Point, c: Point| (from.0 + (c.0 - from.0) / 1.5, from.1 + (c.1 - from.1) / 1.5);
            let (curve, end) = match *step {
                Step::Move(p) => {
                    start = p;
                    (None, p)
                }
                Step::Line(p) => (None, p),
                Step::Quad(c, p) => (Some((third(at, c), third(p, c))), p),
                Step::Cubic(c, d, p) => (Some((c, d)), p),
                Step::Close => (None, start),
            };
            take(end);
            if let Some((c, d)) = curve {
                let turns = extremes([at.0, c.0, d.0, end.0])
                    .into_iter()
                    .chain(extremes([at.1, c.1, d.1, end.1]));
                for t in turns.flatten() {
                    take((along([at.0, c.0, d.0, end.0], t), along([at.1, c.1, d.1, end.1], t)));
                }
            }
            at = end;
        }
        out
    }

    /// It stretched and moved so that what is at `from` is at `to`: `scale` times as large.
    #[must_use]
    pub fn mapped(&self, from: Point, to: Point, scale: (f64, f64)) -> Freeform {
        self.each(|p| (to.0 + (p.0 - from.0) * scale.0, to.1 + (p.1 - from.1) * scale.1))
    }

    /// It `by` larger on every side, along itself: each side of its control points moved out by
    /// as much, sharp corners no further than four times. `None` where it is not one closed
    /// path, or the points would lie past [`MAX_COORDINATE`].
    #[must_use]
    pub fn grown(&self, by: f64) -> Option<Freeform> {
        let [Step::Move(first), steps @ .., Step::Close] = self.steps.as_slice() else {
            return None;
        };
        let mut points = vec![*first];
        for step in steps {
            match *step {
                Step::Line(p) => points.push(p),
                Step::Quad(c, p) => points.extend([c, p]),
                Step::Cubic(c, d, p) => points.extend([c, d, p]),
                Step::Move(_) | Step::Close => return None,
            }
        }
        let next = |n: usize| points.get(n + 1).or(points.first()).copied();
        let area: f64 = (0..points.len())
            .filter_map(|n| {
                let (p, q) = (points.get(n)?, next(n)?);
                Some(p.0 * q.1 - q.0 * p.1)
            })
            .sum();
        // (clockwise as a slide shows it: out is to the left of the way)
        let by = if area > 0.0 { by } else { -by };
        let out = |p: Point, q: Point| {
            let (x, y) = (q.0 - p.0, q.1 - p.1);
            let long = x.hypot(y);
            (long > 1e-6).then_some((y / long, -x / long))
        };
        let count = points.len();
        let moved = |n: usize| -> Option<Point> {
            let p = *points.get(n)?;
            // the sides before and after it, past points in the same place
            let ring = |step: usize| points.get((n + step) % count).copied();
            let after = (1..count).find_map(|k| out(p, ring(k)?))?;
            let before = (1..count).find_map(|k| out(ring(count - k)?, p))?;
            let (x, y) = (before.0 + after.0, before.1 + after.1);
            let times = by
                / (1.0 + before.0 * after.0 + before.1 * after.1)
                    .max(0.25 * x.hypot(y))
                    .max(1e-3);
            Some((p.0 + x * times, p.1 + y * times))
        };
        let mut moved = (0..count).map(moved);
        let mut point = || {
            moved
                .next()
                .flatten()
                .filter(|p| p.0.abs().max(p.1.abs()) <= MAX_COORDINATE)
        };
        let mut grown = vec![Step::Move(point()?)];
        for step in steps {
            grown.push(match step {
                Step::Quad(..) => Step::Quad(point()?, point()?),
                Step::Cubic(..) => Step::Cubic(point()?, point()?, point()?),
                _ => Step::Line(point()?),
            });
        }
        grown.push(Step::Close);
        Some(Freeform { steps: grown })
    }

    fn each(&self, map: impl Fn(Point) -> Point) -> Freeform {
        let steps = self
            .steps
            .iter()
            .map(|step| match *step {
                Step::Move(p) => Step::Move(map(p)),
                Step::Line(p) => Step::Line(map(p)),
                Step::Quad(c, p) => Step::Quad(map(c), map(p)),
                Step::Cubic(c, d, p) => Step::Cubic(map(c), map(d), map(p)),
                Step::Close => Step::Close,
            })
            .collect();
        Freeform { steps }
    }

    /// It in the box `(x, y, w, h)`: stretched to its sides. A side of 0 follows the other in
    /// proportion; without either the path stays where it is drawn. A straight line across or
    /// down has no size the other way: it keeps none, in the middle of the box. With it, how
    /// much it was stretched across and down.
    ///
    /// # Errors
    /// The box stretches it past [`MAX_COORDINATE`], as a side of 0 can for a path almost flat
    /// the other way.
    pub fn fitted(&self, (x, y, w, h): (f64, f64, f64, f64)) -> Result<(Freeform, (f64, f64)), PathError> {
        if w <= 0.0 && h <= 0.0 {
            return Ok((self.clone(), (1.0, 1.0)));
        }
        let (x0, y0, x1, y1) = self.extent();
        let ratio = |given: f64, own: f64| (given > 0.0 && own >= NO_SIZE).then_some(given / own);
        let (across, down) = (ratio(w, x1 - x0), ratio(h, y1 - y0));
        let scale = (across.or(down).unwrap_or(1.0), down.or(across).unwrap_or(1.0));
        let middle = |at: f64, given: f64, own: f64| if own < NO_SIZE { at + given / 2.0 } else { at };
        let to = (middle(x, w, x1 - x0), middle(y, h, y1 - y0));
        let path = self.mapped((x0, y0), to, scale);
        if let Some(value) = path.steps.iter().find_map(too_far) {
            return Err(wrong(format!(
                "box w {w} h {h} at {x}, {y} makes the path {:.0} x {:.0} points and it reaches {value:.0}: \
                 coordinates are points within ±{MAX_COORDINATE:.0}; leave box out, or give both w and h",
                (x1 - x0) * scale.0,
                (y1 - y0) * scale.1
            )));
        }
        Ok((path, scale))
    }

    /// Its place and size in EMU, as a shape's transform.
    #[must_use]
    pub fn frame(&self) -> Transform {
        let (x0, y0, x1, y1) = self.extent();
        let (x, y) = (emu(x0), emu(y0));
        Transform {
            x,
            y,
            cx: emu(x1) - x,
            cy: emu(y1) - y,
            ..Transform::default()
        }
    }

    /// `a:custGeom`, its elements named like `a`: one `a:path` as large as the shape, every
    /// subpath in it (PowerPoint leaves out what two of them cover, measured); the text in the
    /// whole box; and a connection site at each corner of the path and halfway each straight
    /// line, as guides that scale with the shape.
    #[must_use]
    pub fn geometry(&self, a: &Name) -> Owned {
        let frame = self.frame();
        let local = |p: Point| (emu(p.0) - frame.x, emu(p.1) - frame.y);
        let point = |p: Point| {
            let (x, y) = local(p);
            Owned::like(a, "pt")
                .with_attr("x", &x.to_string())
                .with_attr("y", &y.to_string())
        };
        let mut path = Owned::like(a, "path")
            .with_attr("w", &frame.cx.to_string())
            .with_attr("h", &frame.cy.to_string());
        for step in &self.steps {
            path.push(match *step {
                Step::Move(p) => Owned::like(a, "moveTo").with(point(p)),
                Step::Line(p) => Owned::like(a, "lnTo").with(point(p)),
                Step::Quad(c, p) => Owned::like(a, "quadBezTo").with(point(c)).with(point(p)),
                Step::Cubic(c, d, p) => Owned::like(a, "cubicBezTo")
                    .with(point(c))
                    .with(point(d))
                    .with(point(p)),
                Step::Close => Owned::like(a, "close"),
            });
        }
        let (mut guides, mut sites) = (Owned::like(a, "gdLst"), Owned::like(a, "cxnLst"));
        for (n, (x, y)) in self.sites().into_iter().map(local).enumerate() {
            let mut position = Owned::like(a, "pos");
            for (axis, value, side, whole) in [("x", x, "w", frame.cx), ("y", y, "h", frame.cy)] {
                let name = format!("site{}{axis}", n + 1);
                guides.push(
                    Owned::like(a, "gd")
                        .with_attr("name", &name)
                        .with_attr("fmla", &format!("*/ {value} {side} {}", whole.max(1))),
                );
                position.set_attr(axis, &name);
            }
            sites.push(
                Owned::like(a, "cxn")
                    .with_attr("ang", away((x, y), (frame.cx, frame.cy)))
                    .with(position),
            );
        }
        let mut rect = Owned::like(a, "rect");
        for side in ["l", "t", "r", "b"] {
            rect.set_attr(side, side);
        }
        Owned::like(a, "custGeom")
            .with(Owned::like(a, "avLst"))
            .with(guides)
            .with(Owned::like(a, "ahLst"))
            .with(sites)
            .with(rect)
            .with(Owned::like(a, "pathLst").with(path))
    }

    /// Where a connector can be glued: each corner and the middle of each straight line, each
    /// place once; of a path with more than [`MAX_SITES`], the ones furthest up, left, down
    /// and right.
    fn sites(&self) -> Vec<Point> {
        let mut out: Vec<Point> = Vec::new();
        let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
        for step in &self.steps {
            let (end, straight) = match *step {
                Step::Move(p) => {
                    start = p;
                    (p, false)
                }
                Step::Line(p) => (p, true),
                Step::Quad(_, p) | Step::Cubic(_, _, p) => (p, false),
                Step::Close => (start, at != start),
            };
            if straight {
                out.push(((at.0 + end.0) / 2.0, (at.1 + end.1) / 2.0));
            }
            out.push(end);
            at = end;
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|p| seen.insert((emu(p.0), emu(p.1))));
        if out.len() <= MAX_SITES {
            return out;
        }
        let furthest = |along: fn(&Point) -> f64| out.iter().copied().min_by(|p, q| along(p).total_cmp(&along(q)));
        [
            furthest(|p| p.1),
            furthest(|p| p.0),
            furthest(|p| -p.1),
            furthest(|p| -p.0),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// The way a connector leaves the place `p` of a shape `size` large: towards the side it is
/// nearest, seen from the middle.
fn away(p: (i64, i64), size: (i64, i64)) -> &'static str {
    #[allow(clippy::cast_precision_loss, reason = "a shape's EMU are far below 2^52")]
    let from_middle = |at: i64, size: i64| {
        if size == 0 {
            0.0
        } else {
            at as f64 / size as f64 - 0.5
        }
    };
    let (dx, dy) = (from_middle(p.0, size.0), from_middle(p.1, size.1));
    match (dx.abs() >= dy.abs(), dx < 0.0, dy < 0.0) {
        (true, true, _) => "cd2",
        (true, false, _) => "0",
        (false, _, true) => "3cd4",
        (false, _, false) => "cd4",
    }
}

/// Points as EMU, half to even (as a box's).
#[allow(clippy::cast_possible_truncation, reason = "a coordinate is within the limits")]
fn emu(points: f64) -> i64 {
    (points * EMU).round_ties_even() as i64
}

/// The cubic `v` at `t`, one coordinate.
fn along(v: [f64; 4], t: f64) -> f64 {
    let s = 1.0 - t;
    s * s * s * v[0] + 3.0 * s * s * t * v[1] + 3.0 * s * t * t * v[2] + t * t * t * v[3]
}

/// Where inside its run the cubic `v` turns back: its derivative's roots between 0 and 1.
fn extremes([p0, p1, p2, p3]: [f64; 4]) -> [Option<f64>; 2] {
    let (d0, d1, d2) = (p1 - p0, p2 - p1, p3 - p2);
    let (a, half_b, c) = (d0 - 2.0 * d1 + d2, d1 - d0, d0);
    let inside = |t: f64| (t > 0.0 && t < 1.0).then_some(t);
    let root = half_b * half_b - a * c;
    if root < 0.0 {
        return [None, None];
    }
    // the form that loses no digits; `a` of 0 leaves the one root `c / q`
    let q = -(half_b + root.sqrt().copysign(half_b));
    [inside(q / a), inside(c / q)]
}

/// The path data of `geometry`, a custom geometry as written, in the points of the box
/// `(x, y, width, height)` its shape has before it is turned or flipped: one text a command,
/// each number to a hundredth of a point.
///
/// # Errors
/// Why it cannot be given exactly: a place that is a formula, or several paths painted apart.
pub fn path_data(geometry: &GeometrySpec, (x, y, w, h): (f64, f64, f64, f64)) -> Result<Vec<String>, &'static str> {
    let GeometrySpec::Custom { paths, .. } = geometry else {
        return Err("a preset, not a freeform");
    };
    let [path] = paths.as_slice() else {
        return Err("it has several paths, each painted by itself");
    };
    if path.fill != "norm" || !path.stroke {
        return Err("its path is painted in a way of its own (its fill or its line left out, or shaded)");
    }
    let formula = "its points are formulas, which path data has not";
    let steps = plain(path).ok_or(formula)?;
    let space = path.space.unwrap_or((0.0, 0.0));
    let scale = |own: f64, size: f64| if own > 0.0 { size / own } else { 1.0 / EMU };
    let (sx, sy) = (scale(space.0, w), scale(space.1, h));
    let place = |p: &[f64]| match *p {
        [px, py] => format!("{} {}", number(x + px * sx), number(y + py * sy)),
        _ => String::new(),
    };
    let mut out = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    for (letter, values) in steps {
        if letter == 'A' {
            let [wr, hr, from, swing] = values[..] else {
                return Err(formula);
            };
            for arc in arc_segments(at.0, at.1, wr, hr, from, swing) {
                out.push(format!(
                    "A {} {} 0 {} {} {}",
                    number(wr * sx),
                    number(hr * sy),
                    arc.large,
                    arc.sweep,
                    place(&[arc.x, arc.y])
                ));
                at = (arc.x, arc.y);
            }
            continue;
        }
        if letter == 'Z' {
            at = start;
            out.push("Z".to_owned());
            continue;
        }
        let points: Vec<String> = values.chunks(2).map(place).collect();
        out.push(format!("{letter} {}", points.join(" ")));
        if let [.., px, py] = values[..] {
            at = (px, py);
        }
        if letter == 'M' {
            start = at;
        }
    }
    Ok(out)
}

/// A path's commands with their operands as numbers; `None` where one is a guide's name.
fn plain(path: &SpecPath) -> Option<Vec<(char, Vec<f64>)>> {
    path.commands
        .iter()
        .map(|command| {
            let values: Option<Vec<f64>> = command
                .operands
                .iter()
                .map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
                .collect();
            Some((command.letter, values?))
        })
        .collect()
}

/// A number to a hundredth, without zeros at its end.
fn number(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 {
        return "0".to_owned();
    }
    rounded.to_string()
}

#[cfg(test)]
mod tests;
