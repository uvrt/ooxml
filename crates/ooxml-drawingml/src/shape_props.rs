//! Owns: a shape's properties (`spPr`) written as pptx-agent 0.1 writes them (its
//! `authoring` and `fill` modules; one home for every format's shapes): the transform
//! ([`xfrm`]; its size changed: [`set_extent`]), the preset geometry with its adjustments ([`preset_geometry`], every value in
//! the preset's order once any is set: [`adjustment_values`]), the fill ([`set_fill`]) and the
//! outline ([`set_outline`]), each put where the schema wants it in the properties element.
//! Each DrawingML element is named like `a`, a name in DrawingML's namespace with the prefix
//! the document gives it (the caller's).
//!
//! Must not: know the shape that holds the properties (a slide's `p:sp`, a Word `wps:wsp`:
//! the caller's), read a colour specification (the caller parses it), or resolve what a
//! shape inherits from its style.

use crate::presets::{self, preset};
use crate::text_format::replace_choice;
use ooxml_base::pyfmt::repr_str;
use ooxml_colour::spec::ColourSpec;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::Name;

/// The members of a shape's fill choice (`EG_FillProperties`).
const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
/// The members of an outline's fill choice.
const LINE_FILLS: [&str; 4] = ["noFill", "solidFill", "gradFill", "pattFill"];
/// The members of an outline's dash choice.
const DASHES: [&str; 2] = ["prstDash", "custDash"];

/// A shape's place and size, EMU, with its rotation (60,000ths of a degree) and flips.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Transform {
    /// Left.
    pub x: i64,
    /// Top.
    pub y: i64,
    /// Width.
    pub cx: i64,
    /// Height.
    pub cy: i64,
    /// Clockwise rotation, 60,000ths of a degree (0: none written).
    pub rot: i64,
    /// Flipped left to right.
    pub flip_h: bool,
    /// Flipped top to bottom.
    pub flip_v: bool,
}

/// `tag` (`a:xfrm`, or a frame's `p:xfrm`: named like `like`) for `transform` (0.1's
/// `_xfrm`): `rot`, `flipH` and `flipV` only where they say something, then `a:off` and
/// `a:ext`.
#[must_use]
pub fn xfrm(like: &Name, a: &Name, tag: &str, transform: &Transform) -> Owned {
    let mut out = Owned::like(like, tag);
    if transform.rot != 0 {
        out.set_attr("rot", &transform.rot.to_string());
    }
    if transform.flip_h {
        out.set_attr("flipH", "1");
    }
    if transform.flip_v {
        out.set_attr("flipV", "1");
    }
    out.with(
        Owned::like(a, "off")
            .with_attr("x", &transform.x.to_string())
            .with_attr("y", &transform.y.to_string()),
    )
    .with(
        Owned::like(a, "ext")
            .with_attr("cx", &transform.cx.to_string())
            .with_attr("cy", &transform.cy.to_string()),
    )
}

/// `properties` (a shape's `spPr`) with its extent's `cx` and `cy` where given (0.1's
/// `_set_extent`): a transform it has none of is made, its extent and offset from
/// `inherited` (what the shape is drawn with: a placeholder's, along its chain) where not
/// given.
pub fn set_extent(properties: &mut Owned, a: &Name, cx: Option<i64>, cy: Option<i64>, inherited: &Transform) {
    let transform = properties.sub(a, "xfrm", Some(schema::SHAPE_PROPERTIES));
    let extent = transform.sub(a, "ext", Some(schema::XFRM));
    for (name, given, from) in [("cx", cx, inherited.cx), ("cy", cy, inherited.cy)] {
        if let Some(value) = given {
            extent.set_attr(name, &value.to_string());
        } else if extent.attr(name).is_none() {
            extent.set_attr(name, &from.to_string());
        }
    }
    if transform.place("off").is_none() {
        let offset = transform.sub(a, "off", Some(schema::XFRM));
        offset.set_attr("x", &inherited.x.to_string());
        offset.set_attr("y", &inherited.y.to_string());
    }
}

/// `a:prstGeom` of `preset` with its `a:avLst` holding `adjustments` (0.1's `_geometry`).
#[must_use]
pub fn preset_geometry(a: &Name, preset: &str, adjustments: &[(String, i64)]) -> Owned {
    let mut list = Owned::like(a, "avLst");
    for (name, value) in adjustments {
        list.push(
            Owned::like(a, "gd")
                .with_attr("name", name)
                .with_attr("fmla", &format!("val {value}")),
        );
    }
    Owned::like(a, "prstGeom").with_attr("prst", preset).with(list)
}

/// An adjustment the preset does not have.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct UnknownAdjustment(pub String);

/// The `a:avLst` to write for `given` on `preset` (0.1's `_adjustment_values`, as PowerPoint
/// writes it, measured): nothing where nothing is given, else every adjustment of the preset
/// in its order, its default where it is not given.
///
/// # Errors
/// A name the preset does not have, in 0.1's words (`roundRect has no adjustment ['adj9'];
/// it has ['adj']`).
pub fn adjustment_values(name: &str, given: &[(String, i64)]) -> Result<Vec<(String, i64)>, UnknownAdjustment> {
    let defaults: &[(String, f64)] = preset(name).map_or(&[], |p| p.adjustments.as_slice());
    let mut unknown: Vec<&str> = given
        .iter()
        .map(|(n, _)| n.as_str())
        .filter(|n| !defaults.iter().any(|(d, _)| d == n))
        .collect();
    unknown.sort_unstable();
    unknown.dedup();
    if !unknown.is_empty() {
        return Err(UnknownAdjustment(format!(
            "{name} has no adjustment {}; it has {}",
            py_list(unknown.iter().copied()),
            py_list(defaults.iter().map(|(n, _)| n.as_str()))
        )));
    }
    if given.is_empty() {
        return Ok(Vec::new());
    }
    Ok(defaults
        .iter()
        .map(|(n, default)| {
            // the last value given for a name wins, as a Python mapping's
            let value = given
                .iter()
                .rev()
                .find(|(g, _)| g == n)
                .map_or(*default as i64, |(_, v)| *v);
            (n.clone(), value)
        })
        .collect())
}

/// Whether `name` is a preset geometry (`ST_ShapeType`).
#[must_use]
pub fn is_preset(name: &str) -> bool {
    preset(name).is_some()
}

/// Every preset geometry's name, sorted (what a refusal lists).
#[must_use]
pub fn preset_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = presets::presets().iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// A fill as a shape is given one.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// No explicit fill: inherited (from the shape's style, its placeholder).
    Inherit,
    /// No fill (`a:noFill`).
    None,
    /// One colour (`a:solidFill`).
    Solid(ColourSpec),
}

/// `properties` (a shape's `spPr`) with `fill` in place of whichever fill it had (0.1's
/// `write_fill`).
pub fn set_fill(properties: &mut Owned, a: &Name, fill: &Fill) {
    let new = match fill {
        Fill::Inherit => None,
        Fill::None => Some(Owned::like(a, "noFill")),
        Fill::Solid(colour) => Some(solid_fill(a, colour)),
    };
    replace_choice(properties, &FILLS, new, schema::SHAPE_PROPERTIES);
}

/// An outline's colour as a shape is given one.
#[derive(Debug, Clone, PartialEq)]
pub enum OutlineColour {
    /// No line (`a:noFill`).
    Hidden,
    /// One colour (`a:solidFill`).
    Solid(ColourSpec),
}

/// An outline's changes: each `None` leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    /// Its colour, or hidden.
    pub colour: Option<OutlineColour>,
    /// Its width, EMU.
    pub width: Option<i64>,
    /// Its preset dash (`a:prstDash`).
    pub dash: Option<String>,
    /// The arrowhead where it starts (`a:headEnd@type`).
    pub head: Option<String>,
    /// The arrowhead where it ends (`a:tailEnd@type`).
    pub tail: Option<String>,
}

/// `properties` (a shape's `spPr`) with its `a:ln` changed by `outline`, made where it has
/// none (0.1's `LineFormat` setters, in `apply_line`'s order: colour, width, dash, then the
/// arrowheads).
pub fn set_outline(properties: &mut Owned, a: &Name, outline: &Outline) {
    let line = properties.sub(a, "ln", Some(schema::SHAPE_PROPERTIES));
    match &outline.colour {
        Some(OutlineColour::Hidden) => {
            replace_choice(line, &LINE_FILLS, Some(Owned::like(a, "noFill")), schema::LINE);
        }
        Some(OutlineColour::Solid(colour)) => {
            replace_choice(line, &LINE_FILLS, Some(solid_fill(a, colour)), schema::LINE);
        }
        None => {}
    }
    if let Some(width) = outline.width {
        line.set_attr("w", &width.to_string());
    }
    if let Some(dash) = &outline.dash {
        replace_choice(
            line,
            &DASHES,
            Some(Owned::like(a, "prstDash").with_attr("val", dash)),
            schema::LINE,
        );
    }
    for (tag, kind) in [("headEnd", &outline.head), ("tailEnd", &outline.tail)] {
        if let Some(kind) = kind {
            replace_choice(
                line,
                &[tag],
                Some(Owned::like(a, tag).with_attr("type", kind)),
                schema::LINE,
            );
        }
    }
}

/// `a:solidFill` of `colour`.
fn solid_fill(a: &Name, colour: &ColourSpec) -> Owned {
    Owned::like(a, "solidFill").with(crate::text_format::colour_element(a, colour))
}

/// Python's repr of a list of names.
fn py_list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    format!("[{}]", names.map(repr_str).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tests;
