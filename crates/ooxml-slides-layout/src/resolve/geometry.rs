//! Owns: where a member of a sheet is drawn (pptx-agent 0.1's `edit/geometry.py`): its frame
//! turned by its flips and rotation and carried out through every enclosing group
//! ([`Placement::corners`]), a connector's or a line's route through the same
//! ([`Placement::route`]), the box around either ([`Placement::drawn_bounds`]), and how much
//! of a route crosses a box ([`length_inside`]).
//!
//! The transform as OOXML defines it: a point of the frame is mirrored within the frame by
//! `flipH`/`flipV`, then turned clockwise by `rot` about the frame's centre; inside a group
//! the result is in the group's child space (`chOff`/`chExt`), mapped onto the group's frame,
//! where the group's own flips and rotation apply, and so on outwards. A placeholder that
//! states no frame takes its chain's (as the resolver places it); its flips and rotation are
//! only its own. A connector's route is its preset's path: the diagonal, the elbows of
//! `bentConnector2`-`5` through `adj1`-`adj3`, the Béziers of `curvedConnector2` and `3`
//! sampled, the longer curved ones along their elbow.
//!
//! Must not: measure text (a table's drawn rows are the caller's, from `fit_tables`).

use super::{xfrm_of, Layer, SheetContext};
use crate::placeholder;
use ooxml_drawingml::source::{Geometry, Xfrm};
use ooxml_drawingml::tree::Node;

/// A point, EMU.
pub type Point = (f64, f64);

/// A box, EMU: left, top, width, height.
pub type Bounds = (f64, f64, f64, f64);

/// What places a member on its slide: its frame, its own flips and rotation, its line
/// preset where it draws a route, and its groups' frames (outermost first).
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Its frame: its own, else (a placeholder's) its chain's; `None` where none is known.
    pub frame: Option<Xfrm>,
    /// Its own `a:xfrm` (flips and rotation).
    pub own: Option<Xfrm>,
    /// A connector or line preset and its adjustments (`adj1`-`adj3` as fractions; 0.5
    /// unstated): what it routes along.
    pub line: Option<(String, [f64; 3])>,
    /// Whether it is a connector (`p:cxnSp`).
    pub connector: bool,
    /// Each enclosing group's frame and child space, outermost first; a group without a
    /// frame does not move what it holds.
    pub groups: Vec<(Xfrm, Option<Xfrm>)>,
}

impl SheetContext<'_> {
    /// Where the member at index `path` of the sheet's shape tree is placed; `None` where the
    /// path leads to nothing.
    #[must_use]
    pub fn placement(&self, path: &[usize]) -> Option<Placement> {
        self.placed(self.own.shapes(), path)
    }

    /// The shape tree of the slide's layout or master, as `layer` says; none for the slide's own.
    pub(crate) fn template_shapes(&self, layer: Layer) -> &[Node] {
        match layer {
            Layer::Layout => self.layout.as_ref().map_or(&[], |(l, _)| &l.sheet.shapes),
            Layer::Master => self.master.as_ref().map_or(&[], |(m, _)| &m.sheet.shapes),
            Layer::Slide | Layer::Notes => &[],
        }
    }

    /// [`SheetContext::placement`] of a member of the slide's layout or master.
    pub(crate) fn template_placement(&self, layer: Layer, path: &[usize]) -> Option<Placement> {
        self.placed(self.template_shapes(layer), path)
    }

    /// The box in which the layout, else the master, puts the slide's placeholder at `path`: where it
    /// stands until the slide gives it a frame of its own. `None` for any other member.
    pub(crate) fn given_box(&self, path: &[usize]) -> Option<Bounds> {
        let stated = match self.node(path)? {
            Node::Table(table) => table.placeholder.as_ref(),
            Node::Frame(frame) => frame.placeholder.as_ref(),
            node => placeholder::of(node),
        };
        let (chain, ..) = self.chain(Some(stated?));
        let on = |layer: Layer, at: Option<usize>| self.template_placement(layer, &[at?])?.drawn_bounds(None);
        on(Layer::Layout, chain.layout).or_else(|| on(Layer::Master, chain.master))
    }

    /// Where the member at index `path` of the shape tree `shapes` is placed.
    fn placed(&self, shapes: &[Node], path: &[usize]) -> Option<Placement> {
        let (&first, rest) = path.split_first()?;
        let mut node = shapes.get(first)?;
        let mut groups = Vec::new();
        for &index in rest {
            let Node::Group(group) = node else {
                return None;
            };
            if let Some(xfrm) = &group.xfrm {
                groups.push((xfrm.clone(), group.child_xfrm.clone()));
            }
            node = group.children.get(index)?;
        }
        let own = xfrm_of(node).cloned();
        // a placeholder that states no frame takes its chain's
        let (_, layout, master) = self.chain(placeholder::of(node));
        let frame = own
            .clone()
            .or_else(|| layout.and_then(xfrm_of).cloned())
            .or_else(|| master.and_then(xfrm_of).cloned());
        let (line, connector) = match node {
            Node::Shape(shape) => (line_preset(shape.geometry.as_ref()), false),
            Node::Connector(c) => (line_preset(c.geometry.as_ref()), true),
            _ => (None, false),
        };
        Some(Placement {
            frame,
            own,
            line,
            connector,
            groups,
        })
    }
}

/// A line preset's name and adjustments, where `geometry` is one.
fn line_preset(geometry: Option<&Geometry>) -> Option<(String, [f64; 3])> {
    let Some(Geometry::Preset { name, adjust }) = geometry else {
        return None;
    };
    let connector = |kind: &str| {
        name.strip_prefix(kind)
            .and_then(|r| r.strip_prefix("Connector"))
            .is_some_and(|n| matches!(n, "2" | "3" | "4" | "5"))
    };
    if !(matches!(name.as_str(), "line" | "straightConnector1") || connector("bent") || connector("curved")) {
        return None;
    }
    let value = |wanted: &str| {
        adjust
            .iter()
            .find(|(n, _)| n == wanted)
            .map_or(0.5, |(_, v)| v / 100_000.0)
    };
    Some((name.clone(), [value("adj1"), value("adj2"), value("adj3")]))
}

/// `points` of `frame` through `xfrm`'s flips and rotation (none without one).
fn turn(points: &[Point], frame: &Xfrm, xfrm: Option<&Xfrm>) -> Vec<Point> {
    let (centre_x, centre_y) = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
    let angle = xfrm.map_or(0.0, |x| x.rotation / 60_000.0).to_radians();
    let (sin, cos) = angle.sin_cos();
    let (flip_h, flip_v) = xfrm.map_or((false, false), |x| (x.flip_h, x.flip_v));
    points
        .iter()
        .map(|&(mut px, mut py)| {
            if flip_h {
                px = 2.0 * centre_x - px;
            }
            if flip_v {
                py = 2.0 * centre_y - py;
            }
            let (dx, dy) = (px - centre_x, py - centre_y);
            (centre_x + dx * cos - dy * sin, centre_y + dx * sin + dy * cos)
        })
        .collect()
}

fn bezier(p0: Point, p1: Point, p2: Point, p3: Point) -> impl Iterator<Item = Point> {
    const STEPS: u8 = 16;
    (1..=STEPS).map(move |index| {
        let t = f64::from(index) / f64::from(STEPS);
        let u = 1.0 - t;
        let at =
            |a: f64, b: f64, c: f64, d: f64| u.powi(3) * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t.powi(3) * d;
        (at(p0.0, p1.0, p2.0, p3.0), at(p0.1, p1.1, p2.1, p3.1))
    })
}

/// A line preset's path in a frame `w` by `h`, before flips and rotation.
fn local_route(name: &str, [a1, a2, a3]: [f64; 3], w: f64, h: f64) -> Vec<Point> {
    if matches!(name, "line" | "straightConnector1") {
        return vec![(0.0, 0.0), (w, h)];
    }
    let (x1, y2, x3) = (w * a1, h * a2, w * a3);
    let count = name.chars().last();
    let elbow = match count {
        Some('2') => vec![(0.0, 0.0), (w, 0.0), (w, h)],
        Some('3') => vec![(0.0, 0.0), (x1, 0.0), (x1, h), (w, h)],
        Some('4') => vec![(0.0, 0.0), (x1, 0.0), (x1, y2), (w, y2), (w, h)],
        _ => vec![(0.0, 0.0), (x1, 0.0), (x1, y2), (x3, y2), (x3, h), (w, h)],
    };
    if name.starts_with("bent") {
        return elbow;
    }
    match count {
        Some('2') => std::iter::once((0.0, 0.0))
            .chain(bezier((0.0, 0.0), (w / 2.0, 0.0), (w, h / 2.0), (w, h)))
            .collect(),
        Some('3') => std::iter::once((0.0, 0.0))
            .chain(bezier((0.0, 0.0), (x1 / 2.0, 0.0), (x1, h / 4.0), (x1, h / 2.0)))
            .chain(bezier((x1, h / 2.0), (x1, h * 3.0 / 4.0), ((w + x1) / 2.0, h), (w, h)))
            .collect(),
        _ => elbow,
    }
}

impl Placement {
    /// Whether it is drawn turned or mirrored, by its own frame or a group's.
    #[must_use]
    pub fn turned(&self) -> bool {
        let groups = self.groups.iter().map(|(frame, _)| frame);
        let mut frames = self.own.iter().chain(groups);
        frames.any(|frame| frame.rotation % 21_600_000.0 != 0.0 || frame.flip_h || frame.flip_v)
    }

    /// Points in the member's parent space carried out through its groups onto the slide.
    fn to_slide(&self, mut points: Vec<Point>) -> Vec<Point> {
        for (frame, child) in self.groups.iter().rev() {
            let child = child.as_ref().unwrap_or(frame);
            let sx = if child.width == 0.0 {
                1.0
            } else {
                frame.width / child.width
            };
            let sy = if child.height == 0.0 {
                1.0
            } else {
                frame.height / child.height
            };
            let mapped: Vec<Point> = points
                .iter()
                .map(|&(px, py)| (frame.x + (px - child.x) * sx, frame.y + (py - child.y) * sy))
                .collect();
            points = turn(&mapped, frame, Some(frame));
        }
        points
    }

    /// The four corners of its frame as drawn on the slide.
    #[must_use]
    pub fn corners(&self) -> Option<Vec<Point>> {
        let f = self.frame.as_ref()?;
        let corners = [
            (f.x, f.y),
            (f.x + f.width, f.y),
            (f.x + f.width, f.y + f.height),
            (f.x, f.y + f.height),
        ];
        Some(self.to_slide(turn(&corners, f, self.own.as_ref())))
    }

    /// The box on the slide around `rect` (`x0, y0, x1, y1`, EMU from its frame's top-left
    /// corner in a frame scaled by `scale`, as text is laid out at its groups' scale): the
    /// rectangle's corners in the frame, turned with it and carried out through its groups
    /// (0.1's `fit._slide_rect`).
    #[must_use]
    pub fn rect_on_slide(&self, rect: (f64, f64, f64, f64), scale: (f64, f64)) -> Option<(f64, f64, f64, f64)> {
        let f = self.frame.as_ref()?;
        let (sx, sy) = scale;
        let (x0, y0, x1, y1) = rect;
        let corners = [
            (f.x + x0 / sx, f.y + y0 / sy),
            (f.x + x1 / sx, f.y + y0 / sy),
            (f.x + x1 / sx, f.y + y1 / sy),
            (f.x + x0 / sx, f.y + y1 / sy),
        ];
        let points = self.to_slide(turn(&corners, f, self.own.as_ref()));
        let (mut a0, mut b0) = (f64::INFINITY, f64::INFINITY);
        let (mut a1, mut b1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &(x, y) in &points {
            (a0, b0, a1, b1) = (a0.min(x), b0.min(y), a1.max(x), b1.max(y));
        }
        Some((a0, b0, a1, b1))
    }

    /// Points of its frame (EMU from its top-left corner) as drawn on the slide: turned with it and
    /// carried out through its groups.
    #[must_use]
    pub fn on_slide(&self, points: &[Point]) -> Option<Vec<Point>> {
        let f = self.frame.as_ref()?;
        let points: Vec<Point> = points.iter().map(|&(x, y)| (f.x + x, f.y + y)).collect();
        Some(self.to_slide(turn(&points, f, self.own.as_ref())))
    }

    /// A connector's or line's drawn path on the slide; `None` for any other member (a
    /// connector with no line preset draws its frame).
    #[must_use]
    pub fn route(&self) -> Option<Vec<Point>> {
        let (name, adjust) = self.line.as_ref()?;
        let f = self.frame.as_ref()?;
        let points: Vec<Point> = local_route(name, *adjust, f.width, f.height)
            .into_iter()
            .map(|(x, y)| (f.x + x, f.y + y))
            .collect();
        Some(self.to_slide(turn(&points, f, self.own.as_ref())))
    }

    /// What it draws on the slide: the box around its route or its turned frame, unrounded
    /// (0.1 rounds each to EMU, ties to even);
    /// a table's width and height its `grid`'s (its columns' widths and its rows' drawn
    /// heights, summed), each where not 0.
    #[must_use]
    pub fn drawn_bounds(&self, grid: Option<(f64, f64)>) -> Option<Bounds> {
        let points = self.route().or_else(|| self.corners())?;
        let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
        let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &(x, y) in &points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let (mut width, mut height) = (x1 - x0, y1 - y0);
        if let Some((columns, rows)) = grid {
            if columns != 0.0 {
                width = columns;
            }
            if rows != 0.0 {
                height = rows;
            }
        }
        Some((x0, y0, width, height))
    }
}

/// How much of segment `a`-`b` lies inside `area` `(x0, y0, x1, y1)` (Liang-Barsky).
fn clip(a: Point, b: Point, area: (f64, f64, f64, f64)) -> f64 {
    let (x0, y0, x1, y1) = area;
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for (p, q) in [(-dx, a.0 - x0), (dx, x1 - a.0), (-dy, a.1 - y0), (dy, y1 - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return 0.0;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            low = low.max(t);
        } else {
            high = high.min(t);
        }
        if low > high {
            return 0.0;
        }
    }
    (high - low) * dx.hypot(dy)
}

/// The length of a polyline inside an axis-aligned `area` `(x0, y0, x1, y1)`.
#[must_use]
pub fn length_inside(points: &[Point], area: (f64, f64, f64, f64)) -> f64 {
    points
        .windows(2)
        .filter_map(|pair| match pair {
            [a, b] => Some(clip(*a, *b, area)),
            _ => None,
        })
        .sum()
}

#[cfg(test)]
mod tests;
