//! Owns: a part's tree with one of its shapes changed ([`with_shape`]), or the element holding
//! it ([`with_parent`]: the shape tree, a group, an `mc:Choice`): the shape found by its
//! local id through the shape tree as the resolver reads it (an `mc:AlternateContent`
//! holding a member is one member), and the part's root rebuilt around its replacement,
//! every other node shared.
//!
//! Must not: decide what a change writes (the caller's), or read or write a package.

use crate::ids::{tree_members, ShapeIndex};
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_xml::view::child;
use ooxml_xml::{Element, Node};
use std::sync::Arc;

/// The shape at index `path` of `root`'s shape tree.
#[must_use]
pub fn shape_at<'a>(root: &'a Element, path: &[usize]) -> Option<&'a Element> {
    let common = child(root, "cSld");
    let mut reading = Compatibility::powerpoint().along([Some(root), common].into_iter().flatten());
    let mut container = common.and_then(|c| child(c, "spTree"))?;
    let mut shape = None;
    for step in path {
        let member = tree_members(container, &reading)
            .into_iter()
            .find(|m| m.index == *step)?;
        container = member.element;
        reading = member.reading;
        shape = Some(member.element);
    }
    shape
}

/// `root` with its shape `local` replaced by what `change` makes of it; `None` where the part
/// has no such shape, or `change` makes nothing.
pub fn with_shape(root: &Element, local: &str, change: impl FnOnce(&Element) -> Option<Element>) -> Option<Element> {
    let index = ShapeIndex::of_part(root);
    let shape = shape_at(root, &index.find(local)?.path)?;
    let new = change(shape)?;
    replaced(root, shape, &new)
}

/// `root` with the element directly holding its shape `local` replaced by what `change` makes
/// of it, handed that element and the place of the shape among its children; `None` where
/// the part has no such shape, or `change` makes nothing.
pub fn with_parent(
    root: &Element,
    local: &str,
    change: impl FnOnce(&Element, usize) -> Option<Element>,
) -> Option<Element> {
    let index = ShapeIndex::of_part(root);
    let shape = shape_at(root, &index.find(local)?.path)?;
    let parent = parent_of(root, shape)?;
    let place = parent
        .children()
        .iter()
        .position(|n| n.as_element().is_some_and(|e| std::ptr::eq(&**e, shape)))?;
    let new = change(parent, place)?;
    replaced(root, parent, &new)
}

/// The element directly holding `target` (this very node) below `element`.
fn parent_of<'a>(element: &'a Element, target: &Element) -> Option<&'a Element> {
    element.child_elements().find_map(|child| {
        if std::ptr::eq(&**child, target) {
            Some(element)
        } else {
            parent_of(child, target)
        }
    })
}

/// `element` with its descendant `target` (this very node) replaced by `with`; `None` where
/// `target` is not below it.
pub(crate) fn replaced(element: &Element, target: &Element, with: &Element) -> Option<Element> {
    for (at, node) in element.children().iter().enumerate() {
        let Some(found) = node.as_element() else {
            continue;
        };
        let new = if std::ptr::eq(&**found, target) {
            Some(with.clone())
        } else {
            replaced(found, target, with)
        };
        if let Some(new) = new {
            let spliced = element
                .children()
                .splice(at..at + 1, vec![Node::Element(Arc::new(new))])?;
            return Some(element.with_children(spliced));
        }
    }
    None
}

#[cfg(test)]
mod tests;
