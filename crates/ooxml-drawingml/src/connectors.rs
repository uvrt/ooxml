//! Owns: a connector's geometry as PowerPoint writes it (pptx-agent 0.1's `connectors`,
//! measured there in PowerPoint): where an elbow or curved connector bends between two ends
//! ([`route`]), and the frame -- transform, preset and adjustments -- that draws a route
//! ([`straight_frame`], [`bent_frame`], [`frame_for`]); where a frame puts its two ends
//! ([`endpoints`]).
//!
//! A connector's preset draws from its frame's top-left corner to its bottom-right one; flips
//! and a rotation put those corners on its ends. Elbow and curved connectors are
//! `bentConnector2`..`5` and `curvedConnector2`..`5` (one to four bends), their adjustments
//! the bends' places as 1/100000 of the frame. What 0.1 measured: an end leaves its site
//! along the site's angle; ends facing each other with room between them bend halfway; ends
//! at right angles with the end ahead bend once; otherwise the route steps a quarter inch out
//! of the start (or to the middle of the gap between the shapes) and runs past the end shape
//! the same way; an extent of zero is written as a point; the frame's rotation follows the
//! way the route leaves its start.
//!
//! Lengths are EMU, angles 1/60000 degree, in the slide's space.
//!
//! Must not: know a shape, a slide or a group (the caller places the ends on the slide and
//! maps the route into its container), or write XML.

/// How far a route steps out of a site before it turns: a quarter inch (measured, at any
/// size).
pub const STUB: f64 = 228_600.0;
/// The least extent PowerPoint writes for an elbow or curved connector's frame: a point.
pub const MIN_EXTENT: f64 = 12_700.0;
/// A quarter turn.
const QUARTER: f64 = 5_400_000.0;

/// A point, EMU.
pub type Point = (f64, f64);
/// A box, EMU: left, top, right, bottom.
pub type Bounds = (f64, f64, f64, f64);
/// A unit axis vector.
pub type Direction = (i32, i32);

/// A connector's kind, as a tool names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `straightConnector1`.
    Straight,
    /// `bentConnector<n>`.
    Elbow,
    /// `curvedConnector<n>`.
    Curved,
}

impl Kind {
    /// The preset family it draws with.
    #[must_use]
    pub fn family(self) -> &'static str {
        match self {
            Kind::Straight => "straightConnector1",
            Kind::Elbow => "bentConnector",
            Kind::Curved => "curvedConnector",
        }
    }

    /// The kind a connector's preset draws (0.1's `connector_kind`): `None` for one that is
    /// not routed.
    #[must_use]
    pub fn of_preset(preset: &str) -> Option<Kind> {
        let bends = |family: &str| {
            preset
                .strip_prefix(family)
                .is_some_and(|n| matches!(n, "2" | "3" | "4" | "5"))
        };
        match preset {
            "straightConnector1" | "line" => Some(Kind::Straight),
            _ if bends("bentConnector") => Some(Kind::Elbow),
            _ if bends("curvedConnector") => Some(Kind::Curved),
            _ => None,
        }
    }
}

/// One end of a connector, on the slide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct End {
    /// Where it is.
    pub point: Point,
    /// The way a route leaves it, for an end on a shape's site; `None` for a free end.
    pub direction: Option<Direction>,
    /// The box of the shape it is on, if any.
    pub bounds: Option<Bounds>,
}

impl End {
    /// A free end at `point`.
    #[must_use]
    pub fn free(point: Point) -> End {
        End {
            point,
            direction: None,
            bounds: None,
        }
    }
}

/// A connector's transform and geometry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Its preset.
    pub preset: String,
    /// `a:off@x`.
    pub x: i64,
    /// `a:off@y`.
    pub y: i64,
    /// `a:ext@cx`.
    pub cx: i64,
    /// `a:ext@cy`.
    pub cy: i64,
    /// `a:xfrm@rot`.
    pub rot: i64,
    /// `a:xfrm@flipH`.
    pub flip_h: bool,
    /// `a:xfrm@flipV`.
    pub flip_v: bool,
    /// Each adjustment, in the preset's order.
    pub adjustments: Vec<(String, i64)>,
}

/// Python's `round` of a float to an integer: half to even.
#[allow(clippy::cast_possible_truncation)]
fn whole(value: f64) -> i64 {
    value.round_ties_even() as i64
}

/// The axis direction nearest an angle (0.1's `axis`).
#[must_use]
pub fn axis(angle: f64) -> Direction {
    #[allow(clippy::cast_possible_truncation)]
    let quarter = (angle / QUARTER).round_ties_even() as i64;
    match quarter.rem_euclid(4) {
        0 => (1, 0),
        1 => (0, 1),
        2 => (-1, 0),
        _ => (0, -1),
    }
}

/// A rotation taking `direction` onto +x, applied to `p`.
fn to_normal(direction: Direction, p: Point) -> Point {
    match direction {
        (1, 0) => p,
        (0, 1) => (p.1, -p.0),
        (-1, 0) => (-p.0, -p.1),
        _ => (-p.1, p.0),
    }
}

/// The inverse of [`to_normal`].
fn from_normal(direction: Direction, p: Point) -> Point {
    match direction {
        (1, 0) => p,
        (0, 1) => (-p.1, p.0),
        (-1, 0) => (-p.0, -p.1),
        _ => (p.1, -p.0),
    }
}

fn box_through(direction: Direction, bounds: Bounds, origin: Point) -> Bounds {
    let a = to_normal(direction, (bounds.0, bounds.1));
    let b = to_normal(direction, (bounds.2, bounds.3));
    (
        a.0.min(b.0) - origin.0,
        a.1.min(b.1) - origin.1,
        a.0.max(b.0) - origin.0,
        a.1.max(b.1) - origin.1,
    )
}

/// Whether the axis-aligned segment `a`-`b` touches the closed box.
fn touches(bounds: Bounds, a: Point, b: Point) -> bool {
    let (low_x, high_x) = (a.0.min(b.0), a.0.max(b.0));
    let (low_y, high_y) = (a.1.min(b.1), a.1.max(b.1));
    low_x <= bounds.2 && high_x >= bounds.0 && low_y <= bounds.3 && high_y >= bounds.1
}

/// Directions for ends not on a shape: facing each other along the axis the attached end
/// uses, or horizontally when neither is attached (0.1's `free_directions`).
#[must_use]
pub fn free_directions(start: &End, end: &End) -> (Direction, Direction) {
    let (ds, de) = match (start.direction, end.direction) {
        (Some(s), Some(e)) => (s, e),
        (Some(s), None) => (s, (-s.0, -s.1)),
        (None, Some(e)) => ((-e.0, -e.1), e),
        (None, None) => {
            let s = if end.point.0 >= start.point.0 { (1, 0) } else { (-1, 0) };
            (s, (-s.0, -s.1))
        }
    };
    (ds, de)
}

/// An elbow's corner points from `start` to `end`, both included: three to six points (one
/// to four bends; a zero-length middle run kept, as PowerPoint keeps it) (0.1's `route`).
#[must_use]
pub fn route(start: &End, end: &End) -> Vec<Point> {
    let (ds, de) = free_directions(start, end);
    let origin = to_normal(ds, start.point);
    let target = to_normal(ds, end.point);
    let facing = to_normal(ds, (f64::from(de.0), f64::from(de.1)));
    let (x, y) = (target.0 - origin.0, target.1 - origin.1);
    let a = start
        .bounds
        .map_or((0.0, 0.0, 0.0, 0.0), |b| box_through(ds, b, origin));
    let b = end.bounds.map_or((x, y, x, y), |b| box_through(ds, b, origin));
    route_normal(x, y, facing, a, b)
        .into_iter()
        .map(|(px, py)| from_normal(ds, (px + origin.0, py + origin.1)))
        .collect()
}

/// `facing` as one of the axis directions (a rotation by quarter turns keeps it one).
fn facing_of(facing: Point) -> Direction {
    #[allow(clippy::cast_possible_truncation)]
    let unit = |v: f64| v.round_ties_even() as i32;
    (unit(facing.0), unit(facing.1))
}

/// The route with the start at the origin leaving along +x; `facing` is the end's way
/// (0.1's `_route_normal`).
#[allow(clippy::many_single_char_names, clippy::too_many_lines)]
fn route_normal(x: f64, y: f64, facing: Point, a: Bounds, b: Bounds) -> Vec<Point> {
    let ahead = (b.0 > a.2).then(|| (a.2 + b.0) / 2.0);
    let behind = (b.2 < a.0).then(|| (b.2 + a.0) / 2.0);
    let stub = py_max(a.2, 0.0) + STUB;
    let overlap = a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3;
    let depart = |y2: f64| -> f64 {
        if let Some(ahead) = ahead {
            return ahead;
        }
        let (low, high) = if 0.0 <= y2 { (0.0, y2) } else { (y2, 0.0) };
        if low <= b.3 && b.1 <= high {
            return py_max(py_max(a.2, b.2), 0.0) + STUB;
        }
        stub
    };
    match facing_of(facing) {
        (-1, 0) => {
            if x > 0.0 {
                return vec![(0.0, 0.0), (x / 2.0, 0.0), (x / 2.0, y), (x, y)];
            }
            let y2 = between(a, b, y);
            let x1 = depart(y2);
            // a quarter inch out of the end's site, not out of its shape's box: PowerPoint's
            // (probe connector-routing; 0.1 stepped out of the box, which differs for a site
            // inside it, an ellipse's diagonal ones)
            let mut x3 = x - STUB;
            if touches(a, (x3, y2), (x3, y)) {
                x3 = py_min(a.0, x) - STUB;
            }
            vec![(0.0, 0.0), (x1, 0.0), (x1, y2), (x3, y2), (x3, y), (x, y)]
        }
        (1, 0) => {
            let turn = py_max(py_max(py_max(a.2, b.2), x), 0.0) + STUB;
            let candidate = vec![(0.0, 0.0), (turn, 0.0), (turn, y), (x, y)];
            let segments: Vec<(Point, Point)> = candidate
                .windows(2)
                .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
                .collect();
            let by_a = !overlap && segments.iter().skip(1).any(|(p, q)| touches(a, *p, *q));
            let by_b = !overlap
                && segments
                    .iter()
                    .take(segments.len().saturating_sub(1))
                    .any(|(p, q)| touches(b, *p, *q));
            if by_a {
                let y2 = a.3 + STUB;
                let x3 = behind.unwrap_or_else(|| py_max(b.2, x) + STUB);
                return vec![(0.0, 0.0), (stub, 0.0), (stub, y2), (x3, y2), (x3, y), (x, y)];
            }
            if by_b {
                // round the end shape on its nearer side
                let y2 = if b.3 <= -b.1 { b.3 + STUB } else { b.1 - STUB };
                let x1 = depart(y2);
                let x3 = py_max(b.2, x) + STUB;
                return vec![(0.0, 0.0), (x1, 0.0), (x1, y2), (x3, y2), (x3, y), (x, y)];
            }
            candidate
        }
        (_, sign) => {
            // the end is at right angles: reached travelling against the way it faces
            let direction = if y > 0.0 { 1 } else { -1 };
            if x > 0.0 && y != 0.0 && direction == -sign {
                return vec![(0.0, 0.0), (x, 0.0), (x, y)];
            }
            let y2 = if sign < 0 {
                if a.3 < b.1 {
                    (a.3 + b.1) / 2.0
                } else {
                    py_min(py_min(a.1, b.1), y) - STUB
                }
            } else if a.1 > b.3 {
                (b.3 + a.1) / 2.0
            } else {
                py_max(py_max(a.3, b.3), y) + STUB
            };
            let x1 = depart(y2);
            vec![(0.0, 0.0), (x1, 0.0), (x1, y2), (x, y2), (x, y)]
        }
    }
}

/// A run across the route: midway between the shapes, or clear of both (0.1's `_between`).
fn between(a: Bounds, b: Bounds, y: f64) -> f64 {
    if b.1 > a.3 {
        return (a.3 + b.1) / 2.0;
    }
    if a.1 > b.3 {
        return (b.3 + a.1) / 2.0;
    }
    if y >= 0.0 {
        py_max(a.3, b.3) + STUB
    } else {
        py_min(a.1, b.1) - STUB
    }
}

/// Python's `max(a, b)`: `b` only where it is larger.
fn py_max(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

/// Python's `min(a, b)`: `b` only where it is smaller.
fn py_min(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

/// The linear map from a frame's local axes to the slide's: the rotation (a quarter-turn
/// multiple) after the flips.
fn matrix(rot: i64, flip_h: bool, flip_v: bool) -> (f64, f64, f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let angle = (rot as f64 / 60000.0).to_radians();
    let (cos, sin) = (angle.cos().round_ties_even(), angle.sin().round_ties_even());
    let fx = if flip_h { -1.0 } else { 1.0 };
    let fy = if flip_v { -1.0 } else { 1.0 };
    (cos * fx, -sin * fy, sin * fx, cos * fy)
}

/// `(rot, flipH, flipV)` as PowerPoint writes a connector leaving along `direction` towards
/// an end `dx`, `dy` away (0.1's `_spelling`).
fn spelling(direction: Direction, dx: f64, dy: f64) -> (i64, bool, bool) {
    let rot = match direction {
        (_, y) if y > 0 => 5_400_000,
        (_, y) if y < 0 => 16_200_000,
        (x, _) if x > 0 => 0,
        _ => 10_800_000,
    };
    let sign = |v: f64| if v > 0.0 { 1 } else { -1 };
    let m = matrix(rot, false, false);
    let sx = if dx == 0.0 { sign(m.0 + m.1) } else { sign(dx) };
    let sy = if dy == 0.0 { sign(m.2 + m.3) } else { sign(dy) };
    if direction.1 != 0 {
        // a vertical start: PowerPoint's two fixed spellings
        if (sx, sy) == (1, -1) {
            return (5_400_000, true, true);
        }
        if (sx, sy) == (1, 1) {
            return (16_200_000, true, false);
        }
    }
    for flip_h in [false, true] {
        for flip_v in [false, true] {
            let m = matrix(rot, flip_h, flip_v);
            if sign(m.0 + m.1) == sx && sign(m.2 + m.3) == sy {
                return (rot, flip_h, flip_v);
            }
        }
    }
    (rot, false, false)
}

/// A `straightConnector1` from `start` to `end`: flips, never a rotation (0.1's
/// `straight_frame`).
#[must_use]
pub fn straight_frame(start: Point, end: Point) -> Frame {
    let ((x1, y1), (x2, y2)) = (start, end);
    Frame {
        preset: "straightConnector1".into(),
        x: whole(py_min(x1, x2)),
        y: whole(py_min(y1, y2)),
        cx: whole((x2 - x1).abs()),
        cy: whole((y2 - y1).abs()),
        rot: 0,
        flip_h: x2 < x1,
        flip_v: y2 < y1,
        adjustments: Vec::new(),
    }
}

/// The frame and adjustments that draw `points` (from [`route`]) with a `<family><n>`
/// (`bentConnector`, `curvedConnector`) (0.1's `bent_frame`); `None` for a route of other
/// than two to five segments.
#[must_use]
pub fn bent_frame(points: &[Point], family: &str) -> Option<Frame> {
    let count = points.len().checked_sub(1)?;
    if !(2..=5).contains(&count) {
        return None;
    }
    let (sx, sy) = *points.first()?;
    let (ex, ey) = *points.last()?;
    let second = *points.get(1)?;
    let first = (second.0 - sx, second.1 - sy);
    let mut direction = if first.0.abs() >= first.1.abs() {
        (if first.0 >= 0.0 { 1 } else { -1 }, 0)
    } else {
        (0, if first.1 >= 0.0 { 1 } else { -1 })
    };
    if first == (0.0, 0.0) {
        // a zero-length first run: fall back to where the end is
        direction = (if ex >= sx { 1 } else { -1 }, 0);
    }
    let (dx, dy) = (ex - sx, ey - sy);
    let (rot, flip_h, flip_v) = spelling(direction, dx, dy);
    let sideways = rot == 5_400_000 || rot == 16_200_000;
    let (width, height) = if sideways {
        (dy.abs(), dx.abs())
    } else {
        (dx.abs(), dy.abs())
    };
    let (x, y) = if sideways {
        ((sx + ex) / 2.0 - width / 2.0, (sy + ey) / 2.0 - height / 2.0)
    } else {
        (py_min(sx, ex), py_min(sy, ey))
    };
    let (cx, cy) = (py_max(width, MIN_EXTENT), py_max(height, MIN_EXTENT));
    let (a, b, c, d) = matrix(rot, flip_h, flip_v);
    let determinant = a * d - b * c;
    let local = |p: Point| {
        let (vx, vy) = (p.0 - sx, p.1 - sy);
        ((d * vx - b * vy) / determinant, (-c * vx + a * vy) / determinant)
    };
    let fraction = |value: f64, extent: f64| whole(value / extent * 100_000.0);
    let mut values = Vec::new();
    if count >= 3 {
        values.push(fraction(local(*points.get(1)?).0, cx));
    }
    if count >= 4 {
        values.push(fraction(local(*points.get(2)?).1, cy));
    }
    if count == 5 {
        values.push(fraction(local(*points.get(3)?).0, cx));
    }
    Some(Frame {
        preset: format!("{family}{count}"),
        x: whole(x),
        y: whole(y),
        cx: whole(cx),
        cy: whole(cy),
        rot,
        flip_h,
        flip_v,
        adjustments: ["adj1", "adj2", "adj3"]
            .iter()
            .map(|n| (*n).to_owned())
            .zip(values)
            .collect(),
    })
}

/// The frame of a connector of `kind` from `start` to `end` (0.1's `frame_for`).
#[must_use]
pub fn frame_for(kind: Kind, start: &End, end: &End) -> Option<Frame> {
    match kind {
        Kind::Straight => Some(straight_frame(start.point, end.point)),
        _ => bent_frame(&route(start, end), kind.family()),
    }
}

/// Where a frame puts a connector's two ends: its local top-left and bottom-right corners
/// through the flips and the rotation about its centre (0.1's `endpoints`).
#[must_use]
pub fn endpoints(frame: (f64, f64, f64, f64), rot: f64, flip_h: bool, flip_v: bool) -> (Point, Point) {
    let (x, y, cx, cy) = frame;
    let (centre_x, centre_y) = (x + cx / 2.0, y + cy / 2.0);
    let angle = (rot / 60000.0).to_radians();
    let (cos, sin) = (angle.cos(), angle.sin());
    let place = |mut lx: f64, mut ly: f64| {
        if flip_h {
            lx = cx - lx;
        }
        if flip_v {
            ly = cy - ly;
        }
        let (vx, vy) = (lx - cx / 2.0, ly - cy / 2.0);
        (centre_x + vx * cos - vy * sin, centre_y + vx * sin + vy * cos)
    };
    (place(0.0, 0.0), place(cx, cy))
}

#[cfg(test)]
mod tests;
