//! Owns: the scales a shape was coloured by, as the file keeps them ([`scales_of`], [`with_scale`]): an
//! extension of our own in the `p:cNvPr/a:extLst` of the shape, or of a table's frame for its cells,
//! beside its look's record ([`crate::looks`]) and an icon's tie ([`crate::cell_bond`]), which
//! PowerPoint keeps where it is. Each scale is its name and its steps, as JSON; no cell is named: a
//! value follows a scale where its fill is the one the scale gives what it says now.
//!
//! On the shape, not the slide: two writers' scales on two shapes touch nothing in common, so that
//! either is taken back without the other.
//!
//! The record comes from a file: one that is too long, or no object, is passed over. It is never in
//! the way of an edit: a scale too long to keep is not kept.
//!
//! Must not: read a scale's steps (the session does), or judge a colour (the tools do).

use crate::copies::without_extensions;
use crate::ids::extensions;
use crate::new_parts::a;
use crate::reshape::{element_at, replaced_at};
use crate::stamp::{properties_of, properties_place};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// The extension's `uri`, and the namespace of what it holds.
pub const SCALES_URI: &str = "urn:uvrt:pptx-agent:scales:v1";
/// The prefix it is written with.
const PREFIX: &str = "uvs";
/// Each scale it holds, and its attribute.
const SCALE: &str = "scale";
const IS: &str = "is";
/// The most scales a shape keeps, the newest; the longest one kept or read, bytes.
const KEPT: usize = 4;
const LONGEST: usize = 2_000;

/// The scales `shape` keeps, the oldest first.
#[must_use]
pub fn scales_of(shape: &Element) -> Vec<Map<String, Value>> {
    let Some(properties) = properties_of(shape) else {
        return Vec::new();
    };
    extensions(properties, SCALES_URI)
        .flat_map(|extension| extension.child_elements())
        .filter(|held| held.name().is(Some(SCALES_URI), SCALE))
        .filter_map(|held| attr(held, IS).filter(|text| text.len() <= LONGEST))
        .filter_map(|text| serde_json::from_str(text).ok())
        .take(KEPT)
        .collect()
}

/// The fills of a scale's steps.
fn fills(scale: &Map<String, Value>) -> BTreeSet<&str> {
    let steps = scale.get("steps").and_then(Value::as_array);
    let fills = steps
        .into_iter()
        .flatten()
        .filter_map(|step| step.get("fill")?.as_str());
    fills.collect()
}

/// Whether `new` takes the place of `old`: a scale of its name; of two without one, which are not
/// told apart by it, one of the same colours.
fn replaces(new: &Map<String, Value>, old: &Map<String, Value>) -> bool {
    new.get("name") == old.get("name") && (new.contains_key("name") || fills(new) == fills(old))
}

/// `shape` keeping `scale` too, in place of the one it kept of that name; `None` where that changes
/// nothing, or it has no `p:cNvPr`.
#[must_use]
pub fn with_scale(shape: &Element, scale: &Map<String, Value>) -> Option<Element> {
    let place = properties_place(shape)?;
    let properties = element_at(shape, &place)?;
    let now = scales_of(shape);
    if now.contains(scale) {
        return None;
    }
    let mut kept = now.clone();
    kept.retain(|old| !replaces(scale, old));
    kept.push(scale.clone());
    let texts: Vec<String> = kept.into_iter().map(|one| Value::Object(one).to_string()).collect();
    let mut texts: Vec<String> = texts.into_iter().filter(|text| text.len() <= LONGEST).collect();
    texts.drain(..texts.len().saturating_sub(KEPT));
    // (one too long to keep, and none it takes the place of)
    let before: Vec<String> = now.iter().map(|one| Value::from(one.clone()).to_string()).collect();
    if texts == before {
        return None;
    }

    let mut with = without_extensions(properties, &[SCALES_URI]);
    if !texts.is_empty() {
        let mut extension = a("ext").with_attr("uri", SCALES_URI);
        for text in texts {
            let held = Owned::named(Some(PREFIX), SCALE, Some(SCALES_URI)).declaring(PREFIX, SCALES_URI);
            extension.push(held.with_attr(IS, &text));
        }
        let mut owned = Owned::open(&with);
        owned.child_or_insert("extLst", None, || a("extLst")).push(extension);
        with = owned.close();
    }
    (with != *properties)
        .then(|| replaced_at(shape, &place, with))
        .flatten()
}

#[cfg(test)]
mod tests;
