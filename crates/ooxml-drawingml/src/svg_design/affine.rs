//! Owns: the affine maps an SVG's transforms and view boxes come to, and what one does to a
//! shape: whether it keeps right angles, how much it turns and how much it enlarges.

use crate::freeform::Point;
use std::str::FromStr;
use svgtypes::{Align, AspectRatio, ViewBox};

/// `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Affine(pub [f64; 6]);

/// A map that keeps right angles, as a frame is turned: how much it stretches along the shape's
/// own sides, and its turn in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Turned {
    pub across: f64,
    pub down: f64,
    pub degrees: f64,
}

impl Affine {
    /// The map a `transform` says (a style writes units where the attribute has none).
    pub(super) fn read(text: &str) -> Option<Affine> {
        let plain = text.replace("deg", "").replace("px", "");
        let t = svgtypes::Transform::from_str(&plain).ok()?;
        Some(Affine([t.a, t.b, t.c, t.d, t.e, t.f]))
    }

    pub(super) fn moved(x: f64, y: f64) -> Affine {
        Affine([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// The map of `(sx, sy)` times, then moved to `(x, y)`.
    pub(super) fn scaled((sx, sy): (f64, f64), (x, y): Point) -> Affine {
        Affine([sx, 0.0, 0.0, sy, x, y])
    }

    /// `inner` first, then this.
    pub(super) fn after(&self, inner: &Affine) -> Affine {
        let (Affine([a, b, c, d, e, f]), Affine([g, h, i, j, k, l])) = (self, inner);
        Affine([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }

    pub(super) fn at(&self, (x, y): Point) -> Point {
        let Affine([a, b, c, d, e, f]) = self;
        (a * x + c * y + e, b * x + d * y + f)
    }

    fn determinant(&self) -> f64 {
        let Affine([a, b, c, d, _, _]) = self;
        a * d - b * c
    }

    /// Whether it puts everything on a line or a point: SVG draws nothing of an element with such a
    /// transform.
    pub(super) fn flat(&self) -> bool {
        self.determinant() == 0.0
    }

    /// Whether it turns what goes clockwise the other way round.
    pub(super) fn mirrors(&self) -> bool {
        self.determinant() < 0.0
    }

    /// How many times as large a length is, taken over every direction.
    pub(super) fn scale(&self) -> f64 {
        self.determinant().abs().sqrt()
    }

    /// The gradient of `value(p) = g . p + k` carried to where this puts the points: `(g, k)`
    /// there. `None` for a map onto a line.
    pub(super) fn carried(&self, (gx, gy): Point, k: f64) -> Option<(Point, f64)> {
        let Affine([a, b, c, d, e, f]) = self;
        let size = self.determinant();
        if size.abs() < 1e-12 {
            return None;
        }
        let to = ((d * gx - b * gy) / size, (a * gy - c * gx) / size);
        Some((to, k - to.0 * e - to.1 * f))
    }

    /// How it turns a shape whose right angles it keeps, the turn within a quarter either way
    /// (a rectangle turned by half is the same one); `None` where it slants.
    pub(super) fn turned(&self) -> Option<Turned> {
        let Affine([a, b, c, d, _, _]) = self;
        let (across, down) = (a.hypot(*b), c.hypot(*d));
        if (a * c + b * d).abs() > 1e-4 * across * down || across * down <= 0.0 {
            return None;
        }
        let mut degrees = b.atan2(*a).to_degrees();
        if degrees > 90.0 + 0.005 {
            degrees -= 180.0;
        } else if degrees <= -90.0 + 0.005 {
            degrees += 180.0;
        }
        let quarter = (degrees - 90.0).abs() <= 0.005;
        let (across, down) = if quarter { (down, across) } else { (across, down) };
        let degrees = match degrees.abs() < 0.005 {
            true => 0.0,
            false if quarter => 90.0,
            false => degrees,
        };
        Some(Turned { across, down, degrees })
    }
}

/// The map of `view` into a box `(w, h)` at the corner, as the `preserveAspectRatio` `ratio` says.
pub(super) fn fitted(view: ViewBox, ratio: Option<&str>, (w, h): (f64, f64)) -> Affine {
    let ratio = ratio.and_then(|r| AspectRatio::from_str(r).ok()).unwrap_or_default();
    let (sx, sy) = (w / view.w, h / view.h);
    let (sx, sy) = match (ratio.align, ratio.slice) {
        (Align::None, _) => (sx, sy),
        (_, true) => (sx.max(sy), sx.max(sy)),
        (_, false) => (sx.min(sy), sx.min(sy)),
    };
    let left = match ratio.align {
        Align::None | Align::XMinYMin | Align::XMinYMid | Align::XMinYMax => 0.0,
        Align::XMidYMin | Align::XMidYMid | Align::XMidYMax => 0.5,
        Align::XMaxYMin | Align::XMaxYMid | Align::XMaxYMax => 1.0,
    };
    let top = match ratio.align {
        Align::None | Align::XMinYMin | Align::XMidYMin | Align::XMaxYMin => 0.0,
        Align::XMinYMid | Align::XMidYMid | Align::XMaxYMid => 0.5,
        Align::XMinYMax | Align::XMidYMax | Align::XMaxYMax => 1.0,
    };
    let corner = (
        (w - view.w * sx) * left - view.x * sx,
        (h - view.h * sy) * top - view.y * sy,
    );
    Affine::scaled((sx, sy), corner)
}
