//! Owns: the deck's own look for what a tool makes ([`begun`]): the look the theme of the slide,
//! layout or master it goes on defines for its kind (`ooxml_slides::new_look`), a picture
//! filling it related from there. The one place a tool gets a new shape's look; what the call
//! states goes over it. Where one of the deck's looks is new shapes' default, this is what lies under
//! it, and that look is given by name (`crate::looks::defined`).
//!
//! Not from here: a drawing (`ppt_add_svg` states all), the tile behind an icon, a copy.
//!
//! Must not: say what a definition gives.

use crate::args::common::Line;
use crate::edit::Working;
use crate::looks::defined::by_default;
use ooxml_slides::copies::{with_relationships_from, Origin};
use ooxml_slides::default_text::Made;
use ooxml_slides::new_look::{draws_no_line, NewLook};
use ooxml_tools::ToolError;
use ooxml_xml::Element;

/// `shape`, newly made for `part` and without text, in the look `theme` (its part; none:
/// PowerPoint's own) defines for `made`.
///
/// # Errors
/// As [`begun_under`].
pub(crate) fn begun(
    working: &mut Working,
    part: &str,
    theme: Option<&str>,
    made: Made,
    shape: &Element,
) -> Result<(Element, NewLook), ToolError> {
    begun_under(working, part, theme, (made, &[]), shape)
}

/// [`begun`], without the settings of its text's runs that `said` names: the shape is given a look
/// by name, which says them.
///
/// # Errors
/// The theme's part, or its picture's, cannot be read.
pub(crate) fn begun_under(
    working: &mut Working,
    part: &str,
    theme: Option<&str>,
    (made, said): (Made, &[&str]),
    shape: &Element,
) -> Result<(Element, NewLook), ToolError> {
    let tree = theme.map(|theme| working.tree(theme)).transpose()?;
    let default = by_default(working, theme)?;
    let look =
        NewLook::of_template(tree.as_ref().map(|tree| &**tree.root()), made, default.as_ref()).without_text(said);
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

/// Says so where `shape`, a line begun in the template's look, is not drawn, and the call's
/// `line` gives it no colour (one that hides it means it).
pub(crate) fn undrawn_said(shape: &Element, line: Option<&Line>, address: &str) -> Option<String> {
    let coloured = line.is_some_and(|line| line.color.is_some());
    (!coloured && draws_no_line(shape))
        .then(|| format!("{address}: the template's default line is not drawn; give line a color"))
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
