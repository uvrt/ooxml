//! Owns: how an SVG element is painted, as a slide's shape can be: its fill (a colour, or its
//! gradient carried through every transform into the one direction and the stops a slide's
//! gradient has), its outline (its arrowheads from markers) and its shadow (`feDropShadow`, the
//! blur and offset that say the same, `drop-shadow()`) or blur.

use super::affine::Affine;
use super::dash::{Dashes, Left, Walk};
use super::geometry::UNBLURRED;
use super::looks::OF_LOOK;
use super::style::Node;
use super::{theme_name, Around, Colour, Fill, Form, Head, Reader, Shadow, Stroke, Way};
use crate::freeform::Point;
use std::str::FromStr;
use svgtypes::{Color, FilterValue, FilterValueListParser, FuncIRI, ViewBox};

/// The widest outline a slide's shape has, points; a shadow is moved and blurred no further.
const WIDEST: f64 = 1_584.0;

/// What a gradient is drawn from: `value = g . p + k` in the slide's points, or its circle, with
/// what is one long across and down in the SVG, which an ellipse differs in.
enum Shade {
    Linear(Point, f64),
    Radial {
        middle: Point,
        focus: Point,
        radius: f64,
        axes: (Point, Point),
    },
}

/// What a filter makes of a shape.
pub(super) enum Effect {
    Shadow(Shadow),
    /// A blur alone: its standard deviation, points.
    Blur(f64),
}

/// The box a slide's gradient runs over: its middle on the slide, its size, and how the frame it
/// lies in is turned and flipped.
struct Ground {
    middle: Point,
    size: (f64, f64),
    degrees: f64,
    flips: (bool, bool),
    /// It is filled as an ellipse.
    oval: bool,
}

impl Ground {
    /// Of what `form` fills or, `reach` around it, outlines: of all of it, or of `part` of it.
    fn of(form: &Form, part: Option<&[Point]>, reach: f64) -> Ground {
        let (middle, (w, h), degrees, flips) = match form {
            Form::Preset {
                frame: [x, y, w, h],
                degrees,
                ..
            } => {
                let middle = (x + w / 2.0, y + h / 2.0);
                match part.and_then(|points| around(points, middle, *degrees)) {
                    Some((middle, size)) => (middle, size, *degrees, (false, false)),
                    None => (middle, (*w, *h), *degrees, (false, false)),
                }
            }
            Form::Path(path) => {
                let (x0, y0, x1, y1) = path.extent();
                let middle = (x0.midpoint(x1), y0.midpoint(y1));
                (middle, (x1 - x0, y1 - y0), 0.0, (false, false))
            }
            Form::Line(p, q) => (
                (p.0.midpoint(q.0), p.1.midpoint(q.1)),
                ((p.0 - q.0).abs(), (p.1 - q.1).abs()),
                0.0,
                (q.0 < p.0, q.1 < p.1),
            ),
        };
        Ground {
            middle,
            size: (w + 2.0 * reach, h + 2.0 * reach),
            degrees,
            flips,
            oval: matches!(form, Form::Preset { name: "ellipse", .. }) && reach == 0.0,
        }
    }

    /// The direction `degrees` of the slide in its frame.
    fn direction(&self, degrees: f64) -> f64 {
        let across = degrees - self.degrees;
        let across = if self.flips.0 { 180.0 - across } else { across };
        if self.flips.1 { -across } else { across }.rem_euclid(360.0)
    }

    /// The place `p` of the slide in it, from its top left corner.
    fn place(&self, p: Point) -> Point {
        let (x, y) = turned((p.0 - self.middle.0, p.1 - self.middle.1), -self.degrees);
        let own = |v: f64, flipped: bool, side: f64| side / 2.0 + if flipped { -v } else { v };
        (own(x, self.flips.0, self.size.0), own(y, self.flips.1, self.size.1))
    }
}

/// `p` turned clockwise around nothing.
fn turned((x, y): Point, degrees: f64) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// The middle on the slide and the size of the box around `points`, turned by `degrees` as the
/// frame around `middle` is.
fn around(points: &[Point], middle: Point, degrees: f64) -> Option<(Point, (f64, f64))> {
    let mut own = points
        .iter()
        .map(|p| turned((p.0 - middle.0, p.1 - middle.1), -degrees));
    let first = own.next()?;
    let (low, high) = own.fold((first, first), |(low, high), p| {
        ((low.0.min(p.0), low.1.min(p.1)), (high.0.max(p.0), high.1.max(p.1)))
    });
    let at = turned((low.0.midpoint(high.0), low.1.midpoint(high.1)), degrees);
    let size = (high.0 - low.0, high.1 - low.1);
    Some(((middle.0 + at.0, middle.1 + at.1), size))
}

/// The circles around `focus`, the one `radius` wide around `middle`, on a box of `size`, its
/// corner at nothing: how many times as large the outermost one is that goes round a box in its
/// shape with all of it, and that box as shares of `size` inside it. A slide's circles go to the
/// one round its gradient's box (`a:tileRect`), around the point it names (measured:
/// powerpoint/observations/svg-paint.json). `None` where the focus lies too near the edge.
fn circles(middle: Point, focus: Point, radius: f64, (w, h): (f64, f64)) -> Option<(f64, [f64; 4])> {
    let half = |side: f64| radius * side / w.hypot(h);
    let (across, down) = (half(w), half(h));
    let (x, y) = (middle.0 - focus.0, middle.1 - focus.1);
    // each side of the box lies this many times its place at the circle's own size
    let sides = [
        (focus.0, across - x),
        (w - focus.0, across + x),
        (focus.1, down - y),
        (h - focus.1, down + y),
    ];
    if sides.iter().any(|(_, reach)| *reach <= 0.02 * radius) {
        return None;
    }
    let times = sides.iter().map(|(far, reach)| far / reach).fold(0.0, f64::max);
    let (x, y) = (focus.0 + x * times, focus.1 + y * times);
    let reach = [
        (x - across * times) / w,
        (y - down * times) / h,
        1.0 - (x + across * times) / w,
        1.0 - (y + down * times) / h,
    ];
    (times > 1e-9 && reach.iter().all(|v| v.abs() < 1_000.0)).then_some((times, reach))
}

/// A share of one (`0.4`, `40%`), within 0 to 1.
pub(super) fn share(text: &str) -> Option<f64> {
    let (number, of) = match text.trim().strip_suffix('%') {
        Some(percent) => (percent, 100.0),
        None => (text.trim(), 1.0),
    };
    let value: f64 = number.trim().parse().ok()?;
    value.is_finite().then_some((value / of).clamp(0.0, 1.0))
}

impl Colour {
    fn plain(rgb: [u8; 3], alpha: f64, stated: bool) -> Colour {
        Colour {
            theme: None,
            rgb,
            alpha,
            stated,
        }
    }

    fn of(c: Color) -> Colour {
        Colour::plain([c.red, c.green, c.blue], f64::from(c.alpha) / 255.0, true)
    }

    fn faded(mut self, by: f64) -> Colour {
        self.alpha *= by;
        self
    }

    /// The colour `share` of the way from this one to `other`.
    fn towards(&self, other: &Colour, share: f64) -> Colour {
        if share <= 0.0 || self == other {
            return self.clone();
        }
        if share >= 1.0 {
            return other.clone();
        }
        let mixed = |a: u8, b: u8| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "between two levels"
            )]
            let level = (f64::from(a) + (f64::from(b) - f64::from(a)) * share).round() as u8;
            level
        };
        let ([r, g, b], [s, h, c]) = (self.rgb, other.rgb);
        Colour::plain(
            [mixed(r, s), mixed(g, h), mixed(b, c)],
            self.alpha + (other.alpha - self.alpha) * share,
            true,
        )
    }
}

impl Reader<'_, '_> {
    /// The colour `text` names: a theme colour as a file names one, with its modifiers, or a CSS
    /// colour; `None` for anything else.
    pub(super) fn colour(&self, text: &str, own: &Around) -> Option<Colour> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("currentcolor") {
            let current = own.get("color").filter(|c| !c.eq_ignore_ascii_case("currentcolor"));
            return match current {
                Some(colour) => self.colour(colour, own),
                None => Some(Colour::plain([0; 3], 1.0, false)),
            };
        }
        if let Some(words) = text.strip_prefix(OF_LOOK) {
            return self.look_colour(words);
        }
        let (name, modifiers) = text.split_once(' ').unwrap_or((text, ""));
        if let Some(name) = theme_name(name) {
            let theme = format!("{name} {modifiers}").trim().to_owned();
            let rgb = (self.theme)(&theme)?;
            return Some(Colour {
                theme: Some(theme),
                rgb,
                alpha: 1.0,
                stated: true,
            });
        }
        Color::from_str(text).ok().map(Colour::of)
    }

    /// The paint `property` (`fill`, `stroke`) of an element whose own box is `extent`, made as
    /// `ground`: `None` for none.
    fn paint(
        &mut self,
        property: &str,
        extent: &[f64; 4],
        ground: Option<&Ground>,
        own: &Around,
        label: &str,
    ) -> Option<Fill> {
        let text = own.get(property).map(str::to_owned);
        let fade = own.opacity * own.get(&format!("{property}-opacity")).and_then(share).unwrap_or(1.0);
        let Some(text) = text else {
            return (property == "fill").then(|| Fill::Solid(Colour::plain([0; 3], fade, false)));
        };
        let seen = |fill: Fill| match &fill {
            Fill::Solid(colour) if colour.alpha <= 0.0 => None,
            _ => Some(fill),
        };
        if matches!(text.as_str(), "none" | "transparent") {
            return None;
        }
        if let Some(colour) = self.colour(&text, own) {
            return seen(Fill::Solid(colour.faded(fade)));
        }
        let (server, instead) = text.split_once(')').map_or(("", ""), |(s, rest)| (s, rest.trim()));
        let named = FuncIRI::from_str(&format!("{server})"))
            .ok()
            .and_then(|iri| self.document.named(iri.0));
        if let Some(fill) = named.and_then(|at| self.gradient(at, extent, ground, own, label, fade)) {
            return seen(fill);
        }
        if let Some(colour) = self.colour(instead, own) {
            return seen(Fill::Solid(colour.faded(fade)));
        }
        if instead == "none" {
            return None;
        }
        self.note(
            label,
            "its paint cannot be read (a pattern, or no colour): it is grey",
            false,
        );
        Some(Fill::Solid(Colour::plain([0x80; 3], fade, true)))
    }

    /// The fill of an element made as `form`.
    pub(super) fn fill(&mut self, extent: &[f64; 4], form: &Form, own: &Around, label: &str) -> Option<Fill> {
        self.paint("fill", extent, Some(&Ground::of(form, None, 0.0)), own, label)
    }

    /// The one colour of `property`, a gradient's middle one.
    pub(super) fn flat(&mut self, property: &str, own: &Around, label: &str) -> Option<Colour> {
        match self.paint(property, &[0.0, 0.0, 1.0, 1.0], None, own, label)? {
            Fill::Solid(colour) => Some(colour),
            Fill::Gradient { stops, .. } => {
                self.note(label, "a gradient on text is one colour, its middle one", false);
                at_offset(&stops, 0.5)
            }
        }
    }

    /// The gradient `at`, then the one it is made after, and so on.
    fn after(&self, at: usize) -> impl Iterator<Item = &Node<'_>> {
        let next = |n: &&Node<'_>| self.document.node(self.document.named(n.href()?)?);
        std::iter::successors(self.document.node(at), next).take(8)
    }

    /// What says `property` of the gradient `at`, or of the ones it is made after.
    fn of_gradient(&self, at: usize, property: &str) -> Option<&str> {
        self.after(at).find_map(|node| node.get(property))
    }

    /// The stops of the gradient `at`, or of the first with any it is made after, each no
    /// further back than the one before.
    fn stops(&self, at: usize, own: &Around, fade: f64) -> Vec<(f64, Colour)> {
        let is_stop = |c: &usize| self.document.node(*c).filter(|n| n.tag() == "stop");
        let found = self.after(at).find(|n| n.children.iter().any(|c| is_stop(c).is_some()));
        let mut out: Vec<(f64, Colour)> = Vec::new();
        for stop in found.iter().flat_map(|n| n.children.iter()).filter_map(is_stop) {
            let before = out.last().map_or(0.0, |(o, _)| *o);
            let offset = stop.get("offset").and_then(share).unwrap_or(0.0).max(before);
            let colour = stop.get("stop-color").and_then(|c| self.colour(c, own));
            let colour = colour.unwrap_or_else(|| Colour::plain([0; 3], 1.0, true));
            let seen = stop.get("stop-opacity").and_then(share).unwrap_or(1.0);
            out.push((offset, colour.faded(seen * fade)));
        }
        out
    }

    /// The gradient `at` as a slide's, in the frame of `form`; `None` where it is none.
    fn gradient(
        &mut self,
        at: usize,
        extent: &[f64; 4],
        ground: Option<&Ground>,
        own: &Around,
        label: &str,
        fade: f64,
    ) -> Option<Fill> {
        let radial = match self.document.node(at)?.tag() {
            "linearGradient" => false,
            "radialGradient" => true,
            _ => return None,
        };
        let stops = self.stops(at, own, fade);
        let last = stops.last()?.1.clone();
        let Some(ground) = ground.filter(|_| stops.len() > 1) else {
            return Some(match stops.len() {
                1 => Fill::Solid(last),
                _ => Fill::Gradient {
                    stops,
                    way: Way::Circles,
                },
            });
        };
        if !matches!(self.of_gradient(at, "spreadMethod"), None | Some("pad")) {
            self.note(label, "a repeated gradient is drawn once", false);
        }
        let Some(shade) = self.shade(at, radial, extent, own) else {
            return Some(Fill::Solid(last));
        };
        let (w, h) = ground.size;
        let (from, to, way) = match shade {
            Shade::Linear(g, k) => {
                // a slide's gradient runs over the shape's box as seen along its direction
                let degrees = ground.direction(g.1.atan2(g.0).to_degrees());
                let (sin, cos) = degrees.to_radians().sin_cos();
                let half = (w * cos.abs() + h * sin.abs()) / 2.0 * g.0.hypot(g.1);
                let at_middle = g.0 * ground.middle.0 + g.1 * ground.middle.1 + k;
                (at_middle - half, at_middle + half, Way::Along(degrees))
            }
            Shade::Radial {
                middle,
                focus,
                radius,
                axes,
            } => {
                let (times, way) = self.rings((middle, focus), radius, axes, ground, label);
                (0.0, times, way)
            }
        };
        if to - from < 1e-9 {
            return Some(Fill::Solid(last));
        }
        let mut stops = between(&stops, from, to);
        // two stops alone PowerPoint mixes in linear light, SVG as it does three
        if let [first, last] = stops.as_slice() {
            if first.1.rgb != last.1.rgb {
                let last = last.clone();
                stops.push(last);
            }
        }
        Some(Fill::Gradient { stops, way })
    }

    /// How many times as large as an SVG's own circle a slide's outermost one is over `ground`,
    /// and how they lie: the circle around `middle`, `radius` wide -- an ellipse where the
    /// `axes` differ --, its colours around `focus`.
    fn rings(
        &mut self,
        (middle, focus): (Point, Point),
        radius: f64,
        axes: (Point, Point),
        ground: &Ground,
        label: &str,
    ) -> (f64, Way) {
        let (middle, focus, size) = (ground.place(middle), ground.place(focus), ground.size);
        let corner = size.0.hypot(size.1);
        let apart = |p: Point, q: Point| (p.0 - q.0).hypot(p.1 - q.1);
        let own = (size.0 / 2.0, size.1 / 2.0);
        let centred = apart(middle, own).max(apart(focus, own)) < 1e-3 * corner;
        let (u, v) = (turned(axes.0, -ground.degrees), turned(axes.1, -ground.degrees));
        let (long, wide) = (u.0.hypot(u.1), v.0.hypot(v.1));
        let area = (u.0 * v.1 - u.1 * v.0).abs();
        // (1.0045: one axis a tenth longer than the other)
        if long * long + wide * wide > 2.0 * 1.0045 * area {
            // as wide to as tall, where it lies along the frame
            let ratio = if u.1.abs() < 0.01 * long {
                long / wide
            } else {
                wide / long
            };
            let along = (long * wide - area).abs() < 0.01 * area && u.0.abs().min(u.1.abs()) < 0.01 * long;
            if centred && along && ground.oval && (ratio * size.1 / size.0 - 1.0).abs() < 0.01 {
                return ((size.0 * size.1).sqrt() / 2.0 / radius, Way::Outlines);
            }
            self.note(label, "its elliptical gradient is made of circles", false);
        }
        if centred {
            return (corner / 2.0 / radius, Way::Circles);
        }
        // (one near its edge lies outside the box in it: as near as it can be)
        let found = (0..=10).find_map(|tenths| {
            let share = 1.0 - f64::from(tenths) / 10.0;
            let point = |own: f64, middle: f64| middle + (own - middle) * share;
            let focus = (point(focus.0, middle.0), point(focus.1, middle.1));
            Some((tenths, focus, circles(middle, focus, radius, size)?))
        });
        let Some((tenths, point, (times, reach))) = found else {
            return (corner / 2.0 / radius, Way::Circles);
        };
        if tenths > 0 {
            self.note(label, "its gradient's focus is nearer its middle", false);
        }
        let point = (point.0 / size.0, point.1 / size.1);
        (times, Way::Around { point, reach })
    }

    /// Where the gradient `at` lies on the slide; `None` where it has no length.
    fn shade(&self, at: usize, radial: bool, [x, y, w, h]: &[f64; 4], own: &Around) -> Option<Shade> {
        let on_box = self.of_gradient(at, "gradientUnits") != Some("userSpaceOnUse");
        let (across, down) = if on_box { (1.0, 1.0) } else { own.view };
        let mut matrix = own.matrix;
        if on_box {
            // (a straight line has no box to be a share of: a square one, so that it runs along it)
            let square = |side: f64, other: f64| if side > 1e-6 * other { side } else { other };
            let (across, down) = (square(*w, *h), square(*h, *w));
            let corner = (x + (w - across) / 2.0, y + (h - down) / 2.0);
            matrix = matrix.after(&Affine::scaled((across, down), corner));
        }
        if let Some(own) = self.of_gradient(at, "gradientTransform").and_then(Affine::read) {
            matrix = matrix.after(&own);
        }
        let number = |name: &str, whole: f64, otherwise: f64| {
            self.of_gradient(at, name)
                .and_then(|v| own.length(v, whole))
                .unwrap_or(otherwise * whole)
        };
        if radial {
            let middle = (number("cx", across, 0.5), number("cy", down, 0.5));
            let focus = |name: &str, whole: f64, otherwise: f64| {
                let stated = self.of_gradient(at, name).and_then(|v| own.length(v, whole));
                stated.unwrap_or(otherwise)
            };
            let focus = (focus("fx", across, middle.0), focus("fy", down, middle.1));
            let still = matrix.at((0.0, 0.0));
            let axis = |p: Point| {
                let p = matrix.at(p);
                (p.0 - still.0, p.1 - still.1)
            };
            let whole = across.hypot(down) / std::f64::consts::SQRT_2;
            let radius = number("r", whole, 0.5) * matrix.scale();
            return (radius > 0.0).then_some(Shade::Radial {
                middle: matrix.at(middle),
                focus: matrix.at(focus),
                radius,
                axes: (axis((1.0, 0.0)), axis((0.0, 1.0))),
            });
        }
        let from = (number("x1", across, 0.0), number("y1", down, 0.0));
        let (dx, dy) = (number("x2", across, 1.0) - from.0, number("y2", down, 0.0) - from.1);
        let long = dx * dx + dy * dy;
        if long < 1e-18 {
            return None;
        }
        let g = (dx / long, dy / long);
        let (g, k) = matrix.carried(g, -(g.0 * from.0 + g.1 * from.1))?;
        Some(Shade::Linear(g, k))
    }

    /// The outline of an element made as `form`, its own box `extent`, `walk` what its dashes run
    /// along; and the arc that is all they leave of a circle or an ellipse. `None` for none.
    pub(super) fn stroke(
        &mut self,
        at: usize,
        (form, extent, walk): (&Form, &[f64; 4], Option<&Walk>),
        own: &Around,
        label: &str,
    ) -> (Option<Stroke>, Option<Form>) {
        let width = own.get("stroke-width").and_then(|w| own.along(w)).unwrap_or(1.0);
        if own.get("stroke").is_none_or(|s| s == "none") || width <= 0.0 {
            return (None, None);
        }
        let grown = if self.said(at, "vector-effect") == Some("non-scaling-stroke") {
            1.0
        } else {
            own.matrix.scale()
        };
        let wide = (width * grown).min(WIDEST);
        let cap = match own.get("stroke-linecap") {
            Some("round") => Some("rnd"),
            Some("square") => Some("sq"),
            _ => None,
        };
        let (mut dash, mut arc) = (None, None);
        if let Some((walk, dashes)) = walk.and_then(|walk| Some((walk, self.dashes(at, walk, width, own)?))) {
            match dashes.left(walk, cap.is_some()) {
                Left::All => {}
                Left::Nothing => {
                    self.note(label, "its dash is 0 long: its outline is not made", true);
                    return (None, None);
                }
                Left::One(from, to) if matches!(form, Form::Preset { name: "ellipse", .. }) => {
                    let part = walk.part(from, to, &own.matrix);
                    arc = arced(form, &part, own.matrix.mirrors()).map(|arc| (arc, part));
                }
                Left::One(..) | Left::Several => {
                    let (made, begun) = dashes.made((walk, &own.matrix, form), width, cap);
                    if !begun {
                        self.note(label, "its dashes begin with the line", false);
                    }
                    dash = Some(made);
                }
            }
        }
        let part = arc.as_ref().map(|(_, part)| part.as_slice());
        let ground = Ground::of(form, part, wide / 2.0);
        let Some(paint) = self.paint("stroke", extent, Some(&ground), own, label) else {
            return (None, None);
        };
        let open = match form {
            Form::Line(..) => true,
            Form::Path(path) => !path.closed(),
            Form::Preset { .. } => false,
        };
        let mut heads = [None, None];
        for (head, property) in heads.iter_mut().zip(["marker-start", "marker-end"]) {
            *head = own
                .get(property)
                .filter(|m| *m != "none" && open)
                .and_then(|m| self.head(m, width, own));
        }
        if own.get("marker-mid").is_some_and(|m| m != "none") {
            self.note(label, "marker-mid is not made", true);
        }
        if heads.iter().any(Option::is_some) && matches!(paint, Fill::Gradient { .. }) {
            self.note(label, "its gradient runs on past the arrowhead", false);
        }
        let stroke = Stroke {
            paint,
            width: wide,
            dash,
            cap,
            join: match own.get("stroke-linejoin") {
                Some("round") => "round",
                Some("bevel") => "bevel",
                _ => "miter",
            },
            heads,
        };
        (Some(stroke), arc.map(|(arc, _)| arc))
    }

    /// The dashes of an outline `width` wide along `walk`, in its own units; `None` for none.
    fn dashes(&self, at: usize, walk: &Walk, width: f64, own: &Around) -> Option<Dashes> {
        let array = own.get("stroke-dasharray")?.split([',', ' ']);
        let array: Vec<f64> = array.filter_map(|v| own.along(v)).collect();
        let offset = own.get("stroke-dashoffset").and_then(|v| own.along(v)).unwrap_or(0.0);
        let stated = self.said(at, "pathLength").and_then(|l| l.trim().parse().ok());
        Dashes::of((&array, offset), stated, walk, width)
    }

    /// The arrowhead a `marker` on a line `width` wide looks like most.
    fn head(&self, marker: &str, width: f64, own: &Around) -> Option<Head> {
        let marker = self
            .document
            .node(self.document.named(FuncIRI::from_str(marker).ok()?.0)?)?;
        let drawn = self.document.node(*marker.children.first()?)?;
        let kind = match drawn.tag() {
            "circle" | "ellipse" => "oval",
            "rect" => "diamond",
            _ if drawn.get("fill") == Some("none") => "arrow",
            _ => "triangle",
        };
        let number = |name: &str| marker.get(name)?.parse::<f64>().ok().filter(|v| v.is_finite());
        let unit = if marker.get("markerUnits") == Some("userSpaceOnUse") {
            1.0
        } else {
            width
        };
        let long = number("markerWidth").unwrap_or(3.0) * unit;
        let own_width = marker
            .get("viewBox")
            .and_then(|v| ViewBox::from_str(v).ok())
            .map(|v| v.x + v.w);
        let tip = own_width.unwrap_or(long / unit);
        let past = if matches!(kind, "oval" | "diamond") {
            tip / 2.0
        } else {
            tip
        } - number("refX").unwrap_or(0.0);
        Some(Head {
            kind,
            size: match long / width {
                times if times <= 2.5 => "sm",
                times if times <= 4.0 => "med",
                _ => "lg",
            },
            beyond: past * long / tip.max(1e-6) * own.matrix.scale(),
        })
    }

    /// The shadow the `filter` of `at` is, if it is one; anything else in it noted.
    pub(super) fn shadow(&mut self, at: usize, own: &Around, label: &str) -> Option<Shadow> {
        match self.effect(at, own, label)? {
            Effect::Shadow(shadow) => Some(shadow),
            Effect::Blur(_) => {
                self.note(label, UNBLURRED, true);
                None
            }
        }
    }

    /// The shadow or the blur the `filter` of `at` is; anything else in it noted.
    pub(super) fn effect(&mut self, at: usize, own: &Around, label: &str) -> Option<Effect> {
        let text = self.said(at, "filter").filter(|f| *f != "none")?.to_owned();
        let found = match FuncIRI::from_str(&text) {
            Ok(iri) => self.document.named(iri.0).and_then(|at| self.filter(at, own)),
            Err(_) => {
                let parts: Vec<FilterValue<'_>> = FilterValueListParser::from(text.as_str()).flatten().collect();
                let shadow = parts.iter().find_map(|f| match f {
                    FilterValue::DropShadow { color, dx, dy, std_dev } => Some(Effect::Shadow(Shadow {
                        colour: color.map_or_else(|| Colour::plain([0; 3], 1.0, true), Colour::of),
                        offset: (dx.number, dy.number),
                        deviation: std_dev.number,
                    })),
                    _ => None,
                });
                shadow.or(match parts.as_slice() {
                    [FilterValue::Blur(deviation)] => Some(Effect::Blur(deviation.number)),
                    _ => None,
                })
            }
        };
        let scale = own.matrix.scale();
        let within = |v: f64| {
            if v.is_finite() {
                (v * scale).clamp(-WIDEST, WIDEST)
            } else {
                0.0
            }
        };
        match found {
            Some(Effect::Blur(deviation)) => {
                let deviation = within(deviation);
                (deviation > 0.0).then_some(Effect::Blur(deviation))
            }
            Some(Effect::Shadow(mut shadow)) if shadow.colour.alpha > 0.0 => {
                shadow.offset = (within(shadow.offset.0), within(shadow.offset.1));
                shadow.deviation = within(shadow.deviation).max(0.0);
                shadow.colour.alpha *= own.opacity;
                Some(Effect::Shadow(shadow))
            }
            _ => {
                self.note(label, "a filter other than a drop shadow or a blur is not made", true);
                None
            }
        }
    }

    /// The drop shadow, or the blur alone, the `filter` element `at` makes.
    fn filter(&self, at: usize, own: &Around) -> Option<Effect> {
        let first = |text: &str| text.split([' ', ',']).next()?.trim_end_matches("px").parse().ok();
        let number = |part: &Node<'_>, name: &str, default: f64| part.get(name).and_then(first).unwrap_or(default);
        let mut shadow = Shadow {
            colour: Colour::plain([0; 3], 1.0, true),
            offset: (0.0, 0.0),
            deviation: 0.0,
        };
        let (mut blurred, mut moved) = (false, false);
        let mut parts = self.document.node(at)?.children.clone();
        if let [blur] = parts.as_slice() {
            let blur = self.document.node(*blur).filter(|n| n.tag() == "feGaussianBlur");
            if let Some(blur) = blur {
                let sides = blur.get("stdDeviation").unwrap_or_default().split([' ', ',']);
                let sides: Vec<f64> = sides.filter_map(first).take(2).collect();
                let across = sides.first().copied().unwrap_or(0.0);
                let mean = across.midpoint(sides.get(1).copied().unwrap_or(across));
                return Some(Effect::Blur(mean));
            }
        }
        while let Some(part) = parts.pop().and_then(|p| self.document.node(p)) {
            let whole = part.tag() == "feDropShadow";
            let default = if whole { 2.0 } else { 0.0 };
            if whole || part.tag() == "feOffset" {
                shadow.offset = (number(part, "dx", default), number(part, "dy", default));
                moved = true;
            }
            if whole || part.tag() == "feGaussianBlur" {
                shadow.deviation = number(part, "stdDeviation", default);
                blurred = true;
            }
            if whole || part.tag() == "feFlood" {
                let alpha = shadow.colour.alpha * part.get("flood-opacity").and_then(share).unwrap_or(1.0);
                let colour = part.get("flood-color").and_then(|c| self.colour(c, own));
                shadow.colour = Colour {
                    alpha,
                    ..colour.unwrap_or(shadow.colour)
                };
            }
            match part.tag() {
                "feComponentTransfer" => parts.extend(&part.children),
                "feFuncA" => shadow.colour.alpha *= number(part, "slope", 1.0),
                // (its last row, what is left of the shape's own opacity)
                "feColorMatrix" => {
                    let last = part.get("values").and_then(|v| v.split_whitespace().nth(18));
                    shadow.colour.alpha *= last.and_then(first).unwrap_or(1.0);
                }
                _ => {}
            }
        }
        shadow.colour.alpha = shadow.colour.alpha.clamp(0.0, 1.0);
        (blurred && moved).then_some(Effect::Shadow(shadow))
    }
}

/// The arc of the ellipse `form` that begins and ends at the first two places of `part`;
/// `back`: it runs the other way round.
fn arced(form: &Form, part: &[Point], back: bool) -> Option<Form> {
    let (
        Form::Preset {
            frame: [x, y, w, h],
            degrees,
            ..
        },
        [first, last, ..],
    ) = (form, part)
    else {
        return None;
    };
    let angle = |p: &Point| {
        let (x, y) = turned((p.0 - x - w / 2.0, p.1 - y - h / 2.0), -degrees);
        let hundredths = (y.atan2(x).to_degrees().rem_euclid(360.0) * 100.0).round();
        #[allow(clippy::cast_possible_truncation, reason = "within one turn")]
        let angle = (hundredths * 600.0) as i64;
        angle % 21_600_000
    };
    let ends = [angle(first), angle(last)];
    Some(Form::Preset {
        name: "arc",
        frame: [*x, *y, *w, *h],
        degrees: *degrees,
        corner: None,
        sweep: Some(if back { [ends[1], ends[0]] } else { ends }),
    })
}

/// The colour of `stops` at `offset`, beyond its ends the last one's.
fn at_offset(stops: &[(f64, Colour)], offset: f64) -> Option<Colour> {
    let after = stops.iter().position(|(o, _)| *o > offset);
    Some(match after {
        Some(0) => stops.first()?.1.clone(),
        None => stops.last()?.1.clone(),
        Some(n) => {
            let ((o, a), (p, b)) = (stops.get(n - 1)?, stops.get(n)?);
            a.towards(b, (offset - o) / (p - o))
        }
    })
}

/// `stops` seen from `from` to `to` of their own offsets: the ones between, and the colours at
/// both ends.
fn between(stops: &[(f64, Colour)], from: f64, to: f64) -> Vec<(f64, Colour)> {
    let inside = stops
        .iter()
        .map(|(o, c)| ((o - from) / (to - from), c.clone()))
        .filter(|(o, _)| *o > 1e-4 && *o < 1.0 - 1e-4);
    at_offset(stops, from)
        .map(|c| (0.0, c))
        .into_iter()
        .chain(inside)
        .chain(at_offset(stops, to).map(|c| (1.0, c)))
        .collect()
}
