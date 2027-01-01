//! Owns: a shape's text measured in a deck edit, as the edit has left it ([`laid`]); its size
//! set there, a frame it inherits made its own ([`set_width`], [`set_height`]); and the
//! least height it fits at (0.1's `_converged_height`, [`converged_height`]): the shape's
//! height set and its text laid out again until the height settles, else the interval
//! halved to half a point.
//!
//! Must not: lay text out (ooxml-slides-layout's), or say what a reply carries (the tool's).

use super::change_properties;
use crate::checks::shape_lines;
use crate::checks::Measuring;
use crate::edit::Working;
use crate::looks::wear::corner_again;
use crate::text::Found;
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::transform::{of_properties, set_extent};
use ooxml_fonts::OfficeTables;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, ShapeIndex, Sheet};
use ooxml_slides_layout::checks::lines::LaidLines;
use ooxml_slides_layout::checks::FitFacts;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::ToolError;
use ooxml_tools::{Refusal, WayOut};
use ooxml_xml::view::{attr, child};
use serde_json::Value;
use std::sync::Arc;

/// How many times a height is taken from the last fit before the interval is halved.
const ROUNDS: usize = 4;
/// How close the halving comes, EMU: half a point.
const PRECISION: i64 = 6_350;
/// The least height an interval is grown from when no height tried fits, EMU: a point.
const GROW_FROM: i64 = 12_700;
/// How many times that height is doubled before it is taken as it is.
const DOUBLINGS: usize = 12;

/// The shape a fit is found for: where it is, and the frame it is drawn with where it has
/// none of its own (a placeholder's, along its chain).
pub(crate) struct Fitted<'a> {
    /// Its part.
    pub part: &'a str,
    /// Its local id.
    pub local: &'a str,
    /// Its address (`256.3`), which measuring finds it by.
    pub address: &'a str,
    /// The frame it inherits.
    pub inherited: Transform,
    /// How its text is measured: the moment a date field shows, the font folders.
    pub measuring: Measuring<'a>,
}

/// The shape's text as the edit has left it, laid out: its fit and lines; `None` where it
/// is on no slide or has no body laid out.
///
/// # Errors
/// As [`Working::deck_now`].
pub(crate) fn laid(working: &Working, shape: &Fitted<'_>) -> Result<Option<(FitFacts, LaidLines)>, ToolError> {
    Ok(shape_lines(&working.deck_now()?, shape.address, shape.measuring))
}

/// The shape `local` of `part` made `width` EMU wide, its frame made from `inherited` where
/// it has none of its own (0.1's `width` setter).
///
/// # Errors
/// As [`change_properties`].
pub(crate) fn set_width(
    working: &mut Working,
    part: &str,
    local: &str,
    width: i64,
    inherited: &Transform,
) -> Result<(), ToolError> {
    change_properties(working, part, local, |properties, a| {
        set_extent(of_properties(properties, a), a, Some(width), None, inherited);
    })
}

/// The height the shape `found` states for itself as the edit has left it (`a:ext@cy`);
/// `None` where it states none.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn stored_height(working: &mut Working, found: &Found) -> Result<Option<i64>, ToolError> {
    let tree = working.tree(&found.part)?;
    let index = ShapeIndex::of_part(tree.root());
    let height = index
        .find(&found.local)
        .and_then(|entry| shape_at(tree.root(), &entry.path))
        .and_then(|shape| child(shape, "spPr"))
        .and_then(|properties| child(properties, "xfrm"))
        .and_then(|transform| child(transform, "ext"))
        .and_then(|extent| attr(extent, "cy"))
        .and_then(|cy| cy.trim().parse().ok());
    Ok(height)
}

/// The frame the shape `local` of `part` is drawn with, EMU, as resolved (a placeholder's
/// along its chain where it states none); all zero where it cannot be resolved.
#[must_use]
pub(crate) fn inherited_frame(deck: &Deck, office: &Arc<OfficeTables>, part: &str, local: &str) -> Transform {
    resolved_frame(deck, office, part, local).unwrap_or_default()
}

/// The frame the shape `local` of `part` is drawn with in its parent's space, EMU, as
/// resolved (a placeholder's along its chain where it states none: 0.1's `bounds`); `None`
/// where it cannot be resolved.
#[must_use]
pub(crate) fn resolved_frame(deck: &Deck, office: &Arc<OfficeTables>, part: &str, local: &str) -> Option<Transform> {
    let whole = |value: f64| -> i64 {
        #[allow(clippy::cast_possible_truncation, reason = "a frame's EMU fit an i64")]
        let rounded = value.round_ties_even() as i64;
        rounded
    };
    let path = deck.shape_index(part).ok()?.find(local)?.path.clone();
    let context = SheetContext::new(deck, office, part).ok()??;
    let t = context.shape(&path)?.transform;
    Some(Transform {
        x: whole(t.offset_x),
        y: whole(t.offset_y),
        cx: whole(t.extent_width),
        cy: whole(t.extent_height),
        ..Transform::default()
    })
}

/// 0.1's refusal of measuring on a layout or a master: it has no slide to be measured on.
#[must_use]
pub(crate) fn not_a_slide(sheet: &Sheet) -> ToolError {
    let kind = if matches!(sheet, Sheet::Master(_)) {
        "master"
    } else {
        "layout"
    };
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{sheet} is a {kind}, not a slide: it has no position in the slide list"),
        WayOut::one(Value::from("slide")),
    )
}

/// The shape's height set to `height`, EMU; the corner a look gave it stays as many points.
///
/// # Errors
/// As [`change_properties`].
pub(crate) fn set_height(working: &mut Working, shape: &Fitted<'_>, height: i64) -> Result<(), ToolError> {
    change_properties(working, shape.part, shape.local, |properties, a| {
        set_extent(of_properties(properties, a), a, None, Some(height), &shape.inherited);
    })?;
    corner_again(working, shape.part, shape.local)
}

/// The least height at which the shape's text fits (`needed <= available`), and the shape
/// left at it (0.1's `_converged_height`). A rectangle's is the first fit's at once; a
/// geometry whose text area depends on its height (an ellipse's grows with it, a chevron's
/// narrows) is grown to the fit's height again until that stops changing, and where it does
/// not settle the least fitting height is found by halving.
///
/// A shape whose text needs nothing keeps `start` (0.1 halved it to under half a point).
///
/// # Errors
/// As [`laid`] and [`set_height`].
pub(crate) fn converged_height(working: &mut Working, shape: &Fitted<'_>, start: i64) -> Result<i64, ToolError> {
    // the text laid out as it inherits from the layout, master and theme (its fonts)
    working.reads_shape(shape.part, shape.local);
    working.reads_design(shape.part);
    let fits_at = |working: &mut Working, height: i64| -> Result<(bool, Fit), ToolError> {
        set_height(working, shape, height)?;
        let fit = laid(working, shape)?.map_or(
            Fit {
                needed: 0,
                available: height,
            },
            |(facts, _)| Fit {
                needed: facts.needed,
                available: facts.available,
            },
        );
        Ok((fit.needed <= fit.available, fit))
    };
    let (ok, mut fit) = fits_at(working, start)?;
    if fit.needed == 0 {
        set_height(working, shape, start)?;
        return Ok(start);
    }
    let (mut low, mut high) = if ok { (None, Some(start)) } else { (Some(start), None) };
    let mut size = fit.height_for(start);
    for _ in 0..ROUNDS {
        if size <= 0 || low.is_some_and(|l| size <= l) || high.is_some_and(|h| size >= h) {
            break;
        }
        let (ok, now) = fits_at(working, size)?;
        fit = now;
        if ok {
            high = Some(size);
            let next = fit.height_for(size);
            if size - next <= 2 {
                return Ok(size);
            }
            size = next;
        } else {
            low = Some(size);
            size = fit.height_for(size);
        }
    }
    let mut high = match high {
        Some(high) => high,
        None => {
            let mut grow = low.unwrap_or(0).max(GROW_FROM);
            let mut found = None;
            for _ in 0..DOUBLINGS {
                grow *= 2;
                if fits_at(working, grow)?.0 {
                    found = Some(grow);
                    break;
                }
            }
            match found {
                Some(found) => found,
                None => return Ok(grow),
            }
        }
    };
    let mut low = low.unwrap_or(0);
    while high - low > PRECISION {
        let middle = (low + high) / 2;
        if fits_at(working, middle)?.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    set_height(working, shape, high)?;
    Ok(high)
}

/// What a fit needs and has, EMU.
struct Fit {
    needed: i64,
    available: i64,
}

impl Fit {
    /// The height the text needs, from this fit taken at `height` (0.1's `_height_for`): as
    /// much more as it needs; a geometry whose text area is a share of the shape grown in
    /// proportion.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    fn height_for(&self, height: i64) -> i64 {
        if self.needed == 0 {
            return height;
        }
        if self.available <= 0 || self.available == height {
            return height + self.needed - self.available;
        }
        // (exact in f64: a deck's EMU products are far below 2^53)
        ((height * self.needed) as f64 / self.available as f64).round_ties_even() as i64
    }
}
