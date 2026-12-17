//! Owns: a redline copy's part made what a copy is ([`hidden`]): hidden (`show="0"`), without
//! its animations (`p:timing`) or the tools' records on it (`UVRT_*` tags, the copy's mark put
//! on after); and a whole copy's text marked ([`with_bodies`]): every text body of its shapes
//! and table cells inserted (a new slide) or struck (a removed one).
//!
//! Must not: list the copy (`slide_list`, `importing`), or diff a changed slide (the
//! [`super::ChangedSlide`] does).

use crate::provenance::tags::without_prefixed;
use crate::SlidesError;
use ooxml_opc::Package;
use ooxml_xml::view::local;
use ooxml_xml::{Children, Element, Node, Tree};
use std::sync::Arc;

/// The prefix of the tools' own tags, which a copy does not carry over.
pub const TOOLS_TAGS: &str = "UVRT_";

/// The part's tree.
fn tree_of(package: &Package, part: &str) -> Result<Tree, SlidesError> {
    package
        .tree(part)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{part} is not XML")))
}

/// `package` with the copy `part` hidden, its `p:timing` gone and its `UVRT_*` tags (its own
/// and its shapes') dropped.
///
/// # Errors
/// A part that is not XML; the package's.
pub fn hidden(package: &Package, part: &str) -> Result<Package, SlidesError> {
    let tree = tree_of(package, part)?;
    let mut root = ooxml_xml::owned::Owned::open(tree.root());
    root.set_attr("show", "0");
    if let Some(at) = root.place("timing") {
        root.remove(at);
    }
    let package = package.with_tree(part, tree.with_root(Arc::new(root.close())))?;
    without_prefixed(&package, part, TOOLS_TAGS)
}

/// `package` with every text body of the copy `part` (`p:txBody`, a table cell's
/// `a:txBody`) as `mark` makes it.
///
/// # Errors
/// A part that is not XML; the package's.
pub fn with_bodies(package: &Package, part: &str, mark: fn(&Element) -> Element) -> Result<Package, SlidesError> {
    let tree = tree_of(package, part)?;
    let root = marked(tree.root(), mark);
    Ok(package.with_tree(part, tree.with_root(Arc::new(root)))?)
}

/// `element` with each text body under it as `mark` makes it.
pub(crate) fn marked(element: &Element, mark: fn(&Element) -> Element) -> Element {
    if local(element) == "txBody" {
        return mark(element);
    }
    if element.child_elements().next().is_none() {
        return element.clone();
    }
    let nodes = element
        .children()
        .iter()
        .map(|node| match node.as_element() {
            Some(inner) => Node::Element(Arc::new(marked(inner, mark))),
            None => node.clone(),
        })
        .collect();
    element.with_children(Children::from_vec(nodes))
}
