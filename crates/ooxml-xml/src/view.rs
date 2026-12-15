//! Owns: what generated typed views (design ADR-005) call to read and build elements --
//! children and attributes found by **local name**, whatever the namespace (as the Python
//! readers find them, so a strict-namespace part reads as a transitional one); numbers taken
//! from attribute values as Python's `float()` takes them; and a child inserted at the place
//! a schema sequence ranks it.
//!
//! Must not: know any OOXML name or namespace (a view passes them in), or decide what a value
//! means beyond its lexical form.

use crate::{Children, Element, Node};
use ooxml_base::pystr::py_float;
use std::sync::Arc;

/// An element's local name.
pub fn local(element: &Element) -> &str {
    element.name().local()
}

/// Every child element, in order (text, comments and processing instructions skipped).
pub fn elements(element: &Element) -> impl Iterator<Item = &Element> {
    element.child_elements().map(|e| &**e)
}

/// Every child element with local name `name`, in order.
pub fn children<'a>(element: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    elements(element).filter(move |e| local(e) == name)
}

/// The first child element with local name `name`.
pub fn child<'a>(element: &'a Element, name: &str) -> Option<&'a Element> {
    elements(element).find(|e| local(e) == name)
}

/// An attribute by local name: one without a namespace first, then the first in document
/// order whose local name is `name` (ElementTree's `get`, then a scan).
pub fn attr<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    let attributes = element.attributes();
    attributes
        .iter()
        .find(|a| a.name.namespace().is_none() && a.name.local() == name)
        .or_else(|| attributes.iter().find(|a| a.name.local() == name))
        .map(|a| &*a.value)
}

/// An attribute in exactly the namespace `namespace`.
pub fn attr_ns<'a>(element: &'a Element, namespace: &str, name: &str) -> Option<&'a str> {
    element.attribute(Some(namespace), name)
}

/// A numeric attribute: `None` where absent, not a number, or not finite.
pub fn attr_num(element: &Element, name: &str) -> Option<f64> {
    attr(element, name).and_then(py_float).filter(|v| v.is_finite())
}

/// The element's text as ElementTree's `.text` holds it: the text before its first child
/// element (comments and processing instructions skipped).
pub fn text(element: &Element) -> String {
    let mut out = String::new();
    for node in element.children() {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Element(_) => break,
            _ => {}
        }
    }
    out
}

/// The rank of the child named `name` in `order` (a schema sequence, each entry the local
/// names of one step: a choice lists several).
fn rank(order: &[&[&str]], name: &str) -> Option<usize> {
    order.iter().position(|step| step.contains(&name))
}

/// `parent` with `inserted` added where `order` puts it: after every sibling ranked at or
/// before it and before the first ranked after it; at the end when `order` does not name it
/// (an extension element). Siblings `order` does not name rank last, as an `extLst` does.
pub fn insert_ordered(parent: &Element, order: &[&[&str]], inserted: Element) -> Element {
    let nodes = parent.children();
    let index = match rank(order, local(&inserted)) {
        Some(own) => nodes
            .iter()
            .position(|node| {
                node.as_element()
                    .is_some_and(|e| rank(order, local(e)).is_none_or(|other| other > own))
            })
            .unwrap_or(nodes.len()),
        None => nodes.len(),
    };
    let node = Node::Element(Arc::new(inserted));
    // `index` is at most the length, where a splice cannot fail; the fallback is never taken.
    let spliced = nodes.splice(index..index, vec![node.clone()]).unwrap_or_else(|| {
        let mut all = nodes.to_vec();
        all.push(node);
        Children::from_vec(all)
    });
    parent.with_children(spliced)
}
