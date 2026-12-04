//! Owns: adding parts to a package as ooxml-edit's `OpcPackage` adds them -- a free part name
//! ([`unused_name`], `unused_part_name`), a part's content type declared by an `Override`
//! ([`with_override`], `add_part(override=True)`) and a relationship to a part
//! ([`with_relationship`], `add_relationship`: one of that type to that part reused, else the
//! next free `rIdN`), each new element indented like its siblings (`_match_tail`); a part
//! copied beside itself, the parts it relates to shared or copied in turn
//! ([`with_copy_sharing`], `copy_part`; [`with_copy`] shares every one).
//!
//! Must not: know a format's parts or decide which part a document needs.

use crate::content_types::{CONTENT_TYPES_NS, CONTENT_TYPES_PART};
use crate::name::{directory, normalize, rels_for};
use crate::rels::RELS_NS;
use crate::{OpcError, Package, PartVersion, Relationship};
use ooxml_xml::owned::Owned;
use ooxml_xml::{Atom, Attribute, Element, NamespaceDecl, Node, QName, Tree};
use std::collections::HashMap;
use std::sync::Arc;

/// `template` with `{n}` the lowest number from 1 that names no part of `package`.
#[must_use]
pub fn unused_name(package: &Package, template: &str) -> String {
    (1u32..)
        .map(|n| normalize(&template.replace("{n}", &n.to_string())))
        .find(|name| !package.has_part(name))
        .unwrap_or_else(|| normalize(template))
}

/// The naming pattern of a copy beside `path` (ooxml-edit's `numbered_template`):
/// `dir/item3.xml` gives `dir/item{n}.xml`.
#[must_use]
pub fn numbered_template(path: &str) -> String {
    let path = normalize(path);
    let (directory, name) = path.rsplit_once('/').map_or(("", path.as_str()), |(d, n)| (d, n));
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem, Some(extension)),
        None => (name, None),
    };
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let named = match extension {
        Some(extension) => format!("{stem}{{n}}.{extension}"),
        None => format!("{stem}{{n}}"),
    };
    if directory.is_empty() {
        named
    } else {
        format!("{directory}/{named}")
    }
}

/// `package` with a copy of the part `source` beside it, named by [`numbered_template`] with
/// the lowest free number, and the copy's name: its content (a part written as a tree as
/// that tree, any other as its bytes), its `Override` where the source has one, and its relationships part as it is
/// (ooxml-edit's `copy_part` with every target shared: the copy is in the source's
/// directory, so each relative target still reaches the same part).
///
/// # Errors
/// [`OpcError::NoPart`] when the package has no part `source`; when a part is not XML.
pub fn with_copy(package: &Package, source: &str) -> Result<(Package, String), OpcError> {
    with_copy_sharing(package, source, &|_| true)
}

/// `package` with a copy of the part `source` beside it, as [`with_copy`] makes one, and the
/// copy's name; each part it relates to that `share` does not let the copy share (and the
/// package has) copied in turn, the same way, once (ooxml-edit's `copy_part`): the copy's
/// relationship to it re-pointed at that copy, its id kept, so the copied XML needs no
/// rewriting. An external relationship is kept as it is.
///
/// # Errors
/// [`OpcError::NoPart`] when the package has no part `source`; when a part is not XML.
pub fn with_copy_sharing(
    package: &Package,
    source: &str,
    share: &dyn Fn(&Relationship) -> bool,
) -> Result<(Package, String), OpcError> {
    copied(package, &normalize(source), share, &mut HashMap::new())
}

/// [`with_copy_sharing`] of `source`, `mapping` the parts copied so far (source -> copy).
fn copied(
    package: &Package,
    source: &str,
    share: &dyn Fn(&Relationship) -> bool,
    mapping: &mut HashMap<String, String>,
) -> Result<(Package, String), OpcError> {
    let new = unused_name(package, &numbered_template(source));
    mapping.insert(source.to_owned(), new.clone());
    let mut out = match package.part(source) {
        Some(PartVersion::Tree(_) | PartVersion::Unwritten(_)) => match package.tree(source)? {
            Some(tree) => package.with_new_tree(&new, tree),
            None => return Err(OpcError::NoPart(source.to_owned())),
        },
        Some(_) => match package.read(source)? {
            Some(bytes) => package.with_bytes(&new, bytes),
            None => return Err(OpcError::NoPart(source.to_owned())),
        },
        None => return Err(OpcError::NoPart(source.to_owned())),
    };
    if let Some(content_type) = overridden(package, source)? {
        out = with_override(&out, &new, &content_type)?;
    }
    let rels = rels_for(source);
    let Some(bytes) = package.read(&rels)? else {
        return Ok((out, new));
    };
    let mut targets: Vec<(String, String)> = Vec::new();
    for relationship in package.relationships(source)?.iter() {
        let Some(target) = relationship.target_part.as_ref().filter(|_| !relationship.external) else {
            continue;
        };
        let target = match mapping.get(target) {
            Some(copy) => copy.clone(),
            None if share(relationship) || !out.has_part(target) => continue,
            None => {
                let (with_target, copy) = copied(&out, target, share, mapping)?;
                out = with_target;
                copy
            }
        };
        targets.push((relationship.id.clone(), relative_to(&target, directory(&new))));
    }
    let copy_rels = rels_for(&new);
    if targets.is_empty() {
        return Ok((out.with_bytes(&copy_rels, bytes), new));
    }
    let Some(tree) = package.tree(&rels)? else {
        return Err(OpcError::NoPart(rels));
    };
    let mut root = Owned::open(tree.root());
    for (at, _) in root.elements() {
        let Some(node) = root.at(at) else { continue };
        let id = node.attr("Id").map(str::to_owned);
        if let Some((_, target)) = targets.iter().find(|(held, _)| Some(held) == id.as_ref()) {
            node.set_attr("Target", target);
        }
    }
    let tree = tree.with_root(Arc::new(root.close()));
    Ok((out.with_new_tree(&copy_rels, tree), new))
}

/// The content type an `Override` gives `part`, where one does.
fn overridden(package: &Package, part: &str) -> Result<Option<String>, OpcError> {
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Ok(None);
    };
    let wanted = format!("/{part}");
    let found = tree
        .root()
        .child_elements()
        .filter(|e| e.name().local() == "Override" && e.name().namespace() == Some(CONTENT_TYPES_NS))
        .find(|e| {
            e.attributes()
                .iter()
                .any(|a| a.name.local() == "PartName" && normalize(&a.value) == normalize(&wanted))
        })
        .and_then(|e| {
            e.attributes()
                .iter()
                .find(|a| a.name.local() == "ContentType")
                .map(|a| a.value.to_string())
        });
    Ok(found)
}

/// `package` with `part` declared of `content_type` by an `Override` at the end of
/// `[Content_Types].xml`; unchanged where the part has that type already.
///
/// # Errors
/// When the content types are not XML.
pub fn with_override(package: &Package, part: &str, content_type: &str) -> Result<Package, OpcError> {
    let part = normalize(part);
    if package.content_types()?.of(&part) == Some(content_type) {
        return Ok(package.clone());
    }
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Err(OpcError::NoPart(CONTENT_TYPES_PART.to_owned()));
    };
    let node = element(
        tree.root(),
        "Override",
        CONTENT_TYPES_NS,
        &[("PartName", &format!("/{part}")), ("ContentType", content_type)],
    );
    package.with_tree(
        CONTENT_TYPES_PART,
        tree.with_root(Arc::new(appended(tree.root(), node))),
    )
}

/// `package` with a relationship of `rel_type` from `source` to the part `target`, and its
/// id: one of that type to that part reused; else a new one ([`added_relationship`]).
///
/// # Errors
/// When the relationships part is not XML.
pub fn with_relationship(
    package: &Package,
    source: &str,
    rel_type: &str,
    target: &str,
) -> Result<(Package, String), OpcError> {
    let (source, target) = (normalize(source), normalize(target));
    let held = package.relationships(&source)?;
    if let Some(found) = held
        .iter()
        .find(|r| r.rel_type == rel_type && !r.external && r.target_part.as_deref() == Some(target.as_str()))
    {
        return Ok((package.clone(), found.id.clone()));
    }
    let relative = relative_to(&target, directory(&source));
    added_relationship(package, &source, &held, &[("Type", rel_type), ("Target", &relative)])
}

/// `package` with an external relationship of `rel_type` from `source` to `address` (a
/// hyperlink's), and its id: one of that type to that address reused; else a new one
/// (ooxml-edit's `add_external_relationship`).
///
/// # Errors
/// When the relationships part is not XML.
pub fn with_external_relationship(
    package: &Package,
    source: &str,
    rel_type: &str,
    address: &str,
) -> Result<(Package, String), OpcError> {
    let source = normalize(source);
    let held = package.relationships(&source)?;
    if let Some(found) = held
        .iter()
        .find(|r| r.rel_type == rel_type && r.external && r.target == address)
    {
        return Ok((package.clone(), found.id.clone()));
    }
    added_relationship(
        package,
        &source,
        &held,
        &[("Type", rel_type), ("Target", address), ("TargetMode", "External")],
    )
}

/// `package` with a new relationship from `source` (`attributes` after its `Id`), and its id:
/// `rIdN` the first free number from one more than the relationships `source` has (`held`),
/// appended to its relationships part (made when missing), indented as its siblings are.
fn added_relationship(
    package: &Package,
    source: &str,
    held: &crate::rels::Relationships,
    attributes: &[(&str, &str)],
) -> Result<(Package, String), OpcError> {
    let used: Vec<&str> = held.iter().map(|r| r.id.as_str()).collect();
    let mut index = used.len() + 1;
    while used.contains(&format!("rId{index}").as_str()) {
        index += 1;
    }
    let id = format!("rId{index}");
    let rels = rels_for(source);
    let root = match package.tree(&rels)? {
        Some(tree) => Arc::clone(tree.root()),
        None => Arc::new(Element::new(
            Arc::new(QName::new(None, "Relationships", Some(RELS_NS))),
            vec![NamespaceDecl {
                prefix: None,
                uri: Arc::from(RELS_NS),
            }],
            Vec::new(),
            Vec::new(),
        )),
    };
    let mut all: Vec<(&str, &str)> = vec![("Id", &id)];
    all.extend_from_slice(attributes);
    let node = element(&root, "Relationship", RELS_NS, &all);
    let tree = Tree::from_root(Arc::new(appended(&root, node)));
    let made = if package.has_part(&rels) {
        package.with_tree(&rels, tree)?
    } else {
        package.with_new_tree(&rels, tree)
    };
    Ok((made, id))
}

/// `posixpath.relpath(target, base)` for a part name and a directory.
#[must_use]
pub fn relative_to(target: &str, base: &str) -> String {
    let t: Vec<&str> = target.split('/').filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    let common = t.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out: Vec<&str> = vec![".."; b.len() - common];
    out.extend(t.iter().skip(common));
    if out.is_empty() {
        ".".to_owned()
    } else {
        out.join("/")
    }
}

/// A new element `local` in `namespace`, named with the prefix `parent` gives it.
fn element(parent: &Element, local: &str, namespace: &str, attributes: &[(&str, &str)]) -> Element {
    let prefix = (parent.name().namespace() == Some(namespace))
        .then(|| parent.name().prefix())
        .flatten();
    Element::new(
        Arc::new(QName::new(prefix, local, Some(namespace))),
        Vec::new(),
        attributes
            .iter()
            .map(|(name, value)| Attribute {
                name: Arc::new(QName::new(None, name, None)),
                value: Arc::from(*value),
            })
            .collect(),
        Vec::new(),
    )
}

/// `parent` with `child` appended last and indented like its siblings (lxml's `append`, then
/// ooxml-edit's `_match_tail`: where the last element's tail is white space, the new one
/// takes it, and the last one takes the tail of the one before it).
fn appended(parent: &Element, child: Element) -> Element {
    let mut nodes: Vec<Node> = parent.children().to_vec();
    let elements: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_element().is_some())
        .map(|(i, _)| i)
        .collect();
    let tail_of = |nodes: &[Node], at: usize| -> String {
        nodes
            .iter()
            .skip(at + 1)
            .map_while(|n| match n {
                Node::Text(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    };
    let last = elements.last().copied();
    let tail = last.map(|at| tail_of(&nodes, at)).unwrap_or_default();
    let indented = !tail.is_empty() && tail.trim().is_empty();
    nodes.push(Node::Element(Arc::new(child)));
    if let (true, Some(at)) = (indented, last) {
        nodes.push(Node::Text(Atom::from(tail.as_str())));
        if let Some(&before) = elements.iter().rev().nth(1) {
            let between = tail_of(&nodes, before);
            if !between.is_empty() && between.trim().is_empty() {
                // the last element's tail becomes the one between the two before it
                let end = (at + 1..nodes.len())
                    .find(|&i| !matches!(nodes.get(i), Some(Node::Text(_))))
                    .unwrap_or(nodes.len());
                nodes.splice(at + 1..end, [Node::Text(Atom::from(between.as_str()))]);
            }
        }
    }
    parent.with_children(ooxml_xml::Children::from_vec(nodes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_named_like_its_source() {
        assert_eq!(numbered_template("ppt/tags/tag3.xml"), "ppt/tags/tag{n}.xml");
        assert_eq!(numbered_template("/item"), "item{n}");
        assert_eq!(numbered_template("a/b.c/x12y7.xml"), "a/b.c/x12y{n}.xml");
    }

    #[test]
    fn relative_targets() {
        assert_eq!(
            relative_to("ppt/notesSlides/notesSlide1.xml", "ppt/slides"),
            "../notesSlides/notesSlide1.xml"
        );
        assert_eq!(
            relative_to("ppt/theme/theme2.xml", "ppt/notesMasters"),
            "../theme/theme2.xml"
        );
        assert_eq!(relative_to("ppt/slides/slide1.xml", ""), "ppt/slides/slide1.xml");
    }

    #[test]
    fn an_appended_child_is_indented_like_its_siblings() {
        let text = |s: &str| Node::Text(Atom::from(s));
        let leaf = |name: &str| {
            Node::Element(Arc::new(Element::new(
                Arc::new(QName::new(None, name, None)),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            )))
        };
        let parent = Element::new(
            Arc::new(QName::new(None, "root", None)),
            Vec::new(),
            Vec::new(),
            vec![text("\n  "), leaf("a"), text("\n  "), leaf("b"), text("\n")],
        );
        let child = Element::new(
            Arc::new(QName::new(None, "c", None)),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let out = appended(&parent, child);
        let written = String::from_utf8(out.write()).unwrap_or_default();
        assert_eq!(written, "<root>\n  <a/>\n  <b/>\n  <c/>\n</root>");
    }
}
