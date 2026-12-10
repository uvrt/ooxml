//! Owns: a run's click hyperlink related to the part that holds its text, as pptx-agent 0.1's
//! `Run.set_hyperlink` relates it: an external relationship of the hyperlink type, one to the
//! same address reused ([`related`]); one added for runs the edit then never linked taken
//! back ([`unused_dropped`]). A link the edit takes off a run, or a run it drops, lets its
//! relationship go when the edit settles ([`crate::edit::Working::finish`]).
//!
//! Unlike 0.1, a link in the speaker notes is related to the notes page that holds it: 0.1
//! related it to the slide, which left the notes' `r:id` naming nothing there.
//!
//! Must not: write the run's `a:hlinkClick` (`ooxml_drawingml::text_format::format_run` does,
//! given the id).

use super::holder::Place;
use crate::edit::Working;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// The hyperlink relationship type.
pub(crate) const REL_HYPERLINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const WHERE: &str = "text::links";

/// The part holding `place`'s text: the shape's (a slide, layout or master), or the notes
/// page.
pub(crate) fn part_of<'a>(place: &Place<'a>) -> &'a str {
    match place {
        Place::Shape { found, .. } => &found.part,
        Place::Notes(part) => part,
    }
}

/// The id of the hyperlink relationship from `part` to `address`, and whether this call
/// added it (an existing one to the same address is reused).
///
/// # Errors
/// An internal error where `part`'s relationships are not XML.
pub(crate) fn related(working: &mut Working, part: &str, address: &str) -> Result<(String, bool), ToolError> {
    // (one to the same address reused: the relationships read, whether or not one is added)
    working.depends_on(&ooxml_opc::name::rels_for(part));
    let before = working.package_now()?;
    let (after, id) = ooxml_opc::write::with_external_relationship(&before, part, REL_HYPERLINK, address)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let added = !after.changed_parts(&before).is_empty();
    if added {
        working.adopt(&after)?;
    }
    Ok((id, added))
}

/// The relationship `id` this call added from `part` taken back where no run of the part
/// came to use it (a target with no runs: 0.1 related nothing).
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn unused_dropped(working: &mut Working, part: &str, id: &str) -> Result<(), ToolError> {
    let tree = working.tree(part)?;
    if ooxml_opc::release::references(tree.root()).contains(id) {
        return Ok(());
    }
    let package = working.package_now()?;
    let released = ooxml_opc::release::release(&package, part, &[id.to_owned()])
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    working.adopt_released(&released)
}

/// An empty address in a run of a text spec, refused as 0.1's `set_hyperlink` refuses it.
pub(crate) fn no_address() -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        "a hyperlink needs an address",
        WayOut::names(["https://example.org", "mailto:name@example.org"])
            .unwrap_or_else(|| WayOut::one(Value::from("https://example.org"))),
    )
}
