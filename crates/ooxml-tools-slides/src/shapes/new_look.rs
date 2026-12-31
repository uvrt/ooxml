//! Owns: the deck's own look for what a tool makes ([`begun`]): the look the theme of the slide,
//! layout or master it goes on defines for its kind (`ooxml_slides::new_look`), a picture
//! filling it related from there. The one place a tool gets a new shape's look; what the call
//! states goes over it.
//!
//! Not from here: a drawing (`ppt_add_svg` states all), the tile behind an icon, a copy.
//!
//! Must not: say what a definition gives.

use crate::edit::Working;
use ooxml_slides::copies::{with_relationships_from, Origin};
use ooxml_slides::default_text::Made;
use ooxml_slides::new_look::NewLook;
use ooxml_tools::ToolError;
use ooxml_xml::Element;

/// `shape`, newly made for `part` and without text, in the look `theme` (its part; none:
/// PowerPoint's own) defines for `made`.
///
/// # Errors
/// The theme's part, or its picture's, cannot be read.
pub(crate) fn begun(
    working: &mut Working,
    part: &str,
    theme: Option<&str>,
    made: Made,
    shape: &Element,
) -> Result<(Element, NewLook), ToolError> {
    let tree = theme.map(|theme| working.tree(theme)).transpose()?;
    let look = NewLook::of(tree.as_ref().map(|tree| &**tree.root()), made);
    let shape = look.given_to(shape);
    let Some(theme) = theme.filter(|_| look.is_related()) else {
        return Ok((shape, look));
    };
    let package = working.package_now()?;
    let carried = with_relationships_from(&package, part, &shape, Origin::Here(theme))
        .map_err(|e| ToolError::internal(e.to_string(), "tools-slides:new_look"))?;
    carried.read.iter().for_each(|read| working.depends_on(read));
    working.adopt(&carried.package)?;
    Ok((carried.shape, look))
}

/// The theme's part the slide, layout or master `part` is drawn with; an edit that reads it
/// depends on it, not on the layout and master between them (a shape added beside a layout's
/// change is not made again).
pub(crate) fn theme_part(working: &Working, part: &str) -> Option<String> {
    let deck = working.deck();
    let master = match deck.slides().iter().find(|s| s.part == part) {
        Some(slide) => slide.master.as_deref(),
        None => deck.master_of(part),
    };
    deck.theme_of(master.unwrap_or(part)).map(str::to_owned)
}
