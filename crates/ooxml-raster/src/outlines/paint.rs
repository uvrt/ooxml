//! Owns: a laid-out span's fill and stroke written as SVG attributes, as usvg resolved them
//! (inherited, `currentColor` and opacity folded in), and a gradient they name written as a
//! definition in the text's own user space (usvg has already restated an `objectBoundingBox`
//! gradient over the text's box) under an id made of it (`gradient-t` and its digest), so
//! two pages' gradients of one id stay two.
//!
//! Must not: write a pattern (refused: the text is kept as text), or change the paint.

use super::glyphs::num;
use usvg::tiny_skia_path::Transform;
use usvg::{Fill, LineCap, LineJoin, Paint, SpreadMethod, Stop, Stroke};

/// A pattern paint server: the text is kept as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PatternPaint;

/// The gradient definitions written for a drawing, by id, in the order first written.
#[derive(Debug, Default)]
pub(crate) struct Paints {
    pub definitions: Vec<(String, String)>,
}

/// `ts` as an SVG `matrix(...)`.
pub(crate) fn matrix(ts: Transform) -> String {
    format!(
        "matrix({} {} {} {} {} {})",
        num(ts.sx),
        num(ts.ky),
        num(ts.kx),
        num(ts.sy),
        num(ts.tx),
        num(ts.ty)
    )
}

fn stops(out: &mut String, stops: &[Stop]) {
    for stop in stops {
        let c = stop.color();
        out.push_str(&format!(
            "<stop offset=\"{}\" stop-color=\"#{:02x}{:02x}{:02x}\"",
            num(stop.offset().get()),
            c.red,
            c.green,
            c.blue
        ));
        if stop.opacity().get() < 1.0 {
            out.push_str(&format!(" stop-opacity=\"{}\"", num(stop.opacity().get())));
        }
        out.push_str("/>");
    }
}

fn spread(method: SpreadMethod) -> &'static str {
    match method {
        SpreadMethod::Pad => "",
        SpreadMethod::Reflect => " spreadMethod=\"reflect\"",
        SpreadMethod::Repeat => " spreadMethod=\"repeat\"",
    }
}

impl Paints {
    /// A gradient's definition, written once, and its id.
    fn gradient(&mut self, tag: &str, geometry: &str, ts: Transform, method: SpreadMethod, all: &[Stop]) -> String {
        let mut body = geometry.to_owned();
        if !ts.is_identity() {
            body.push_str(&format!(" gradientTransform=\"{}\"", matrix(ts)));
        }
        body.push_str(spread(method));
        body.push('>');
        stops(&mut body, all);
        let digest = ooxml_base::sha1::digest(format!("{tag}{body}").as_bytes());
        let hash: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
        let id = format!("gradient-t{hash}");
        if !self.definitions.iter().any(|(known, _)| *known == id) {
            let element = format!("<{tag} id=\"{id}\" gradientUnits=\"userSpaceOnUse\"{body}</{tag}>");
            self.definitions.push((id.clone(), element));
        }
        id
    }

    /// A paint as an attribute value.
    ///
    /// # Errors
    /// A pattern.
    fn value(&mut self, paint: &Paint) -> Result<String, PatternPaint> {
        Ok(match paint {
            Paint::Color(c) => format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue),
            Paint::LinearGradient(g) => {
                let geometry = format!(
                    " x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                    num(g.x1()),
                    num(g.y1()),
                    num(g.x2()),
                    num(g.y2())
                );
                let id = self.gradient("linearGradient", &geometry, g.transform(), g.spread_method(), g.stops());
                format!("url(#{id})")
            }
            Paint::RadialGradient(g) => {
                let geometry = format!(
                    " cx=\"{}\" cy=\"{}\" r=\"{}\" fx=\"{}\" fy=\"{}\" fr=\"{}\"",
                    num(g.cx()),
                    num(g.cy()),
                    num(g.r().get()),
                    num(g.fx()),
                    num(g.fy()),
                    num(g.fr().get())
                );
                let id = self.gradient("radialGradient", &geometry, g.transform(), g.spread_method(), g.stops());
                format!("url(#{id})")
            }
            Paint::Pattern(_) => return Err(PatternPaint),
        })
    }

    /// The attributes of `fill` (`fill="none"` for none).
    ///
    /// # Errors
    /// A pattern.
    pub(crate) fn fill(&mut self, fill: Option<&Fill>) -> Result<String, PatternPaint> {
        let Some(fill) = fill else {
            return Ok(" fill=\"none\"".to_owned());
        };
        let mut out = format!(" fill=\"{}\"", self.value(fill.paint())?);
        if fill.opacity().get() < 1.0 {
            out.push_str(&format!(" fill-opacity=\"{}\"", num(fill.opacity().get())));
        }
        Ok(out)
    }

    /// The attributes of `stroke` (nothing for none: the text's group says `stroke="none"`).
    ///
    /// # Errors
    /// A pattern.
    pub(crate) fn stroke(&mut self, stroke: Option<&Stroke>) -> Result<String, PatternPaint> {
        let Some(stroke) = stroke else {
            return Ok(String::new());
        };
        let mut out = format!(
            " stroke=\"{}\" stroke-width=\"{}\"",
            self.value(stroke.paint())?,
            num(stroke.width().get())
        );
        if stroke.opacity().get() < 1.0 {
            out.push_str(&format!(" stroke-opacity=\"{}\"", num(stroke.opacity().get())));
        }
        out.push_str(match stroke.linecap() {
            LineCap::Butt => "",
            LineCap::Round => " stroke-linecap=\"round\"",
            LineCap::Square => " stroke-linecap=\"square\"",
        });
        out.push_str(match stroke.linejoin() {
            LineJoin::Miter => "",
            LineJoin::MiterClip => " stroke-linejoin=\"miter-clip\"",
            LineJoin::Round => " stroke-linejoin=\"round\"",
            LineJoin::Bevel => " stroke-linejoin=\"bevel\"",
        });
        out.push_str(&format!(" stroke-miterlimit=\"{}\"", num(stroke.miterlimit().get())));
        match stroke.dasharray() {
            Some(dashes) => {
                let list: Vec<String> = dashes.iter().map(|d| num(*d)).collect();
                out.push_str(&format!(" stroke-dasharray=\"{}\"", list.join(" ")));
                if stroke.dashoffset() != 0.0 {
                    out.push_str(&format!(" stroke-dashoffset=\"{}\"", num(stroke.dashoffset())));
                }
            }
            None => out.push_str(" stroke-dasharray=\"none\""),
        }
        Ok(out)
    }
}
