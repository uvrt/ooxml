//! Owns: where a shape is on its slide, as pptx-agent 0.1 reads it for an edit: its frame
//! carried through every enclosing group's child space ([`slide_bounds`], 0.1's
//! `slide_bounds`), how many slide EMU one unit of its own space is ([`parent_scale`]), a
//! point of its parent's space on the slide and back ([`to_slide`], [`to_container`]); and
//! which element of a shape holds its transform ([`transform_of`]: a shape's, picture's or
//! connector's `spPr/a:xfrm`, a group's `grpSpPr/a:xfrm`, a graphic frame's `p:xfrm`).
//!
//! Must not: change a transform (`ooxml_drawingml::transform`) or turn a frame by its
//! rotation (the layout's `Placement::drawn_bounds`).

use crate::read::sheet::Frame;
use ooxml_drawingml::connectors::Point;
use ooxml_drawingml::transform::of_properties;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_xml::owned::Owned;
use ooxml_xml::Name;

/// A graphic frame's children, in order (`p:graphicFrame`).
const GRAPHIC_FRAME: ooxml_xml::owned::Order = &[&["nvGraphicFramePr"], &["xfrm"], &["graphic"], &["extLst"]];

/// The element holding `shape`'s transform, made where it has none; `None` for an element
/// that has no transform of its own (a shape without properties).
pub(crate) fn transform_of<'s>(shape: &'s mut Owned, a: &Name) -> Option<&'s mut Owned> {
    match shape.local() {
        "graphicFrame" => {
            let like = shape.name().clone();
            Some(shape.sub(&like, "xfrm", Some(GRAPHIC_FRAME)))
        }
        "grpSp" => Some(of_properties(shape.child("grpSpPr")?, a)),
        _ => Some(of_properties(shape.child("spPr")?, a)),
    }
}

/// The shape's frame on the slide (0.1's `slide_bounds`): its own (or, a placeholder's, its
/// chain's) carried out through each enclosing group's child space, its rotation and flips
/// and its groups' not applied; whole EMU, rounded half to even.
pub(crate) fn slide_bounds(placement: &Placement) -> Option<Frame> {
    let frame = placement.frame.as_ref()?;
    let (mut x, mut y) = (frame.x, frame.y);
    let (mut cx, mut cy) = (frame.width, frame.height);
    for (group, child_space) in placement.groups.iter().rev() {
        let space = child_space.as_ref().unwrap_or(group);
        let (sx, sy) = (ratio(group.width, space.width), ratio(group.height, space.height));
        (x, y) = (group.x + (x - space.x) * sx, group.y + (y - space.y) * sy);
        (cx, cy) = (cx * sx, cy * sy);
    }
    Some((whole(x), whole(y), whole(cx), whole(cy)))
}

/// Slide EMU per unit of the shape's own space, through all its groups (0.1's
/// `_parent_scale`): a group whose child extent is zero scales nothing.
pub(crate) fn parent_scale(placement: &Placement) -> (f64, f64) {
    let (mut sx, mut sy) = (1.0, 1.0);
    for (group, child_space) in &placement.groups {
        if let Some(space) = child_space {
            if space.width != 0.0 {
                sx *= group.width / space.width;
            }
            if space.height != 0.0 {
                sy *= group.height / space.height;
            }
        }
    }
    (if sx == 0.0 { 1.0 } else { sx }, if sy == 0.0 { 1.0 } else { sy })
}

/// A point of a member's parent space on the slide: through each enclosing group's child
/// space onto its frame, innermost first, its flips and rotation not applied (0.1's
/// `container_to_slide`).
pub(crate) fn to_slide(placement: &Placement, (mut x, mut y): Point) -> Point {
    for (group, child_space) in placement.groups.iter().rev() {
        let space = child_space.as_ref().unwrap_or(group);
        let (sx, sy) = (ratio(group.width, space.width), ratio(group.height, space.height));
        (x, y) = (group.x + (x - space.x) * sx, group.y + (y - space.y) * sy);
    }
    (x, y)
}

/// A point of the slide in a member's parent space: [`to_slide`] undone, outermost group
/// first (0.1's `slide_to_container`).
pub(crate) fn to_container(placement: &Placement, (mut x, mut y): Point) -> Point {
    for (group, child_space) in &placement.groups {
        let space = child_space.as_ref().unwrap_or(group);
        let (sx, sy) = (ratio(group.width, space.width), ratio(group.height, space.height));
        let (sx, sy) = (if sx == 0.0 { 1.0 } else { sx }, if sy == 0.0 { 1.0 } else { sy });
        (x, y) = (space.x + (x - group.x) / sx, space.y + (y - group.y) / sy);
    }
    (x, y)
}

/// `outer` over `inner`, 1 where `inner` is zero.
fn ratio(outer: f64, inner: f64) -> f64 {
    if inner == 0.0 {
        1.0
    } else {
        outer / inner
    }
}

/// Python's `round` of a float to an integer: half to even.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn whole(value: f64) -> i64 {
    value.round_ties_even() as i64
}
