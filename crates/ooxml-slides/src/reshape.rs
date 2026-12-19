//! Owns: a part's tree with one of its shapes changed ([`with_shape`]), or the element holding
//! it ([`with_parent`]: the shape tree, a group, an `mc:Choice`): the shape found by its
//! local id through the shape tree as the resolver reads it (an `mc:AlternateContent`
//! holding a member is one member), and the part's root rebuilt around its replacement,
//! every other node shared. A shape is addressed by its place ([`node_path`]), never by node
//! identity: the parser shares equal small subtrees.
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

/// The child-node places from `root` down to the shape at index `path` of its shape tree
/// (`p:cSld`, `p:spTree`, then each member's [`crate::ids::TreeMember::steps`]): where the
/// shape is, as a path of the tree. The parser shares equal small subtrees, so two shapes
/// of the same XML (duplicate ids) may be one node; a shape is told apart by this, never by
/// node identity.
#[must_use]
pub fn node_path(root: &Element, path: &[usize]) -> Option<Vec<usize>> {
    let (c, common) = placed_child(root, "cSld")?;
    let (t, mut container) = placed_child(common, "spTree")?;
    let mut reading = Compatibility::powerpoint().along([root, common]);
    let mut nodes = vec![c, t];
    for step in path {
        let member = tree_members(container, &reading)
            .into_iter()
            .find(|m| m.index == *step)?;
        nodes.extend(member.steps());
        container = member.element;
        reading = member.reading;
    }
    (!path.is_empty()).then_some(nodes)
}

/// The child-node places from `element` down through the first child element of each local
/// name of `names` in turn (as `ooxml_xml::view::child` finds them); `None` where one is
/// missing.
#[must_use]
pub fn child_path(element: &Element, names: &[&str]) -> Option<Vec<usize>> {
    let mut at = element;
    let mut nodes = Vec::with_capacity(names.len());
    for name in names {
        let (k, found) = placed_child(at, name)?;
        nodes.push(k);
        at = found;
    }
    Some(nodes)
}

/// The first child element of `parent` of local name `name`, with its place among the child
/// nodes.
fn placed_child<'a>(parent: &'a Element, name: &str) -> Option<(usize, &'a Element)> {
    parent
        .children()
        .iter()
        .enumerate()
        .find_map(|(k, n)| n.as_element().filter(|e| e.name().local() == name).map(|e| (k, &**e)))
}

/// The element at the child-node places `nodes` below `element` (`element` itself for none).
#[must_use]
pub fn element_at<'a>(element: &'a Element, nodes: &[usize]) -> Option<&'a Element> {
    nodes.iter().try_fold(element, |at, k| {
        at.children().get(*k).and_then(Node::as_element).map(|e| &**e)
    })
}

/// `element` with the element at the child-node places `nodes` below it replaced by `with`;
/// `None` where no element is there.
#[must_use]
pub fn replaced_at(element: &Element, nodes: &[usize], with: Element) -> Option<Element> {
    let Some((&k, below)) = nodes.split_first() else {
        return Some(with);
    };
    let found = element.children().get(k)?.as_element()?;
    let new = replaced_at(found, below, with)?;
    let spliced = element
        .children()
        .splice(k..k + 1, vec![Node::Element(Arc::new(new))])?;
    Some(element.with_children(spliced))
}

/// `root` with its shape `local` replaced by what `change` makes of it; `None` where the part
/// has no such shape, or `change` makes nothing.
pub fn with_shape(root: &Element, local: &str, change: impl FnOnce(&Element) -> Option<Element>) -> Option<Element> {
    let index = ShapeIndex::of_part(root);
    let nodes = node_path(root, &index.find(local)?.path)?;
    let new = change(element_at(root, &nodes)?)?;
    replaced_at(root, &nodes, new)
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
    let nodes = node_path(root, &index.find(local)?.path)?;
    let (&place, above) = nodes.split_last()?;
    let new = change(element_at(root, above)?, place)?;
    replaced_at(root, above, new)
}

#[cfg(test)]
mod tests;
