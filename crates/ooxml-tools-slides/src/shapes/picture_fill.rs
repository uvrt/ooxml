//! Owns: a shape's picture fill (round 63, R4: `ppt_set_shape`'s `fill` given an image blob,
//! `ppt_add_picture`'s `target` a shape that is no picture): the image stored and related as a
//! placed picture's is ([`crate::shapes::add_picture`]'s media), the shape's fill replaced by a
//! stretched picture fill as PowerPoint keeps one (`ooxml_slides::pictures::picture_fill`), or,
//! where the shape has a picture fill already, its image replaced and its stretch or tile and
//! crop kept (`ooxml_slides::pictures::refilled`). The image it showed goes as the edit
//! settles where nothing else shows it.
//!
//! Must not: draw an SVG (a picture fill takes a bitmap), check or commit the deck.

use super::change_shape;
use crate::edit::Working;
use crate::text::Found;
use ooxml_drawingml::shape_props::put_fill;
use ooxml_slides::pictures::{media_kind, picture_fill, refilled, with_image_relationship, with_media};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use serde_json::Value;
use std::sync::Arc;

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:picture_fill";
/// The formats a picture fill takes, as the refusal of any other names them.
const FORMATS: &str = "bmp, gif, jpeg, png, tiff";

/// How a picture fill was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filled {
    /// A new picture fill, stretched.
    New,
    /// The image of the picture fill the shape had, its mode kept.
    Replaced,
}

/// The shape `found` (`address`, an element of `kind`) filled with the image `data`, refused at
/// `field`: a picture shows its image (its way out `ppt_add_picture` `target`), a connector,
/// group or graphic frame has no picture fill here.
///
/// # Errors
/// Those refusals; an image that is no bitmap; as [`Working::tree`].
pub(crate) fn picture_filled(
    working: &mut Working,
    found: &Found,
    kind: &str,
    data: &Arc<[u8]>,
    field: &str,
) -> Result<Filled, ToolError> {
    let address = format!("{}.{}", found.sheet, found.local);
    match kind {
        "sp" => {}
        "pic" => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{address} is a picture: its image is replaced, not filled"),
                WayOut::call(TryCall {
                    tool: "ppt_add_picture".into(),
                    arguments: serde_json::Map::from_iter([("target".to_owned(), Value::from(address.as_str()))]),
                    fill: vec!["doc".into(), "image".into()],
                }),
            )
            .at(field))
        }
        _ => {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "{address}: a {} takes no picture fill; a shape does (a rectangle, a placeholder)",
                    super::set_shape::kind_name(kind)
                ),
                WayOut::one(Value::from("target")),
            )
            .at(field))
        }
    }
    let Some(media) = media_kind(data) else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("a picture fill takes a bitmap: one of {FORMATS} (an SVG goes in as a picture: ppt_add_picture)"),
            WayOut::one(Value::from("ppt_add_picture")),
        )
        .at(field));
    };
    working.mutating(&found.part, &found.local)?;
    let internal = |e: ooxml_opc::OpcError| ToolError::internal(e.to_string(), WHERE);
    let package = working.package_now()?;
    let (package, stored) = with_media(&package, data, media).map_err(internal)?;
    let (package, embed) = with_image_relationship(&package, &found.part, &stored).map_err(internal)?;
    working.adopt(&package)?;
    let filled = change_shape(working, &found.part, &found.local, |shape, a| {
        let properties = shape.child("spPr")?;
        if let Some(at) = properties.place("blipFill") {
            let fill = properties.at(at)?;
            return refilled(fill, &embed).then_some(Filled::Replaced);
        }
        put_fill(properties, picture_fill(a, &embed));
        Some(Filled::New)
    })?;
    filled.ok_or_else(|| ToolError::internal(format!("{address} has no shape properties"), WHERE))
}

#[cfg(test)]
mod tests;
