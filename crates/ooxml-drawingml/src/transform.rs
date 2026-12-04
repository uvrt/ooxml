//! Owns: a shape's transform changed as pptx-agent 0.1 changes it (its `Shape` setters), on
//! the transform element itself -- a shape's or a group's `a:xfrm`, a graphic frame's
//! `p:xfrm`: its offset ([`set_offset`]) and extent ([`set_extent`]), each made whole from
//! what the shape inherits where it states none; its rotation ([`set_rotation`]) and flips
//! ([`set_flip`]); a group's child space fitted around its members ([`refit_group`]); and a
//! connector's routed frame put on its properties ([`set_connector_frame`]).
//!
//! Must not: know which element holds the transform (a slide's `p:spPr`, `p:grpSpPr` or
//! `p:graphicFrame`: the caller finds it), resolve what a shape inherits (the caller hands
//! it in), or route a connector (`connectors`).

use crate::connectors::Frame;
use crate::shape_props::{preset_geometry, Transform};
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use ooxml_xml::Name;

/// A whole turn, in DrawingML's 60,000ths of a degree.
const TURN: i64 = 21_600_000;

/// The transform of a shape's or a group's properties (`spPr`, `grpSpPr`): its `a:xfrm`,
/// made first where it has none (0.1's `_xfrm(create=True)`).
pub fn of_properties<'p>(properties: &'p mut Owned, a: &Name) -> &'p mut Owned {
    // the transform comes first in both (CT_ShapeProperties, CT_GroupShapeProperties)
    properties.sub(a, "xfrm", Some(schema::SHAPE_PROPERTIES))
}

/// `transform` with its offset's `x` and `y` where given (0.1's `_set_offset`): a coordinate
/// it does not state yet from `inherited`, and an extent it has none of made from it too.
pub fn set_offset(transform: &mut Owned, a: &Name, x: Option<i64>, y: Option<i64>, inherited: &Transform) {
    let offset = transform.sub(a, "off", Some(schema::XFRM));
    for (name, given, from) in [("x", x, inherited.x), ("y", y, inherited.y)] {
        if let Some(value) = given {
            offset.set_attr(name, &value.to_string());
        } else if offset.attr(name).is_none() {
            offset.set_attr(name, &from.to_string());
        }
    }
    ensure_extent(transform, a, inherited);
}

/// `transform` with its extent's `cx` and `cy` where given (0.1's `_set_extent`): a size it
/// does not state yet from `inherited`, and an offset it has none of made from it too.
pub fn set_extent(transform: &mut Owned, a: &Name, cx: Option<i64>, cy: Option<i64>, inherited: &Transform) {
    let extent = transform.sub(a, "ext", Some(schema::XFRM));
    for (name, given, from) in [("cx", cx, inherited.cx), ("cy", cy, inherited.cy)] {
        if let Some(value) = given {
            extent.set_attr(name, &value.to_string());
        } else if extent.attr(name).is_none() {
            extent.set_attr(name, &from.to_string());
        }
    }
    ensure_offset(transform, a, inherited);
}

/// `transform` saying where the shape is and how large (0.1's `_ensure_offset` and
/// `_ensure_extent`): an offset and an extent it has none of made from `inherited`. A
/// transform that exists must say both, or PowerPoint draws the shape at the origin.
pub fn ensure_frame(transform: &mut Owned, a: &Name, inherited: &Transform) {
    ensure_offset(transform, a, inherited);
    ensure_extent(transform, a, inherited);
}

fn ensure_offset(transform: &mut Owned, a: &Name, inherited: &Transform) {
    if transform.place("off").is_none() {
        let offset = transform.sub(a, "off", Some(schema::XFRM));
        offset.set_attr("x", &inherited.x.to_string());
        offset.set_attr("y", &inherited.y.to_string());
    }
}

fn ensure_extent(transform: &mut Owned, a: &Name, inherited: &Transform) {
    if transform.place("ext").is_none() {
        let extent = transform.sub(a, "ext", Some(schema::XFRM));
        extent.set_attr("cx", &inherited.cx.to_string());
        extent.set_attr("cy", &inherited.cy.to_string());
    }
}

/// A rotation in degrees clockwise as `a:xfrm@rot` holds it (0.1's): 60,000ths of a degree,
/// rounded half to even, within one turn.
#[must_use]
pub fn rotation_of(degrees: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "a tool's rotation is within a few turns")]
    let raw = (degrees * 60_000.0).round_ties_even() as i64;
    raw.rem_euclid(TURN)
}

/// `transform` turned to `rot` (60,000ths of a degree), written even when 0 (0.1's
/// `rotation` setter).
pub fn set_rotation(transform: &mut Owned, rot: i64) {
    transform.set_attr("rot", &rot.to_string());
}

/// Whether `transform` is flipped left to right (`horizontal`) or top to bottom.
#[must_use]
pub fn flipped(transform: Option<&Owned>, horizontal: bool) -> bool {
    let name = if horizontal { "flipH" } else { "flipV" };
    transform
        .and_then(|t| t.attr(name))
        .is_some_and(|v| matches!(v, "1" | "true"))
}

/// `transform` flipped (or not) left to right (`horizontal`) or top to bottom, its offset and
/// extent made from `inherited` where it states none (0.1's `_set_flip`). Nothing where it
/// already is as asked: whether it changed.
pub fn set_flip(transform: &mut Owned, a: &Name, horizontal: bool, on: bool, inherited: &Transform) -> bool {
    if flipped(Some(transform), horizontal) == on {
        return false;
    }
    ensure_frame(transform, a, inherited);
    let name = if horizontal { "flipH" } else { "flipV" };
    if on {
        transform.set_attr(name, "1");
    } else {
        transform.remove_attr(name);
    }
    true
}

/// A group's transform fitted around its members' boxes (`left, top, right, bottom` in its
/// child space; 0.1's `_refit`): its child offset and extent made their bounds, its offset
/// and extent moved and scaled to keep each member where it is drawn. Nothing for a turned or
/// flipped group, one without members, or one that already fits: whether it changed.
pub fn refit_group(transform: &mut Owned, a: &Name, boxes: &[(i64, i64, i64, i64)]) -> bool {
    let turned = transform
        .attr("rot")
        .and_then(|r| r.trim().parse::<i64>().ok())
        .unwrap_or(0)
        != 0;
    if turned || flipped(Some(transform), true) || flipped(Some(transform), false) || boxes.is_empty() {
        return false;
    }
    let low = |pick: fn(&(i64, i64, i64, i64)) -> i64| boxes.iter().map(pick).min().unwrap_or_default();
    let high = |pick: fn(&(i64, i64, i64, i64)) -> i64| boxes.iter().map(pick).max().unwrap_or_default();
    let (min_x, min_y, max_x, max_y) = (low(|b| b.0), low(|b| b.1), high(|b| b.2), high(|b| b.3));
    let read = |t: &Owned, tag: &str, name: &str| -> Option<i64> {
        let at = t.place(tag)?;
        attr(&*t.read(at)?, name).and_then(|v| v.trim().parse().ok())
    };
    let ox = read(transform, "off", "x").unwrap_or(0);
    let oy = read(transform, "off", "y").unwrap_or(0);
    let ex = read(transform, "ext", "cx").unwrap_or(0);
    let ey = read(transform, "ext", "cy").unwrap_or(0);
    let has = |tag: &str| transform.place(tag).is_some();
    let cox = if has("chOff") {
        read(transform, "chOff", "x").unwrap_or(ox)
    } else {
        ox
    };
    let coy = if has("chOff") {
        read(transform, "chOff", "y").unwrap_or(oy)
    } else {
        oy
    };
    let cex = if has("chExt") {
        read(transform, "chExt", "cx").unwrap_or(ex)
    } else {
        ex
    };
    let cey = if has("chExt") {
        read(transform, "chExt", "cy").unwrap_or(ey)
    } else {
        ey
    };
    if (cox, coy, cex, cey) == (min_x, min_y, max_x - min_x, max_y - min_y) {
        return false;
    }
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    let scale = |e: i64, c: i64| if c == 0 { 1.0 } else { e as f64 / c as f64 };
    let (sx, sy) = (scale(ex, cex), scale(ey, cey));
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "EMU are far below 2^52"
    )]
    let whole = |v: f64| v.round_ties_even() as i64;
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    let values = [
        ("off", "x", whole(ox as f64 + (min_x - cox) as f64 * sx)),
        ("off", "y", whole(oy as f64 + (min_y - coy) as f64 * sy)),
        ("ext", "cx", whole((max_x - min_x) as f64 * sx)),
        ("ext", "cy", whole((max_y - min_y) as f64 * sy)),
        ("chOff", "x", min_x),
        ("chOff", "y", min_y),
        ("chExt", "cx", max_x - min_x),
        ("chExt", "cy", max_y - min_y),
    ];
    for (tag, name, value) in values {
        transform
            .sub(a, tag, Some(schema::XFRM))
            .set_attr(name, &value.to_string());
    }
    true
}

/// A connector's properties (`spPr`) holding `frame` (0.1's `write_frame`): its transform's
/// rotation, flips, offset and extent; its preset (a `line` stays one where the frame is
/// straight) and adjustments, where it has a preset geometry.
pub fn set_connector_frame(properties: &mut Owned, a: &Name, frame: &Frame) {
    let transform = of_properties(properties, a);
    for name in ["rot", "flipH", "flipV"] {
        transform.remove_attr(name);
    }
    if frame.rot != 0 {
        transform.set_attr("rot", &frame.rot.to_string());
    }
    if frame.flip_h {
        transform.set_attr("flipH", "1");
    }
    if frame.flip_v {
        transform.set_attr("flipV", "1");
    }
    let offset = transform.sub(a, "off", Some(schema::XFRM));
    offset.set_attr("x", &frame.x.to_string());
    offset.set_attr("y", &frame.y.to_string());
    let extent = transform.sub(a, "ext", Some(schema::XFRM));
    extent.set_attr("cx", &frame.cx.to_string());
    extent.set_attr("cy", &frame.cy.to_string());
    let Some(at) = properties.place("prstGeom") else {
        return;
    };
    let Some(geometry) = properties.at(at) else {
        return;
    };
    let keep_line = geometry.attr("prst") == Some("line") && frame.preset == "straightConnector1";
    let preset = if keep_line { "line" } else { frame.preset.as_str() };
    // the geometry's own attributes and children but its list stay as written
    let fresh = preset_geometry(a, preset, &frame.adjustments);
    geometry.set_attr("prst", preset);
    let list = fresh.read_child("avLst");
    if let (Some(list), Some(at)) = (list, geometry.place("avLst")) {
        geometry.remove(at);
        geometry.insert(at, Owned::open(&list));
    } else if let Some(list) = fresh.read_child("avLst") {
        geometry.push(Owned::open(&list));
    }
}

#[cfg(test)]
mod tests;
