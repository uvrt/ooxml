//! Owns: the shape tools pptx-agent 0.1 offers for decks (phase 4, T3): `ppt_add_shape`
//! ([`add_shape`]), `ppt_add_connector` ([`add_connector`]), `ppt_set_shape`
//! ([`set_shape`]), `ppt_arrange` ([`arrange`]), `ppt_add_picture` ([`add_picture`]), `ppt_tiles` ([`tiles`], new),
//! `ppt_add_svg` ([`add_svg`], new), and what they share -- a box's points as EMU ([`emu`]), a fill
//! and an outline argument read as `ooxml_drawingml::shape_props` writes them ([`fill_of`],
//! [`outline_of`]), a new or changed shape's `spPr` rewritten in an edit
//! ([`change_properties`]) or the shape itself ([`change_shape`]), where a shape is on its
//! slide (`frames`), a shape moved and sized as 0.1 moves and sizes one (`moving`), and what
//! follows a change of its geometry (`glued`), a shape's fill and effects written in one
//! place for every tool ([`look`]), an icon made for a place, with a tile behind it ([`icon`]), and
//! what an edit does to the icons bonded to a table's cells ([`bonded`]).
//!
//! Must not: write DrawingML itself (`shape_props`, `ooxml_slides::new_shapes`), lay out or
//! draw, or commit (the call's editor does).

pub mod add_connector;
pub mod add_picture;
pub mod add_shape;
pub mod add_svg;
mod adjust;
pub mod arrange;
pub(crate) mod bonded;
pub(crate) mod fit;
pub(crate) mod frames;
pub(crate) mod glued;
pub(crate) mod icon;
pub(crate) mod look;
pub(crate) mod moving;
pub(crate) mod new_look;
pub(crate) mod picture_fill;
pub mod set_shape;
pub mod tiles;

use crate::args::{Arrowhead, Dash, Line};
use crate::edit::Working;
use crate::text::spec::{colour_refusal, deck_colour};
use ooxml_drawingml::shape_props::{self, set_outline, Fill, Gradient, Outline, OutlineColour};
use ooxml_slides::reshape::with_shape;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{ArgEnum, Refusal, ToolError, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child};
use ooxml_xml::Name;
use std::sync::Arc;

pub use add_connector::add_connector;
pub use add_picture::add_picture;
pub use add_shape::{add_shape, measure};
pub use add_svg::add_svg;
pub use arrange::arrange;
pub use set_shape::set_shape;
pub use tiles::{preview as preview_tiles, tiles};

/// EMU per point.
const EMU_PER_POINT: f64 = 12_700.0;
/// DrawingML's namespace.
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Points as EMU, a whole number (0.1's `emu`: Python's `round`, half to even).
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn emu(points: f64) -> i64 {
    (points * EMU_PER_POINT).round_ties_even() as i64
}

/// Whether an argument says `inherit` (any case, spaced): nothing of its own, what is beneath shows again.
pub(crate) fn is_inherit(given: &str) -> bool {
    given.trim().eq_ignore_ascii_case("inherit")
}

/// A fill argument (0.1's `fill_element`): `none` (any case, spaced) no fill, else a colour.
///
/// # Errors
/// A colour that is not one, as 0.1 refuses it.
pub(crate) fn fill_of(given: &str) -> Result<Fill, ToolError> {
    if given.trim().eq_ignore_ascii_case("none") {
        return Ok(Fill::None);
    }
    deck_colour(given).map(Fill::Solid).map_err(colour_refusal)
}

/// A line argument as the outline it changes (0.1's `apply_line`): `color` `none` hides it,
/// several colours (`accent1 > accent2`) a gradient, evenly spread, `width` in points, `start` and
/// `end` the arrowheads where it begins and ends.
///
/// # Errors
/// A colour that is not one, as 0.1 refuses it.
pub(crate) fn outline_of(line: &Line) -> Result<Outline, ToolError> {
    let colour = match line.color.as_deref() {
        None => None,
        Some(given) if given.trim().eq_ignore_ascii_case("none") => Some(OutlineColour::Hidden),
        Some(given) => {
            let colours: Result<Vec<_>, _> = given.split('>').map(deck_colour).collect();
            let mut colours = colours.map_err(|error| {
                let forms = ["accent1", "tx1 lumMod=75%", "1F4E79", "accent1 > accent1 alpha=0%"];
                let refused = colour_refusal(error);
                match WayOut::names(forms) {
                    Some(way) => ToolError::refusal(Refusal::InvalidArguments, refused.message().to_owned(), way),
                    None => refused,
                }
            })?;
            let last = i64::try_from(colours.len()).unwrap_or(i64::MAX) - 1;
            Some(if last < 1 {
                OutlineColour::Solid(colours.remove(0))
            } else {
                OutlineColour::Gradient(Gradient {
                    stops: (0..).map(|n| n * 100_000 / last).zip(colours).collect(),
                    // (down; along what has a direction: `outlined`)
                    angle: 5_400_000,
                    rings: None,
                })
            })
        }
    };
    Ok(Outline {
        colour,
        width: line.width.map(emu),
        dash: line
            .dash
            .map(|d: Dash| shape_props::Dash::Preset(d.as_str().to_owned())),
        head: line.start.map(|a: Arrowhead| a.as_str().to_owned()),
        tail: line.end.map(|a: Arrowhead| a.as_str().to_owned()),
        ..Outline::default()
    })
}

/// The outline of `properties` (a shape's `spPr`) changed as `outline` says, a gradient on a
/// line or a connector from its start to its end: PowerPoint turns and flips it with the shape.
pub(crate) fn outlined(properties: &mut Owned, a: &Name, outline: &Outline) {
    let preset = properties.read_child("prstGeom");
    let along = preset.as_ref().and_then(|g| attr(g, "prst")).is_some_and(|name| {
        let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
        matches!(name, "line" | "straightConnector" | "bentConnector" | "curvedConnector")
    });
    let size = properties.read_child("xfrm").and_then(|x| {
        let size = child(&x, "ext")?;
        let side = |name: &str| attr(size, name)?.parse::<f64>().ok();
        Some((side("cx")?, side("cy")?))
    });
    let mut outline = outline.clone();
    if let (Some(OutlineColour::Gradient(gradient)), true, Some((w, h))) = (&mut outline.colour, along, size) {
        #[allow(clippy::cast_possible_truncation, reason = "within a quarter turn")]
        let angle = (h.atan2(w).to_degrees() * 60_000.0).round() as i64;
        gradient.angle = angle;
    }
    set_outline(properties, a, &outline);
}

/// The shape `address` names (0.1's `shape`): a refusal at the argument `at`, `not_found`
/// saying "no shape" and listing the shapes near.
///
/// # Errors
/// As [`crate::text::resolve_at`].
pub(crate) fn shape_at(deck: &ooxml_slides::Deck, address: &str, at: &str) -> Result<crate::text::Found, ToolError> {
    crate::text::resolve_at(deck, address, at).map_err(|error| {
        if error.code() == ooxml_tools::ErrorCode::Refusal(ooxml_tools::Refusal::NotFound) {
            let message = format!("no shape {}", error.message());
            error.with_message(message)
        } else {
            error
        }
    })
}

/// The summary of a call that found each of its `count` targets as it asked: said plainly, as an
/// undo after it would take back an earlier step (a batch says so for its ops together).
pub(crate) fn nothing_changed(count: usize, noun: &str, batch: bool) -> String {
    let step = if batch { "" } else { "; no undo step was made" };
    match count {
        0 => format!("Nothing changed{step}"),
        count => format!("Nothing changed: {count} {noun}(s) already have what was given{step}"),
    }
}

/// `summary`, with how many targets were left as they were.
pub(crate) fn with_kept(summary: String, kept: usize) -> String {
    match kept {
        0 => summary,
        kept => format!("{summary}; {kept} already had what was given"),
    }
}

/// Whether a line argument changes nothing (0.1 skips an empty one: `if item.get("line")`).
pub(crate) fn says_nothing(line: &Line) -> bool {
    line.color.is_none() && line.width.is_none() && line.dash.is_none() && line.start.is_none() && line.end.is_none()
}

/// The shape `local` of `part` with its `spPr` changed by `change`, which is handed a name in
/// DrawingML's namespace as the part spells it; nothing where the shape has no `spPr`.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn change_properties(
    working: &mut Working,
    part: &str,
    local_id: &str,
    change: impl FnOnce(&mut Owned, &Name),
) -> Result<(), ToolError> {
    working.mutating(part, local_id)?;
    let tree = working.tree(part)?;
    let root = with_shape(tree.root(), local_id, |shape| {
        let mut owned = Owned::open(shape);
        let properties = owned.child("spPr")?;
        let a = drawingml_name(properties);
        change(properties, &a);
        Some(owned.close())
    });
    if let Some(root) = root {
        working.put(part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// The shape `local` of `part` changed by `change`, which is handed it opened and a name in
/// DrawingML's namespace as the shape spells it, once, as [`Working::change_shape`] runs it:
/// on the shape stamped where this is its first mutation (0.1's `_before_change`), written
/// only where the change changes it. What `change` returned; `None` where it gave nothing.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn change_shape<R>(
    working: &mut Working,
    part: &str,
    local_id: &str,
    change: impl FnOnce(&mut Owned, &Name) -> Option<R>,
) -> Result<Option<R>, ToolError> {
    working.change_shape(part, local_id, |shape| {
        let a = glued::drawingml_like(shape);
        let mut owned = Owned::open(shape);
        let out = change(&mut owned, &a)?;
        Some((owned.close(), out))
    })
}

/// The alternative text of the shape `local_id` (`cNvPr@descr`, as `ppt_set_shape` writes it):
/// `alt` where given, taken away for empty text.
///
/// # Errors
/// As [`Working::change_shape`].
pub(crate) fn describe_shape(
    working: &mut Working,
    part: &str,
    local_id: &str,
    alt: Option<&str>,
) -> Result<(), ToolError> {
    let Some(alt) = alt else { return Ok(()) };
    change_shape(working, part, local_id, |shape, _| {
        let info = shape.child(set_shape::nv_tag(shape.local()))?.child("cNvPr")?;
        if alt.is_empty() {
            info.remove_attr("descr");
        } else {
            info.set_attr("descr", alt);
        }
        Some(())
    })?;
    Ok(())
}

/// The shape `found` as the edit has left it; `None` where its part no longer has it.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn element_now(
    working: &mut Working,
    found: &crate::text::Found,
) -> Result<Option<ooxml_xml::Element>, ToolError> {
    let tree = working.tree(&found.part)?;
    let index = working.index(&tree);
    let path = index.find(&found.local).map(|indexed| &indexed.path);
    Ok(path
        .and_then(|path| ooxml_slides::reshape::shape_at(tree.root(), path))
        .cloned())
}

/// `property` of the shape `found` (`address` in the reply) written by `write`, and `judged`
/// told whether that changed the shape as it is written: a colour given by another name, or
/// an inherited value stated on the shape itself, is a change.
///
/// # Errors
/// `write`'s; as [`Working::tree`].
pub(crate) fn judge<T>(
    working: &mut Working,
    found: &crate::text::Found,
    (judged, address, property): (&mut Judged, &str, &'static str),
    write: impl FnOnce(&mut Working) -> Result<T, ToolError>,
) -> Result<T, ToolError> {
    let before = element_now(working, found)?;
    let out = write(working)?;
    judged.note(address, property, element_now(working, found)? != before);
    Ok(out)
}

/// A name in DrawingML's namespace as `properties`' children spell it (`a:`), else `a`.
fn drawingml_name(properties: &Owned) -> Name {
    properties
        .elements()
        .into_iter()
        .filter_map(|(at, _)| properties.read(at))
        .map(|e| e.name().clone())
        .find(|n| n.namespace() == Some(DRAWINGML))
        .unwrap_or_else(|| Arc::new(ooxml_xml::QName::new(Some("a"), "xfrm", Some(DRAWINGML))))
}

/// `xml` with every stamp spelled with the one prefix the stamps write (`pa`): a comparison
/// with 0.1's bytes, whose lxml made prefixes up (`ns0`, `ns1`, ...), is of the namespace, not
/// the prefix (main 2026-12-04).
#[cfg(test)]
pub(crate) fn one_stamp_prefix(xml: &str) -> String {
    const NAMESPACE: &str = "https://github.com/uvrt/pptx-agent/2026/ids";
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag_end = rest.find(['>', ' ', '/']).unwrap_or(rest.len());
        let name = &rest[1..tag_end];
        if let Some(prefix) = name.strip_suffix(":id").filter(|p| !p.is_empty() && !p.contains('/')) {
            let declared = format!(r#"<{prefix}:id xmlns:{prefix}="{NAMESPACE}""#);
            if rest.starts_with(&declared) {
                out.push_str(&format!(r#"<pa:id xmlns:pa="{NAMESPACE}""#));
                rest = &rest[declared.len()..];
                continue;
            }
        }
        out.push('<');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}
