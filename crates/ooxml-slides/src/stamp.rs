//! Owns: freezing a shape's local id on its first mutation (main's ruling 2026-12-02, "deck
//! identity": shapes are stamped on their first mutation, never on open) -- pptx-agent 0.1's
//! `write_stamp`: `p:cNvPr/a:extLst/a:ext[@uri]/pa:id/@val`, as 0.1 wrote it (its prefix
//! [`STAMP_PREFIX`], declared on the stamp, where the part declares none for pptx-agent's
//! namespace), so that the id the shape had when it was first changed is the id it keeps
//! however its part is reordered or renumbered after.
//!
//! Must not: draw an id (the stamp records the id the shape already has), read or write a
//! package, or be called by a read: only a deck edit stamps, through the session's commit.

use crate::ids::{stamp, ShapeIndex, STAMP_URI};
use crate::reshape::{element_at, node_path, replaced_at};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Attribute, Children, Element, NamespaceDecl, Node, QName};
use std::sync::Arc;

/// pptx-agent's own namespace, which its stamp is in.
pub const STAMP_NAMESPACE: &str = "https://github.com/uvrt/pptx-agent/2026/ids";
/// DrawingML's namespace, which `a:extLst` and `a:ext` are in.
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// The prefix a stamp declares for pptx-agent's namespace where the part declares none (a
/// new shape's too): one fixed prefix. 0.1's lxml made one up (`ns0`, `ns1`, ... counted per
/// document it held); a prefix means nothing to a reader, so that is not copied (main
/// 2026-12-04).
pub const STAMP_PREFIX: &str = "pa";

/// The shapes holding `p:cNvPr`, with the element that holds it.
const HOLDERS: [(&str, &str); 5] = [
    ("sp", "nvSpPr"),
    ("pic", "nvPicPr"),
    ("cxnSp", "nvCxnSpPr"),
    ("grpSp", "nvGrpSpPr"),
    ("graphicFrame", "nvGraphicFramePr"),
];

/// `root` (a slide's, layout's or master's part) with the shape whose local id is `local`
/// stamped with it; `None` where the part has no such shape, the shape has no `p:cNvPr`,
/// or it is stamped already (re-stamping is a no-op, as 0.1's).
#[must_use]
pub fn stamped(root: &Element, local: &str) -> Option<Element> {
    let index = ShapeIndex::of_part(root);
    let nodes = node_path(root, &index.find(local)?.path)?;
    let with = stamped_shape(root, element_at(root, &nodes)?, local)?;
    replaced_at(root, &nodes, with)
}

/// `shape` of the part `root` stamped with its local id `local`; `None` as [`stamped`].
#[must_use]
pub fn stamped_shape(root: &Element, shape: &Element, local: &str) -> Option<Element> {
    let place = properties_place(shape)?;
    let properties = element_at(shape, &place)?;
    if stamp(properties).is_some() {
        return None;
    }
    replaced_at(shape, &place, stamp_on(root, properties, local))
}

/// Whether `after`, put in the place of the stamped shape `before`, leaves its part's
/// [`ShapeIndex`] as it was: one shape still, of the same stamp and `p:cNvPr@id`, a group's
/// members as they were.
#[must_use]
pub fn identity_kept(before: &Element, after: &Element) -> bool {
    let identity = |shape: &Element| {
        let properties = element_at(shape, &properties_place(shape)?)?;
        Some((stamp(properties)?.to_owned(), attr(properties, "id").map(str::to_owned)))
    };
    let own = |e: &&Arc<Element>| matches!(local(e), "nvGrpSpPr" | "grpSpPr");
    let members =
        |group: &Element| -> Vec<Arc<Element>> { group.child_elements().filter(|e| !own(e)).cloned().collect() };
    local(before) == local(after)
        && identity(before).is_some_and(|had| identity(after) == Some(had))
        && (local(before) != "grpSp" || members(before) == members(after))
}

/// The `p:cNvPr` of the shape at `path` (the addresses' index path) in `root`'s shape tree.
pub(crate) fn properties_at<'a>(root: &'a Element, path: &[usize]) -> Option<&'a Element> {
    element_at(root, &properties_nodes(root, path)?)
}

/// The child-node places from `root` down to the `p:cNvPr` of the shape at `path` (the
/// addresses' index path) in its shape tree.
pub(crate) fn properties_nodes(root: &Element, path: &[usize]) -> Option<Vec<usize>> {
    let mut nodes = node_path(root, path)?;
    nodes.extend(properties_place(element_at(root, &nodes)?)?);
    Some(nodes)
}

/// The child-node places from a shape down to its `p:cNvPr` ([`properties_of`]).
pub(crate) fn properties_place(shape: &Element) -> Option<[usize; 2]> {
    let holder = HOLDERS.iter().find(|(tag, _)| *tag == local(shape))?.1;
    let (h, holding) = placed(shape, holder)?;
    let (p, _) = placed(holding, "cNvPr")?;
    Some([h, p])
}

/// The first child element of `parent` that `name` names (by local name) and its place among
/// the child nodes.
fn placed<'a>(parent: &'a Element, name: &str) -> Option<(usize, &'a Element)> {
    placed_where(parent, |e| local(e) == name)
}

/// The first child element of `parent` that `wanted` takes and its place among the child
/// nodes.
fn placed_where(parent: &Element, wanted: impl Fn(&Element) -> bool) -> Option<(usize, &Element)> {
    parent
        .children()
        .iter()
        .enumerate()
        .find_map(|(k, n)| n.as_element().filter(|e| wanted(e)).map(|e| (k, &**e)))
}

/// A shape's `p:cNvPr` (a `p:sp`, `p:pic`, `p:cxnSp`, `p:grpSp` or `p:graphicFrame`).
#[must_use]
pub fn properties_of(shape: &Element) -> Option<&Element> {
    let holder = HOLDERS.iter().find(|(tag, _)| *tag == local(shape))?.1;
    child(child(shape, holder)?, "cNvPr")
}

pub(crate) fn stamp_on(root: &Element, properties: &Element, value: &str) -> Element {
    let (a_prefix, a_declared) = prefix_of(root, DRAWINGML).map_or((Some("a"), false), |p| (p, true));
    let a_name = |name: &str| Arc::new(QName::new(a_prefix, name, Some(DRAWINGML)));
    let a_decls = |declared: bool| -> Vec<NamespaceDecl> {
        if declared {
            Vec::new()
        } else {
            vec![declaration(a_prefix, DRAWINGML)]
        }
    };
    let (pa_prefix, pa_declared) = prefix_of(root, STAMP_NAMESPACE).map_or((Some(STAMP_PREFIX), false), |p| (p, true));
    let id = Element::new(
        Arc::new(QName::new(pa_prefix, "id", Some(STAMP_NAMESPACE))),
        if pa_declared {
            Vec::new()
        } else {
            vec![declaration(pa_prefix, STAMP_NAMESPACE)]
        },
        vec![Attribute {
            name: Arc::new(QName::new(None, "val", None)),
            value: Arc::from(value),
        }],
        Vec::new(),
    );
    let new_ext = || {
        Element::new(
            a_name("ext"),
            Vec::new(),
            vec![Attribute {
                name: Arc::new(QName::new(None, "uri", None)),
                value: Arc::from(STAMP_URI),
            }],
            vec![Node::Element(Arc::new(id.clone()))],
        )
    };
    let list = match child(properties, "extLst") {
        Some(list) => {
            let existing = placed_where(list, |e| {
                local(e) == "ext" && ooxml_xml::view::attr(e, "uri") == Some(STAMP_URI)
            });
            match existing {
                // an extension of the stamp's URI without a value: the value added to it
                Some((k, ext)) => {
                    let with = appended(ext, Element::clone(&id));
                    replaced_at(list, &[k], with).unwrap_or_else(|| list.clone())
                }
                None => appended(list, new_ext()),
            }
        }
        None => Element::new(
            a_name("extLst"),
            a_decls(a_declared),
            Vec::new(),
            vec![Node::Element(Arc::new(new_ext()))],
        ),
    };
    match placed(properties, "extLst") {
        Some((k, _)) => replaced_at(properties, &[k], list).unwrap_or_else(|| properties.clone()),
        None => appended(properties, list),
    }
}

/// The prefix `root` declares for `uri` (`None` within: the default namespace).
fn prefix_of<'a>(root: &'a Element, uri: &str) -> Option<Option<&'a str>> {
    root.namespaces()
        .iter()
        .find(|d| &*d.uri == uri)
        .map(|d| d.prefix.as_deref())
}

/// The declaration of `prefix` (`None`: the default) for `uri`.
fn declaration(prefix: Option<&str>, uri: &str) -> NamespaceDecl {
    NamespaceDecl {
        prefix: prefix.map(Arc::from),
        uri: Arc::from(uri),
    }
}

/// `parent` with `last` appended.
fn appended(parent: &Element, last: Element) -> Element {
    let mut nodes = parent.children().to_vec();
    nodes.push(Node::Element(Arc::new(last)));
    parent.with_children(Children::from_vec(nodes))
}

#[cfg(test)]
mod tests;
