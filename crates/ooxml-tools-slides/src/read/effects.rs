//! Owns: a shape's gradient, shadow and soft edge as the readers give them, in the words the
//! tools' arguments take them (`args::look`): [`effects_into`] for a `ppt_read_slides` entry,
//! [`gradient_json`] for a fill or a background (decision `shape-effects-2026-12-24`).
//!
//! Must not: resolve a value itself (the resolver's), or change the deck.

use super::geometry::{first_colour, hex, stated_text};
use super::sheet::Shape;
use ooxml_base::pyfmt::{general, round2};
use ooxml_colour::{ResolvedColour, SourceColour};
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::resolve::{Gradient, ResolvedEffects, ResolvedShadow};
use ooxml_drawingml::source::{GradientFill, GradientKind};
use ooxml_slides::EMU_PER_POINT;
use ooxml_xml::view::{child, elements, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

/// The point a gradient from the middle outwards starts at.
const MIDDLE: (f64, f64) = (0.5, 0.5);

/// A colour as drawn, as the tools take one: `#4472C4 alpha=60%`.
fn drawn_text(colour: ResolvedColour) -> String {
    let rgb = hex(colour.rgb);
    if colour.alpha < 1.0 {
        format!("{rgb} alpha={}%", general(colour.alpha * 100.0, 6))
    } else {
        rgb
    }
}

/// A gradient as `gradient` takes it: `colours` its stops', by position (0-1).
fn gradient(
    colours: impl Iterator<Item = (f64, String)>,
    (kind, path): (GradientKind, Option<&str>),
    (degrees, centre): (f64, Option<(f64, f64)>),
) -> Value {
    let stops: Vec<Value> = colours
        .map(|(position, colour)| json!({"position": round2(position * 100.0), "color": colour}))
        .collect();
    let mut out = Map::new();
    out.insert("stops".into(), Value::Array(stops));
    if kind == GradientKind::Linear {
        out.insert("kind".into(), Value::from("linear"));
        out.insert("angle".into(), Value::from(round2(degrees)));
    } else {
        out.insert("kind".into(), Value::from(path.unwrap_or("circle")));
        if let Some((x, y)) = centre.filter(|c| *c != MIDDLE) {
            // not from the middle, which the tools do not write
            out.insert("center".into(), json!([round2(x * 100.0), round2(y * 100.0)]));
        }
    }
    Value::Object(out)
}

/// A gradient as stated, its colours as written.
pub(crate) fn gradient_json(stated: &GradientFill) -> Value {
    gradient(
        stated.stops.iter().map(|s| (s.position, stated_text(&s.colour))),
        (stated.kind, stated.path.as_deref()),
        (stated.angle / 60_000.0, stated.centre),
    )
}

/// A gradient as drawn, its colours as they resolve (a theme fill's).
pub(crate) fn drawn_gradient_json(drawn: &Gradient) -> Value {
    gradient(
        drawn.stops.iter().map(|s| (s.position, drawn_text(s.colour))),
        (drawn.kind, drawn.path.as_deref()),
        (drawn.angle, drawn.centre),
    )
}

/// The effects a shape states itself, by its properties' `a:effectLst`.
fn own_list<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    ["spPr", "grpSpPr"]
        .into_iter()
        .find_map(|holder| child(shape.element, holder))
        .and_then(|properties| child(properties, "effectLst"))
}

/// The colour `list` states its outer shadow in.
fn own_colour(list: &Element) -> Option<SourceColour> {
    colour_node(first_colour(child(list, "outerShdw")?)?)
}

/// A shadow as `shadow` takes it: its colour as the shape writes it, or as drawn where it is
/// the theme's.
pub(crate) fn shadow_json(shape: &Shape<'_>, drawn: &ResolvedShadow) -> Map<String, Value> {
    let stated = own_list(shape).and_then(own_colour);
    let colour = stated.map_or_else(|| drawn_text(drawn.colour), |c| stated_text(&c));
    let mut out = Map::new();
    out.insert("color".into(), Value::from(colour));
    for (name, value) in [
        ("blur", drawn.blur / EMU_PER_POINT),
        ("distance", drawn.distance / EMU_PER_POINT),
        ("angle", drawn.direction),
    ] {
        out.insert(name.into(), Value::from(round2(value)));
    }
    out
}

/// The shape's `shadow`, `soft_edge`, the names of its `other_effects`, and `effects_from`
/// where they are its theme's, put in `data`; nothing where it has none.
pub(crate) fn effects_into(shape: &Shape<'_>, drawn: Option<&ResolvedEffects>, data: &mut Map<String, Value>) {
    let own = own_list(shape);
    let mut other: Vec<&str> = Vec::new();
    if let Some(drawn) = drawn {
        if let Some(shadow) = &drawn.outer_shadow {
            data.insert("shadow".into(), Value::Object(shadow_json(shape, shadow)));
        }
        if let Some(radius) = drawn.soft_edge {
            data.insert("soft_edge".into(), Value::from(round2(radius / EMU_PER_POINT)));
        }
        if own.is_none() {
            other.extend(drawn.glow.as_ref().map(|_| "glow"));
            other.extend(drawn.inner_shadow.as_ref().map(|_| "inner_shadow"));
        }
    }
    other.extend(own.into_iter().flat_map(elements).filter_map(|e| match local(e) {
        "outerShdw" | "softEdge" => None,
        "innerShdw" => Some("inner_shadow"),
        "prstShdw" => Some("preset_shadow"),
        "fillOverlay" => Some("fill_overlay"),
        name @ ("glow" | "reflection" | "blur") => Some(name),
        _ => None,
    }));
    if !other.is_empty() {
        data.insert("other_effects".into(), json!(other));
    }
    let any = ["shadow", "soft_edge", "other_effects"]
        .iter()
        .any(|k| data.contains_key(*k));
    if own.is_none() && any {
        data.insert("effects_from".into(), Value::from("theme"));
    }
}
