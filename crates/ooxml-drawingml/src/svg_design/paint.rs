//! Owns: how an SVG element is painted, as a slide's shape can be: its fill (a colour, or its
//! gradient carried through every transform into the one direction and the stops a slide's
//! gradient has), its outline (a preset dash, its arrowheads from markers) and its shadow
//! (`feDropShadow`, the blur and offset that say the same, `drop-shadow()`).

use super::affine::Affine;
use super::style::Node;
use super::{theme_name, Around, Colour, Fill, Form, Head, Reader, Shadow, Stroke};
use crate::shape_props::PRESET_DASHES;
use std::str::FromStr;
use svgtypes::{Color, FilterValue, FilterValueListParser, FuncIRI, ViewBox};

/// The widest outline a slide's shape has, points; a shadow is moved and blurred no further.
const WIDEST: f64 = 1_584.0;

/// What a gradient is drawn from: `value = g . p + k` in the slide's points, or its circle.
enum Shade {
    Linear((f64, f64), f64),
    Radial { middle: (f64, f64), radius: f64 },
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
    /// `form`: `None` for none.
    fn paint(
        &mut self,
        property: &str,
        extent: &[f64; 4],
        form: Option<&Form>,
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
        if let Some(fill) = named.and_then(|at| self.gradient(at, extent, form, own, label, fade)) {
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
        self.paint("fill", extent, Some(form), own, label)
    }

    /// The one colour of `property`, a gradient's middle one.
    pub(super) fn flat(&mut self, property: &str, own: &Around, label: &str) -> Option<Colour> {
        match self.paint(property, &[0.0, 0.0, 1.0, 1.0], None, own, label)? {
            Fill::Solid(colour) => Some(colour),
            Fill::Gradient { stops, .. } => {
                self.note(
                    label,
                    "a gradient on text or an outline is one colour, its middle one",
                    false,
                );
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
        form: Option<&Form>,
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
        let Some(form) = form.filter(|_| stops.len() > 1) else {
            return Some(match stops.len() {
                1 => Fill::Solid(last),
                _ => Fill::Gradient { stops, degrees: None },
            });
        };
        if !matches!(self.of_gradient(at, "spreadMethod"), None | Some("pad")) {
            self.note(label, "a repeated gradient is drawn once", false);
        }
        let Some(shade) = self.shade(at, radial, extent, own) else {
            return Some(Fill::Solid(last));
        };
        let (middle, (w, h), turn) = match form {
            Form::Preset {
                frame: [x, y, w, h],
                degrees,
                ..
            } => ((x + w / 2.0, y + h / 2.0), (*w, *h), *degrees),
            Form::Path(path) => {
                let (x0, y0, x1, y1) = path.extent();
                ((x0.midpoint(x1), y0.midpoint(y1)), (x1 - x0, y1 - y0), 0.0)
            }
            Form::Line(..) => return Some(Fill::Solid(last)),
        };
        let (from, to, degrees) = match shade {
            Shade::Linear(g, k) => {
                // a slide's gradient runs over the shape's box as seen along its direction
                let degrees = (g.1.atan2(g.0).to_degrees() - turn).rem_euclid(360.0);
                let (sin, cos) = degrees.to_radians().sin_cos();
                let half = (w * cos.abs() + h * sin.abs()) / 2.0 * g.0.hypot(g.1);
                let at_middle = g.0 * middle.0 + g.1 * middle.1 + k;
                (at_middle - half, at_middle + half, Some(degrees))
            }
            Shade::Radial { middle: own, radius } => {
                // ... and its circles from the middle to the corners
                let corner = w.hypot(h) / 2.0;
                if (own.0 - middle.0).hypot(own.1 - middle.1) > 0.04 * corner {
                    self.note(label, "a radial gradient's middle is the shape's", false);
                }
                (0.0, corner / radius, None)
            }
        };
        if to - from < 1e-9 {
            return Some(Fill::Solid(last));
        }
        Some(Fill::Gradient {
            stops: between(&stops, from, to),
            degrees,
        })
    }

    /// Where the gradient `at` lies on the slide; `None` where it has no length.
    fn shade(&self, at: usize, radial: bool, [x, y, w, h]: &[f64; 4], own: &Around) -> Option<Shade> {
        let on_box = self.of_gradient(at, "gradientUnits") != Some("userSpaceOnUse");
        let (across, down) = if on_box { (1.0, 1.0) } else { own.view };
        let mut matrix = own.matrix;
        if on_box {
            matrix = matrix.after(&Affine::scaled((*w, *h), (*x, *y)));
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
            let middle = matrix.at((number("cx", across, 0.5), number("cy", down, 0.5)));
            let whole = across.hypot(down) / std::f64::consts::SQRT_2;
            let radius = number("r", whole, 0.5) * matrix.scale();
            return (radius > 0.0).then_some(Shade::Radial { middle, radius });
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

    /// The outline of an element made as `form`; `None` for none.
    pub(super) fn stroke(&mut self, at: usize, form: &Form, own: &Around, label: &str) -> Option<Stroke> {
        own.get("stroke").filter(|s| *s != "none")?;
        let width = own.get("stroke-width").and_then(|w| own.along(w)).unwrap_or(1.0);
        if width <= 0.0 {
            return None;
        }
        let colour = self.flat("stroke", own, label)?;
        let cap = match own.get("stroke-linecap") {
            Some("round") => Some("rnd"),
            Some("square") => Some("sq"),
            _ => None,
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
        let grown = if self.said(at, "vector-effect") == Some("non-scaling-stroke") {
            1.0
        } else {
            own.matrix.scale()
        };
        let array: Vec<f64> = own
            .get("stroke-dasharray")
            .map(|d| d.split([',', ' ']).filter_map(|v| own.along(v)).collect())
            .unwrap_or_default();
        let dash = if array.iter().sum::<f64>() > 0.0 {
            let times: Vec<f64> = array.iter().map(|v| v / width).collect();
            Some(self.dash(&times, cap.is_some(), label))
        } else {
            None
        };
        Some(Stroke {
            colour,
            width: (width * grown).min(WIDEST),
            dash,
            cap,
            join: match own.get("stroke-linejoin") {
                Some("round") => "round",
                Some("bevel") => "bevel",
                _ => "miter",
            },
            heads,
        })
    }

    /// The preset dash nearest `array`, lines and gaps times the width; `capped`: its lines are
    /// longer by a width, as a preset's are not.
    fn dash(&mut self, array: &[f64], capped: bool, label: &str) -> &'static str {
        let extra = if capped { 1.0 } else { 0.0 };
        let grown = |(n, v): (usize, &f64)| if n % 2 == 0 { v + extra } else { (v - extra).max(0.2) };
        let own: Vec<f64> = array.iter().cycle().enumerate().map(grown).take(12).collect();
        let far = |preset: &[f64]| -> f64 {
            own.iter()
                .zip(preset.iter().cycle())
                .map(|(a, b)| (a.max(0.2) / b).ln().abs())
                .fold(0.0, f64::max)
        };
        let nearest = PRESET_DASHES
            .iter()
            .map(|(name, preset)| (*name, far(preset)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let (name, off) = nearest.unwrap_or(("dash", 0.0));
        if off > 0.7 {
            self.note(label, "its dashes are PowerPoint's nearest", false);
        }
        name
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
        let number = |name: &str| marker.get(name).and_then(|v| v.parse::<f64>().ok());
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
        let text = self.said(at, "filter").filter(|f| *f != "none")?.to_owned();
        let found = match FuncIRI::from_str(&text) {
            Ok(iri) => self.document.named(iri.0).and_then(|at| self.filter(at, own)),
            Err(_) => FilterValueListParser::from(text.as_str())
                .flatten()
                .find_map(|f| match f {
                    FilterValue::DropShadow { color, dx, dy, std_dev } => Some(Shadow {
                        colour: color.map_or_else(|| Colour::plain([0; 3], 1.0, true), Colour::of),
                        offset: (dx.number, dy.number),
                        deviation: std_dev.number,
                    }),
                    _ => None,
                }),
        };
        let Some(mut shadow) = found.filter(|s| s.colour.alpha > 0.0) else {
            self.note(label, "a filter other than a drop shadow is not made", true);
            return None;
        };
        let scale = own.matrix.scale();
        let within = |v: f64| {
            if v.is_finite() {
                (v * scale).clamp(-WIDEST, WIDEST)
            } else {
                0.0
            }
        };
        shadow.offset = (within(shadow.offset.0), within(shadow.offset.1));
        shadow.deviation = within(shadow.deviation).max(0.0);
        shadow.colour.alpha *= own.opacity;
        Some(shadow)
    }

    /// The drop shadow the `filter` element `at` makes.
    fn filter(&self, at: usize, own: &Around) -> Option<Shadow> {
        let first = |text: &str| text.split([' ', ',']).next()?.trim_end_matches("px").parse().ok();
        let number = |part: &Node<'_>, name: &str, default: f64| part.get(name).and_then(first).unwrap_or(default);
        let mut shadow = Shadow {
            colour: Colour::plain([0; 3], 1.0, true),
            offset: (0.0, 0.0),
            deviation: 0.0,
        };
        let (mut blurred, mut moved) = (false, false);
        let mut parts = self.document.node(at)?.children.clone();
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
        (blurred && moved).then_some(shadow)
    }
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
