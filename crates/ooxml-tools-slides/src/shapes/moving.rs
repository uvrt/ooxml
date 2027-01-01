//! Owns: a shape moved and sized as pptx-agent 0.1 moves and sizes one, what `ppt_set_shape`
//! and `ppt_arrange` share: where it is placed ([`placement`]) and what it draws on the slide
//! ([`drawn_box`], 0.1's `drawn_bounds`: a table by its rows as drawn); its frame offset in
//! its parent's space ([`offset_by`], the `left` and `top` setters) or moved by slide EMU
//! through its groups' scale ([`move_by`], `move_by(space="slide")`); its frame sized, a
//! table's columns or rows spread over the new size ([`sized`], the `width` and `height`
//! setters); each setter followed, as 0.1 follows it, by what follows a change of its frame
//! ([`followed`], `_after_geometry_change`): its groups fitted again and every connector
//! glued to it routed again.
//!
//! Must not: decide where a shape goes (the tools), check the deck or commit.

use super::frames::{parent_scale, transform_of, whole};
use super::glued::{refit_groups, reroute};
use crate::checks::Measuring;
use crate::edit::Working;
use crate::looks::wear::corner_again;
use crate::read::geometry::table_grid;
use crate::read::sheet::Frame;
use crate::text::Found;
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::table_grid::{rescale, Axis};
use ooxml_drawingml::transform::{set_extent, set_offset};
use ooxml_fonts::OfficeTables;
use ooxml_slides::Deck;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::ToolError;
use std::sync::Arc;

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:moving";

/// Where the shape `found` of `deck` is placed; `None` where the deck has it not.
pub(crate) fn placement(deck: &Deck, office: &Arc<OfficeTables>, found: &Found) -> Option<Placement> {
    let path = deck.shape_index(&found.part).ok()?.find(&found.local)?.path.clone();
    SheetContext::new(deck, office, &found.part).ok()??.placement(&path)
}

/// The shape's index path, as the edit has left its part.
///
/// # Errors
/// As [`Working::tree`]; a shape the part no longer has, as an internal error.
pub(crate) fn path_of(working: &mut Working, found: &Found) -> Result<Vec<usize>, ToolError> {
    let tree = working.tree(&found.part)?;
    let index = working.index(&tree);
    index
        .find(&found.local)
        .map(|e| e.path.clone())
        .ok_or_else(|| ToolError::internal(format!("{}.{} went missing", found.sheet, found.local), WHERE))
}

/// What the shape draws on its slide as the edit has left the deck, whole EMU (0.1's
/// `drawn_bounds`: its turned frame, a connector's route; a table's rows as drawn, their
/// text fitted at `clock`), and where it is placed; `None` where it has no frame.
///
/// # Errors
/// As [`Working::deck_now`]; the package's, as an internal error.
pub(crate) fn drawn_box(
    working: &Working,
    found: &Found,
    measuring: Measuring<'_>,
) -> Result<Option<(Frame, Placement)>, ToolError> {
    let deck = working.deck_now()?;
    let Some(placement) = placement(&deck, working.office(), found) else {
        return Ok(None);
    };
    let Some(path) = deck
        .shape_index(&found.part)
        .ok()
        .and_then(|i| i.find(&found.local).map(|e| e.path.clone()))
    else {
        return Ok(None);
    };
    let grid =
        table_grid(&deck, &found.part, &path, measuring).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    Ok(placement
        .drawn_bounds(grid)
        .map(|(x, y, w, h)| ((whole(x), whole(y), whole(w), whole(h)), placement)))
}

/// The shape's frame offset by `dx`, `dy` slide EMU (0.1's `move_by(space="slide")`: each
/// carried into its parent's space by its groups' scale, rounded half to even), `placement`
/// where it is now; `inherited` the frame a placeholder takes where it states none.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn move_by(
    working: &mut Working,
    found: &Found,
    placement: &Placement,
    (dx, dy): (i64, i64),
    inherited: &Transform,
) -> Result<(), ToolError> {
    let (sx, sy) = parent_scale(placement);
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    let (dx, dy) = (whole(dx as f64 / sx), whole(dy as f64 / sy));
    offset_by(working, found, placement, (dx, dy), inherited)
}

/// The shape's frame offset by `dx`, `dy` in its parent's space (0.1's `left` and `top`
/// setters, each from where it is: `placement`'s frame), each followed by what follows a
/// change of its frame ([`followed`], as each setter is in 0.1, whether or not it moved).
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn offset_by(
    working: &mut Working,
    found: &Found,
    placement: &Placement,
    (dx, dy): (i64, i64),
    inherited: &Transform,
) -> Result<(), ToolError> {
    let frame = placement.frame.as_ref();
    let own = |pick: fn(&ooxml_drawingml::source::Xfrm) -> f64| frame.map_or(0, |f| whole(pick(f)));
    let (x, y) = (own(|f| f.x) + dx, own(|f| f.y) + dy);
    for (x, y) in [(Some(x), None), (None, Some(y))] {
        super::change_shape(working, &found.part, &found.local, |shape, a| {
            set_offset(transform_of(shape, a)?, a, x, y, inherited);
            Some(())
        })?;
        followed(working, found, true)?;
    }
    Ok(())
}

/// The shape's frame given `total` EMU along `axis` (its width for columns, its height for
/// rows), what follows a change of its frame ([`followed`]), the corners looks gave it or its members as
/// many points as before, then a table's columns or rows
/// spread over it in proportion (0.1's `width` and `height` setters, `_rescale_table`): a
/// table's header row's height before and after, where its rows changed.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn sized(
    working: &mut Working,
    found: &Found,
    axis: Axis,
    total: i64,
    inherited: &Transform,
) -> Result<Option<(i64, i64)>, ToolError> {
    let (cx, cy) = match axis {
        Axis::Columns => (Some(total), None),
        Axis::Rows => (None, Some(total)),
    };
    super::change_shape(working, &found.part, &found.local, |shape, a| {
        set_extent(transform_of(shape, a)?, a, cx, cy, inherited);
        Some(())
    })?;
    followed(working, found, true)?;
    corner_again(working, &found.part, &found.local)?;
    let mut rows = None;
    super::change_shape(working, &found.part, &found.local, |shape, _| {
        let table = shape.child("graphic")?.child("graphicData")?.child("tbl")?;
        let (before, after) = rescale(table, axis, total)?;
        if before != after {
            rows = before.first().copied().zip(after.first().copied());
        }
        Some(())
    })?;
    Ok(rows.filter(|_| axis == Axis::Rows))
}

/// What follows a change of the shape's frame (0.1's `_after_geometry_change`): where `framed`
/// (it moved or was sized), its groups fitted again; then every connector glued to it routed
/// again.
///
/// # Errors
/// As [`Working::tree`] and [`Working::deck_now`].
pub(crate) fn followed(working: &mut Working, found: &Found, framed: bool) -> Result<(), ToolError> {
    let path = path_of(working, found)?;
    if framed {
        refit_groups(working, &found.part, &path)?;
    }
    reroute(working, &found.part, &found.sheet, &path)
}
