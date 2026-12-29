//! Owns: a shape's properties (`spPr`) written as pptx-agent 0.1 writes them (its
//! `authoring` and `fill` modules; one home for every format's shapes): the transform
//! ([`xfrm`]; changed: `crate::transform`), the preset geometry with its adjustments
//! ([`preset_geometry`], every value in the preset's order once any is set:
//! [`adjustment_values`]; changed: [`set_preset`], [`set_adjustments`]), the fill
//! ([`set_fill`]: none, a colour or a gradient; [`put_fill`]: one another shape states, read
//! by [`fill_of`]) and the outline ([`set_outline`]), each put
//! where the schema wants it in the properties element.
//! Each DrawingML element is named like `a`, a name in DrawingML's namespace with the prefix
//! the document gives it (the caller's).
//!
//! Must not: know the shape that holds the properties (a slide's `p:sp`, a Word `wps:wsp`:
//! the caller's), read a colour specification (the caller parses it), or resolve what a
//! shape inherits from its style.

use crate::presets::{self, preset};
use crate::text_format::{colour_element, replace_choice};
use ooxml_base::pyfmt::{list, repr_str};
use ooxml_colour::spec::ColourSpec;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Name};
use std::sync::Arc;

/// The members of a shape's fill choice (`EG_FillProperties`).
const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
/// The members of an outline's fill choice.
const LINE_FILLS: [&str; 4] = ["noFill", "solidFill", "gradFill", "pattFill"];
/// The preset dashes: each line and gap in turn, times the outline's width.
pub const PRESET_DASHES: [(&str, &[f64]); 10] = [
    ("dash", &[4.0, 3.0]),
    ("dot", &[1.0, 3.0]),
    ("dashDot", &[4.0, 3.0, 1.0, 3.0]),
    ("lgDash", &[8.0, 3.0]),
    ("lgDashDot", &[8.0, 3.0, 1.0, 3.0]),
    ("lgDashDotDot", &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
    ("sysDash", &[3.0, 1.0]),
    ("sysDot", &[1.0, 1.0]),
    ("sysDashDot", &[3.0, 1.0, 1.0, 1.0]),
    ("sysDashDotDot", &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
];
/// The members of an outline's dash choice.
const DASHES: [&str; 2] = ["prstDash", "custDash"];
/// The members of an outline's join choice.
const JOINS: [&str; 3] = ["round", "bevel", "miter"];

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
            list(unknown.iter().map(|n| repr_str(n))),
            list(defaults.iter().map(|(n, _)| repr_str(n)))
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
    /// A gradient (`a:gradFill`), linear or from the middle outwards.
    Gradient(Gradient),
}

/// The rings of a gradient from the middle outwards (`a:path@path`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rings {
    /// Circles.
    Circle,
    /// Rectangles.
    Rect,
    /// The shape's own outline.
    Shape,
    /// Circles around any point, out to a box of any size.
    Around {
        /// The point, 100,000ths of the shape's box from its left and its top.
        point: (i64, i64),
        /// The box the outermost circle goes round, as insets (left, top, right, bottom) of the
        /// shape's in 100,000ths (`a:tileRect`): negative ones lie outside it.
        reach: [i64; 4],
    },
}

impl Rings {
    /// The name in the file.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Rings::Circle | Rings::Around { .. } => "circle",
            Rings::Rect => "rect",
            Rings::Shape => "shape",
        }
    }
}

/// A gradient as 0.1 writes one (`gradient_fill`): its stops, each a position in
/// thousandths of a percent and a colour, and its angle in 60,000ths of a degree; or, new,
/// its rings around the middle, position 0 the middle.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Each stop: its position (0-100,000) and colour.
    pub stops: Vec<(i64, ColourSpec)>,
    /// Its angle (`a:lin@ang`), within one turn, where it is linear.
    pub angle: i64,
    /// Its rings, where it goes from the middle outwards (`a:path`).
    pub rings: Option<Rings>,
}

/// `properties` (a shape's `spPr`) with `fill` in place of whichever fill it had (0.1's
/// `write_fill`).
pub fn set_fill(properties: &mut Owned, a: &Name, fill: &Fill) {
    set_fill_in(properties, a, fill, schema::SHAPE_PROPERTIES);
}

/// `container` (whose children come in `order`: a shape's `spPr`, a table cell's `a:tcPr`)
/// with `fill` in place of whichever fill it had (0.1's `write_fill`).
pub fn set_fill_in(container: &mut Owned, a: &Name, fill: &Fill, order: ooxml_schema::orders::Steps) {
    let new = match fill {
        Fill::Inherit => None,
        Fill::None => Some(Owned::like(a, "noFill")),
        Fill::Solid(colour) => Some(solid_fill(a, colour)),
        Fill::Gradient(gradient) => Some(gradient_fill(a, gradient)),
    };
    replace_choice(container, &FILLS, new, order);
}

/// The fill `properties` (a shape's `spPr`, a group's `grpSpPr`) states, whichever it is.
#[must_use]
pub fn fill_of(properties: &Element) -> Option<&Arc<Element>> {
    properties
        .child_elements()
        .find(|c| FILLS.contains(&ooxml_xml::view::local(c)))
}

/// `properties` with `fill` (an element of the fill choice, as another shape states it) in
/// place of whichever fill it had (0.1's `write_fill` of an element it copied).
pub fn put_fill(properties: &mut Owned, fill: Owned) {
    replace_choice(properties, &FILLS, Some(fill), schema::SHAPE_PROPERTIES);
}

/// An outline's colour as a shape is given one.
#[derive(Debug, Clone, PartialEq)]
pub enum OutlineColour {
    /// No line (`a:noFill`).
    Hidden,
    /// One colour (`a:solidFill`).
    Solid(ColourSpec),
    /// A gradient (`a:gradFill`).
    Gradient(Gradient),
}

/// A dash.
#[derive(Debug, Clone, PartialEq)]
pub enum Dash {
    /// A preset (`a:prstDash`).
    Preset(String),
    /// Lines, each with the gap after it, times the width (`a:custDash`).
    Lengths(Vec<(f64, f64)>),
}

impl Dash {
    fn element(&self, a: &Name) -> Owned {
        let lengths = match self {
            Dash::Preset(name) => return Owned::like(a, "prstDash").with_attr("val", name),
            Dash::Lengths(lengths) => lengths,
        };
        let share = |times: f64| format!("{:.0}", times.max(0.0) * 100_000.0);
        lengths.iter().fold(Owned::like(a, "custDash"), |dash, (line, gap)| {
            dash.with(
                Owned::like(a, "ds")
                    .with_attr("d", &share(*line))
                    .with_attr("sp", &share(*gap)),
            )
        })
    }
}

/// An outline's changes: each `None` leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    /// Its colour, or hidden.
    pub colour: Option<OutlineColour>,
    /// Its width, EMU.
    pub width: Option<i64>,
    /// Its dash.
    pub dash: Option<Dash>,
    /// How its ends are cut (`a:ln@cap`): `rnd`, `sq` or `flat`.
    pub cap: Option<&'static str>,
    /// How its corners are joined (`a:round`, `a:bevel` or `a:miter`).
    pub join: Option<&'static str>,
    /// The arrowhead where it starts (`a:headEnd@type`).
    pub head: Option<String>,
    /// The arrowhead where it ends (`a:tailEnd@type`).
    pub tail: Option<String>,
    /// The size of each arrowhead given (`@w` and `@len`): `sm`, `med` or `lg`.
    pub sizes: [Option<&'static str>; 2],
}

/// `properties` (a shape's `spPr`) with its `a:ln` changed by `outline`, made where it has
/// none (0.1's `LineFormat` setters, in `apply_line`'s order: colour, width, dash, then the
/// arrowheads).
pub fn set_outline(properties: &mut Owned, a: &Name, outline: &Outline) {
    set_line(properties, a, "ln", schema::SHAPE_PROPERTIES, outline);
}

/// The fill `line` (an `a:ln`, a table cell's border) states, whichever it is.
#[must_use]
pub fn line_fill(line: &Element) -> Option<&Arc<Element>> {
    line.child_elements()
        .find(|c| LINE_FILLS.contains(&ooxml_xml::view::local(c)))
}

/// `line` with `fill` (an element of the fill choice, as another line states it) in place of
/// whichever fill it had.
pub fn put_line_fill(line: &mut Owned, fill: Owned) {
    replace_choice(line, &LINE_FILLS, Some(fill), schema::LINE);
}

/// `container` (whose children come in `order`) with its line `tag` changed by `outline`,
/// made where it has none: a shape's `a:ln` ([`set_outline`]), a table cell's border
/// (`a:lnL`, `a:lnR`, `a:lnT`, `a:lnB` of its `a:tcPr`).
pub fn set_line(container: &mut Owned, a: &Name, tag: &str, order: ooxml_schema::orders::Steps, outline: &Outline) {
    let line = container.sub(a, tag, Some(order));
    match &outline.colour {
        Some(OutlineColour::Hidden) => {
            replace_choice(line, &LINE_FILLS, Some(Owned::like(a, "noFill")), schema::LINE);
        }
        Some(OutlineColour::Solid(colour)) => {
            replace_choice(line, &LINE_FILLS, Some(solid_fill(a, colour)), schema::LINE);
        }
        Some(OutlineColour::Gradient(gradient)) => {
            replace_choice(line, &LINE_FILLS, Some(gradient_fill(a, gradient)), schema::LINE);
        }
        None => {}
    }
    if let Some(width) = outline.width {
        line.set_attr("w", &width.to_string());
    }
    if let Some(dash) = &outline.dash {
        replace_choice(line, &DASHES, Some(dash.element(a)), schema::LINE);
    }
    if let Some(cap) = outline.cap {
        line.set_attr("cap", cap);
    }
    if let Some(join) = outline.join {
        let mut element = Owned::like(a, join);
        if join == "miter" {
            element.set_attr("lim", "800000");
        }
        replace_choice(line, &JOINS, Some(element), schema::LINE);
    }
    for (tag, kind, size) in [
        ("headEnd", &outline.head, outline.sizes[0]),
        ("tailEnd", &outline.tail, outline.sizes[1]),
    ] {
        if let Some(kind) = kind {
            let mut end = Owned::like(a, tag).with_attr("type", kind);
            for name in ["w", "len"] {
                if let Some(size) = size {
                    end.set_attr(name, size);
                }
            }
            replace_choice(line, &[tag], Some(end), schema::LINE);
        }
    }
}

/// `a:gradFill` of `gradient` (0.1's `gradient_fill`: turned with the shape; linear, not
/// scaled, or from the middle outwards).
fn gradient_fill(a: &Name, gradient: &Gradient) -> Owned {
    let mut stops = Owned::like(a, "gsLst");
    for (position, colour) in &gradient.stops {
        stops.push(
            Owned::like(a, "gs")
                .with_attr("pos", &position.to_string())
                .with(colour_element(a, colour)),
        );
    }
    let shade = match gradient.rings {
        None => Owned::like(a, "lin")
            .with_attr("ang", &gradient.angle.to_string())
            .with_attr("scaled", "0"),
        Some(rings) => {
            let (x, y) = match rings {
                Rings::Around { point, .. } => point,
                _ => (50_000, 50_000),
            };
            let point = insets(a, "fillToRect", [x, y, 100_000 - x, 100_000 - y]);
            Owned::like(a, "path").with_attr("path", rings.name()).with(point)
        }
    };
    let fill = Owned::like(a, "gradFill")
        .with_attr("rotWithShape", "1")
        .with(stops)
        .with(shade);
    match gradient.rings {
        Some(Rings::Around { reach, .. }) => fill.with(insets(a, "tileRect", reach)),
        _ => fill,
    }
}

/// `tag`, a box as insets of another: left, top, right, bottom.
fn insets(a: &Name, tag: &str, sides: [i64; 4]) -> Owned {
    ["l", "t", "r", "b"]
        .into_iter()
        .zip(sides)
        .fold(Owned::like(a, tag), |rect, (side, v)| {
            rect.with_attr(side, &v.to_string())
        })
}

/// `properties` (a shape's `spPr`) given the preset geometry `name` in place of its own
/// (0.1's `preset` setter): an empty adjustment list, the old one's adjustments gone. Nothing
/// where it already has that preset: whether it changed.
pub fn set_preset(properties: &mut Owned, a: &Name, name: &str) -> bool {
    let current = properties
        .read_child("prstGeom")
        .and_then(|g| ooxml_xml::view::attr(&g, "prst").map(str::to_owned));
    if current.as_deref() == Some(name) {
        return false;
    }
    replace_choice(
        properties,
        &["custGeom", "prstGeom"],
        Some(preset_geometry(a, name, &[])),
        schema::SHAPE_PROPERTIES,
    );
    true
}

/// `properties` (a shape's `spPr`, of the preset geometry `preset`) with the adjustments
/// `given` set over those it states (0.1's `Adjustments.set`): every adjustment of the preset
/// written, in its order, its default where neither says. Nothing where that is what it
/// states already: whether it changed.
///
/// # Errors
/// A name the preset does not have, in 0.1's words.
pub fn set_adjustments(
    properties: &mut Owned,
    a: &Name,
    preset: &str,
    given: &[(String, i64)],
) -> Result<bool, UnknownAdjustment> {
    let defaults: &[(String, f64)] = crate::presets::preset(preset).map_or(&[], |p| p.adjustments.as_slice());
    if let Some((name, _)) = given.iter().find(|(n, _)| !defaults.iter().any(|(d, _)| d == n)) {
        return Err(UnknownAdjustment(format!(
            "{preset} has no adjustment {}; it has {}",
            repr_str(name),
            list(defaults.iter().map(|(n, _)| repr_str(n)))
        )));
    }
    let geometry = properties.read_child("prstGeom");
    let written: Vec<(String, Option<i64>)> = geometry
        .as_deref()
        .and_then(|g| ooxml_xml::view::child(g, "avLst"))
        .map(|list| {
            ooxml_xml::view::children(list, "gd")
                .map(|gd| {
                    let name = ooxml_xml::view::attr(gd, "name").unwrap_or_default().to_owned();
                    (name, literal(ooxml_xml::view::attr(gd, "fmla").unwrap_or_default()))
                })
                .collect()
        })
        .unwrap_or_default();
    // what it states, then what is given, the last of a name winning (0.1's dicts)
    let mut wanted: Vec<(String, i64)> = Vec::new();
    for (name, value) in written
        .iter()
        .filter_map(|(n, v)| Some((n.clone(), (*v)?)))
        .chain(given.iter().cloned())
    {
        match wanted.iter_mut().find(|(n, _)| *n == name) {
            Some(held) => held.1 = value,
            None => wanted.push((name, value)),
        }
    }
    let values = adjustment_values(preset, &wanted)?;
    let as_written: Vec<(String, Option<i64>)> = values.iter().map(|(n, v)| (n.clone(), Some(*v))).collect();
    if written == as_written {
        return Ok(false);
    }
    let fresh = preset_geometry(a, preset, &values);
    if let (Some(at), Some(list)) = (properties.place("prstGeom"), fresh.read_child("avLst")) {
        if let Some(geometry) = properties.at(at) {
            match geometry.place("avLst") {
                Some(old) => {
                    geometry.remove(old);
                    geometry.insert(old, Owned::open(&list));
                }
                None => geometry.push(Owned::open(&list)),
            }
        }
    }
    Ok(true)
}

/// A literal adjustment's value (0.1's `_literal`: `val` and a whole number).
pub(crate) fn literal(formula: &str) -> Option<i64> {
    let rest = formula.trim().strip_prefix("val")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let number = rest.trim();
    let digits = number.strip_prefix('-').unwrap_or(number);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| number.parse().ok())?
}

/// `a:solidFill` of `colour`.
fn solid_fill(a: &Name, colour: &ColourSpec) -> Owned {
    Owned::like(a, "solidFill").with(colour_element(a, colour))
}

#[cfg(test)]
mod tests;
