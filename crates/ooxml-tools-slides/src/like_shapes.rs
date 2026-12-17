//! Owns: a slide's top-level shapes as shape matching reads them
//! (`ooxml_slides::matching::SlideShape`: kind, placeholder, name, ids, preset, frame), the
//! one reading `ppt_follow_sample` and `ppt_compare_slides` match slides on. A shape's frame
//! is 0.1's `bounds`: its own coordinates, and a placeholder's others along its chain.
//!
//! Must not: match (`ooxml_slides::matching`) or change the deck.

use crate::read::sheet::{Frame, Shape, Sheet};
use ooxml_fonts::OfficeTables;
use ooxml_slides::matching::SlideShape;
use ooxml_slides::Deck;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::ToolError;
use ooxml_xml::Element;
use std::sync::Arc;

const WHERE: &str = "tools-slides:like_shapes";

/// The top-level shapes of the slide part `part`, back to front.
///
/// # Errors
/// An internal error for a part the deck cannot read.
pub(crate) fn top_shapes(deck: &Deck, office: &Arc<OfficeTables>, part: &str) -> Result<Vec<SlideShape>, ToolError> {
    Ok(top_elements(deck, office, part)?
        .into_iter()
        .map(|(shape, _)| shape)
        .collect())
}

/// [`top_shapes`], each with its element.
///
/// # Errors
/// An internal error for a part the deck cannot read.
pub(crate) fn top_elements(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    part: &str,
) -> Result<Vec<(SlideShape, Element)>, ToolError> {
    each_top_shape(deck, office, part, |shape, read, _| (read, shape.element.clone()))
}

/// `each` of the top-level shapes of `part`, back to front: the sheet's shape, as matching
/// reads it, with the sheet's context (`None` where the part reads as no sheet).
///
/// # Errors
/// An internal error for a part the deck cannot read.
pub(crate) fn each_top_shape<T>(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    part: &str,
    mut each: impl FnMut(&Shape<'_>, SlideShape, Option<&SheetContext<'_>>) -> T,
) -> Result<Vec<T>, ToolError> {
    let internal = |e: ooxml_slides::SlidesError| ToolError::internal(e.to_string(), WHERE);
    let sheet = Sheet::of(deck, part).map_err(internal)?;
    let context = SheetContext::new(deck, office, part).map_err(internal)?;
    Ok(sheet
        .members()
        .into_iter()
        .map(|member| {
            let shape = member.shape;
            let inherited = shape
                .placeholder
                .and(context.as_ref())
                .and_then(|c| c.placement(&shape.path)?.frame)
                .map(|f| -> Frame { (whole(f.x), whole(f.y), whole(f.width), whole(f.height)) });
            let read = SlideShape::read(shape.element, shape.local.clone(), shape.bounds(inherited));
            each(&shape, read, context.as_ref())
        })
        .collect())
}

/// EMU as a whole number, rounded half to even.
fn whole(value: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "a frame's EMU fit an i64")]
    let rounded = value.round_ties_even() as i64;
    rounded
}
