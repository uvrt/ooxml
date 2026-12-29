//! Owns: whether a filled element of a laid-out chart lies behind a point of its frame
//! ([`Outline::holds`]): a bar's box, a round marker, a slice's or an area's path as drawn. Any
//! other marker counts as its box.
//!
//! Must not: weigh, or place an element.

use ooxml_drawingml::drawable::{Geometry, Shape};

/// The pieces a curve of a path is cut in.
const PIECES: u32 = 8;

type Point = (f64, f64);

/// What an element covers of its frame, EMU.
pub(crate) struct Outline {
    /// Its box: left, top, right, bottom.
    bounds: (f64, f64, f64, f64),
    form: Form,
}

enum Form {
    Box,
    Round,
    /// Closed rings; a point inside an odd number of them is in.
    Rings(Vec<Vec<Point>>),
}

impl Outline {
    pub fn of(shape: &Shape) -> Outline {
        let t = &shape.transform;
        let bounds = (
            t.offset_x,
            t.offset_y,
            t.offset_x + t.extent_width,
            t.offset_y + t.extent_height,
        );
        let form = match &shape.geometry {
            Geometry::Preset { name, .. } if name == "ellipse" => Form::Round,
            Geometry::Preset { .. } => Form::Box,
            Geometry::Custom(paths) => Form::Rings(
                paths
                    .iter()
                    .filter(|p| !p.no_fill)
                    .flat_map(|p| {
                        let scale = |length: f64, own: f64| if own > 0.0 { length / own } else { 1.0 };
                        let (sx, sy) = (scale(t.extent_width, p.width), scale(t.extent_height, p.height));
                        rings(&p.commands, |(x, y)| (t.offset_x + x * sx, t.offset_y + y * sy))
                    })
                    .collect(),
            ),
        };
        Outline { bounds, form }
    }

    /// Whether its box meets `area` (left, top, right, bottom).
    pub fn meets(shape: &Shape, area: (f64, f64, f64, f64)) -> bool {
        let t = &shape.transform;
        t.offset_x < area.2
            && area.0 < t.offset_x + t.extent_width
            && t.offset_y < area.3
            && area.1 < t.offset_y + t.extent_height
    }

    /// Whether it lies behind `(x, y)`.
    pub fn holds(&self, (x, y): Point) -> bool {
        let (left, top, right, bottom) = self.bounds;
        if x < left || x > right || y < top || y > bottom {
            return false;
        }
        match &self.form {
            Form::Box => true,
            Form::Round => {
                let (across, down) = ((right - left) / 2.0, (bottom - top) / 2.0);
                let (dx, dy) = ((x - left - across) / across, (y - top - down) / down);
                dx * dx + dy * dy <= 1.0
            }
            Form::Rings(rings) => rings.iter().filter(|ring| inside(ring, (x, y))).count() % 2 == 1,
        }
    }
}

/// Whether `point` is inside the closed `ring`.
fn inside(ring: &[Point], (x, y): Point) -> bool {
    let next = ring.iter().cycle().skip(1);
    let crossed = ring
        .iter()
        .zip(next)
        .filter(|(&(ax, ay), &(bx, by))| (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax));
    crossed.count() % 2 == 1
}

/// The rings of the path `commands` (`M L C Z`, as the chart's layout writes them), each point
/// carried by `place`.
fn rings(commands: &str, place: impl Fn(Point) -> Point) -> Vec<Vec<Point>> {
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut tokens = commands.split_whitespace().peekable();
    let mut now = (0.0, 0.0);
    while let Some(command) = tokens.next() {
        let mut numbers = Vec::new();
        while let Some(number) = tokens.peek().and_then(|t| t.parse::<f64>().ok()) {
            numbers.push(number);
            tokens.next();
        }
        let points: Vec<Point> = numbers.as_chunks::<2>().0.iter().map(|&[x, y]| (x, y)).collect();
        if command == "M" {
            out.push(Vec::new());
        }
        let Some(ring) = out.last_mut() else { continue };
        if command == "C" {
            for &[one, two, end] in points.as_chunks::<3>().0 {
                ring.extend(
                    (1..=PIECES).map(|k| place(on_curve(now, one, two, end, f64::from(k) / f64::from(PIECES)))),
                );
                now = end;
            }
            continue;
        }
        for point in points {
            ring.push(place(point));
            now = point;
        }
    }
    out
}

/// The point at `t` (0 to 1) of a cubic curve.
fn on_curve(from: Point, one: Point, two: Point, to: Point, t: f64) -> Point {
    let u = 1.0 - t;
    let at = |a: f64, b: f64, c: f64, d: f64| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
    (at(from.0, one.0, two.0, to.0), at(from.1, one.1, two.1, to.1))
}
