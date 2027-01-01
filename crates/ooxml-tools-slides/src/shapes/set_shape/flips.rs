//! Owns: a shape mirrored by `ppt_set_shape`: `flip`, which says both directions, and `flip_h` and `flip_v`
//! of the calls before it, each of which leaves the other as it is.
//!
//! Must not: turn a shape, or route a connector again.

use super::super::frames::transform_of;
use super::Item;
use crate::args::Flip;
use crate::edit::Working;
use crate::targets::ItemOf;
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::transform::set_flip;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{Refusal, ToolError};
use ooxml_xml::view::{attr, child, local};

impl Item<'_> {
    /// The item's flips; whether they changed the shape, `judged` told of each.
    ///
    /// # Errors
    /// `flip` beside `flip_h` or `flip_v`.
    pub(super) fn mirrored(
        &self,
        working: &mut Working,
        judged: &mut Judged,
        inherited: &Transform,
    ) -> Result<bool, ToolError> {
        let item = self.item;
        let wanted = match item.flip {
            None => [("flip_h", item.flip_h), ("flip_v", item.flip_v)],
            Some(_) if item.flip_h.is_some() || item.flip_v.is_some() => {
                let way_out = self.of().again(|item| {
                    item.remove("flip_h");
                    item.remove("flip_v");
                });
                let message = "give flip alone: it says both directions, as flip_h and flip_v did one each";
                let at = format!("{}.flip", self.field);
                return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at));
            }
            Some(flip) => [
                ("flip", Some(matches!(flip, Flip::Horizontal | Flip::Both))),
                ("flip", Some(matches!(flip, Flip::Vertical | Flip::Both))),
            ],
        };
        let mut any = false;
        for (horizontal, (name, wanted)) in [true, false].into_iter().zip(wanted) {
            let Some(on) = wanted else { continue };
            let changes = self.flipped(working, horizontal)? != on;
            judged.note(&self.address, name, changes);
            if changes {
                self.change(working, |shape, a| {
                    set_flip(transform_of(shape, a)?, a, horizontal, on, inherited);
                    Some(())
                })?;
                any = true;
            }
        }
        Ok(any)
    }

    /// The call the item is of.
    pub(super) fn of(&self) -> ItemOf<'_> {
        ItemOf {
            tool: self.call.tool,
            arguments: self.call.arguments,
            index: self.index,
        }
    }

    /// Whether the shape is flipped as the edit has left it.
    fn flipped(&self, working: &mut Working, horizontal: bool) -> Result<bool, ToolError> {
        let tree = working.tree(&self.found.part)?;
        let transform = self.element(tree.root()).and_then(|shape| match local(shape) {
            "graphicFrame" => child(shape, "xfrm"),
            "grpSp" => child(shape, "grpSpPr").and_then(|p| child(p, "xfrm")),
            _ => child(shape, "spPr").and_then(|p| child(p, "xfrm")),
        });
        Ok(transform.is_some_and(|t| {
            let name = if horizontal { "flipH" } else { "flipV" };
            matches!(attr(t, name), Some("1" | "true"))
        }))
    }
}
