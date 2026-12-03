//! Owns: freezing a shape's local id on its first mutation (main's ruling 2026-12-02, "deck
//! identity": shapes are stamped on their first mutation, never on open) -- pptx-agent 0.1's
//! `write_stamp`: `p:cNvPr/a:extLst/a:ext[@uri]/pa:id/@val`, written as 0.1 wrote it (lxml's
//! `ns0` prefix declared on the stamp where the part declares none for pptx-agent's
//! namespace), so that the id the shape had when it was first changed is the id it keeps
//! however its part is reordered or renumbered after.
//!
//! Must not: draw an id (the stamp records the id the shape already has), read or write a
//! package, or be called by a read: only a deck edit stamps, through the session's commit.

use crate::ids::{stamp, tree_members, ShapeIndex, STAMP_URI};
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_xml::view::{child, children, local};
use ooxml_xml::{Attribute, Children, Element, NamespaceDecl, Node, QName};
use std::sync::Arc;

/// pptx-agent's own namespace, which its stamp is in.
pub const STAMP_NAMESPACE: &str = "https://github.com/uvrt/pptx-agent/2026/ids";
/// DrawingML's namespace, which `a:extLst` and `a:ext` are in.
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// The prefix lxml gives a namespace no ancestor declares (0.1's stamps carry it).
const UNDECLARED_PREFIX: &str = "ns0";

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
    let path = index.find(local)?.path.clone();
    let properties = properties_at(root, &path)?;
    if stamp(properties).is_some() {
        return None;
    }
    let with = stamp_on(root, properties, local);
    replaced(root, properties, &with)
}

/// The `p:cNvPr` of the shape at `path` (the addresses' index path) in `root`'s shape tree.
fn properties_at<'a>(root: &'a Element, path: &[usize]) -> Option<&'a Element> {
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
    let shape = shape?;
    let holder = HOLDERS.iter().find(|(tag, _)| *tag == local(shape))?.1;
    child(child(shape, holder)?, "cNvPr")
}

/// `properties` with the stamp `value` added: to its `a:extLst` (made, last, where it has
/// none), in an `a:ext` of the stamp's URI (made, last, where it has none).
fn stamp_on(root: &Element, properties: &Element, value: &str) -> Element {
    let (a_prefix, a_declared) = prefix_of(root, DRAWINGML).map_or((Some("a"), false), |p| (p, true));
    let a_name = |name: &str| Arc::new(QName::new(a_prefix, name, Some(DRAWINGML)));
    let a_decls = |declared: bool| -> Vec<NamespaceDecl> {
        if declared {
            Vec::new()
        } else {
            vec![declaration(a_prefix, DRAWINGML)]
        }
    };
    let (pa_prefix, pa_declared) =
        prefix_of(root, STAMP_NAMESPACE).map_or((Some(UNDECLARED_PREFIX), false), |p| (p, true));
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
            let existing = children(list, "ext").find(|e| ooxml_xml::view::attr(e, "uri") == Some(STAMP_URI));
            match existing {
                // an extension of the stamp's URI without a value: the value added to it
                Some(ext) => {
                    let with = appended(ext, Element::clone(&id));
                    replaced(list, ext, &with).unwrap_or_else(|| list.clone())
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
    match child(properties, "extLst") {
        Some(old) => replaced(properties, old, &list).unwrap_or_else(|| properties.clone()),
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

/// `element` with its descendant `target` (this very node) replaced by `with`; `None` where
/// `target` is not below it.
fn replaced(element: &Element, target: &Element, with: &Element) -> Option<Element> {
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
