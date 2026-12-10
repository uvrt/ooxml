//! Owns: adding parts to a package as ooxml-edit's `OpcPackage` adds them -- a free part name
//! ([`unused_name`], `unused_part_name`), a part's content type declared by an `Override`
//! ([`with_override`], `add_part(override=True)`) and a relationship to a part
//! ([`with_relationship`], `add_relationship`: one of that type to that part reused, else the
//! next free `rIdN`), each new element indented like its siblings (`_match_tail`); a part
//! copied beside itself, the parts it relates to shared or copied in turn
//! ([`with_copy_sharing`], `copy_part`; [`with_copy`] shares every one); a new part's type
//! declared as `add_part` declares one ([`with_declared`]: a `Default` for a new extension); a
//! part retyped by its `Override` ([`with_retyped`], `content_types_with`);
//! and a part holding given bytes ([`part_with_bytes`], `find_part_with_bytes`).
//!
//! Must not: know a format's parts or decide which part a document needs.

use crate::content_types::{CONTENT_TYPES_NS, CONTENT_TYPES_PART};
use crate::name::{directory, normalize, rels_for};
use crate::rels::RELS_NS;
use crate::{OpcError, Package, PartVersion, Relationship};
use ooxml_xml::owned::Owned;
use ooxml_xml::{Atom, Attribute, Element, NamespaceDecl, Node, QName, Tree};
use std::collections::{BTreeSet, HashMap};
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
    with_copy_sharing(package, source, &|_| true).map(|copied| (copied.package, copied.part))
}

/// A copy [`with_copy_sharing`] made: the package with it, the copy's name, and the parts it
/// was made from -- each part copied, with its relationships part where it has one -- which
/// an edit that commits the copy has read (another writer's change to one of them since is
/// one the copy would leave out).
#[derive(Clone)]
pub struct Copied {
    /// The package with the copy.
    pub package: Package,
    /// The copy's name.
    pub part: String,
    /// The parts it was made from, with their relationships parts.
    pub read: BTreeSet<String>,
}

/// `package` with a copy of the part `source` beside it, as [`with_copy`] makes one, and the
/// copy's name; each part it relates to that `share` does not let the copy share (and the
/// package has) copied in turn, the same way, once (ooxml-edit's `copy_part`): the copy's
/// relationship to it re-pointed at that copy, its id kept, so the copied XML needs no
/// rewriting. An external relationship is kept as it is. What it was made from is in
/// [`Copied::read`].
///
/// # Errors
/// [`OpcError::NoPart`] when the package has no part `source`; when a part is not XML.
pub fn with_copy_sharing(
    package: &Package,
    source: &str,
    share: &dyn Fn(&Relationship) -> bool,
) -> Result<Copied, OpcError> {
    let mut mapping = HashMap::new();
    let (out, part) = copied(package, &normalize(source), share, &mut mapping)?;
    let read = mapping
        .into_keys()
        .flat_map(|source| {
            let rels = rels_for(&source);
            let related = package.has_part(&rels).then_some(rels);
            std::iter::once(source).chain(related)
        })
        .collect();
    Ok(Copied {
        package: out,
        part,
        read,
    })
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

/// `package` with `part` declared of `content_type` as ooxml-edit's `add_part` declares a
/// new part's type: nothing where its extension's `Default` gives that type (a stale
/// `Override` for the name removed); the name's first `Override` given the type where it has
/// one (any other removed); a `Default` after the last one for an extension that has none;
/// else an `Override` at the end. Each new element indented like its siblings.
///
/// # Errors
/// When the package has no `[Content_Types].xml`, or it is not XML.
pub fn with_declared(package: &Package, part: &str, content_type: &str) -> Result<Package, OpcError> {
    let part = normalize(part);
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Err(OpcError::NoPart(CONTENT_TYPES_PART.to_owned()));
    };
    let root = tree.root();
    // `path.rsplit(".", 1)[-1].lower() if "." in path else ""`
    let extension = part.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    let is = |e: &Element, local: &str| e.name().is(Some(CONTENT_TYPES_NS), local);
    let named = |e: &Element| is(e, "Override") && normalize(e.attribute(None, "PartName").unwrap_or_default()) == part;
    let of_extension = |e: &Element| {
        is(e, "Default") && e.attribute(None, "Extension").unwrap_or_default().to_lowercase() == extension
    };
    // `_default_type` reads the first `Default` of the extension; `content_type` the last
    let first_default = root.child_elements().find(|e| of_extension(e));
    let overrides: Vec<usize> = root
        .children()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_element().is_some_and(|e| named(e)))
        .map(|(i, _)| i)
        .collect();
    if first_default.and_then(|e| e.attribute(None, "ContentType")) == Some(content_type) {
        if overrides.is_empty() {
            return Ok(package.clone());
        }
        let root = removed(root, &overrides);
        return package.with_tree(CONTENT_TYPES_PART, tree.with_root(Arc::new(root)));
    }
    if package.content_types()?.of(&part) == Some(content_type) {
        return Ok(package.clone());
    }
    let root = if let Some((&first, rest)) = overrides.split_first() {
        let mut nodes: Vec<Node> = root.children().to_vec();
        if let Some(Node::Element(e)) = nodes.get(first) {
            let mut changed = Owned::open(e);
            changed.set_attr("ContentType", content_type);
            if let Some(slot) = nodes.get_mut(first) {
                *slot = Node::Element(Arc::new(changed.close()));
            }
        }
        removed(&root.with_children(ooxml_xml::Children::from_vec(nodes)), rest)
    } else if !extension.is_empty() && first_default.is_none() {
        let node = element(
            root,
            "Default",
            CONTENT_TYPES_NS,
            &[("Extension", &extension), ("ContentType", content_type)],
        );
        let last = root
            .children()
            .iter()
            .enumerate()
            .filter(|(_, n)| n.as_element().is_some_and(|e| is(e, "Default")))
            .map(|(i, _)| i)
            .last();
        match last {
            Some(at) => inserted_after(root, at, node),
            None => inserted_first(root, node),
        }
    } else {
        let node = element(
            root,
            "Override",
            CONTENT_TYPES_NS,
            &[("PartName", &format!("/{part}")), ("ContentType", content_type)],
        );
        appended(root, node)
    };
    package.with_tree(CONTENT_TYPES_PART, tree.with_root(Arc::new(root)))
}

/// `package` with `part` retyped as `content_type` as ooxml-edit's `content_types_with` leaves
/// the content types (`declare_content_type(..., override=True)`): the part's first
/// `Override` given the type (any second one removed), else a new `Override` at the end --
/// never a `Default`, which other parts share. Unchanged where its first `Override` names
/// the type already. A part retyped is written as `content_types_with` writes it, as Office
/// writes that part: [`OFFICE_CONTENT_TYPES_DECLARATION`], then the root element.
///
/// # Errors
/// When the package has no `[Content_Types].xml`, or it is not XML.
pub fn with_retyped(package: &Package, part: &str, content_type: &str) -> Result<Package, OpcError> {
    let part = normalize(part);
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Err(OpcError::NoPart(CONTENT_TYPES_PART.to_owned()));
    };
    let root = tree.root();
    let named = |e: &Element| {
        e.name().is(Some(CONTENT_TYPES_NS), "Override")
            && normalize(e.attribute(None, "PartName").unwrap_or_default()) == part
    };
    let overrides: Vec<usize> = root
        .children()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_element().is_some_and(|e| named(e)))
        .map(|(i, _)| i)
        .collect();
    let Some((&first, rest)) = overrides.split_first() else {
        let node = element(
            root,
            "Override",
            CONTENT_TYPES_NS,
            &[("PartName", &format!("/{part}")), ("ContentType", content_type)],
        );
        return Ok(with_office_types(package, &appended(root, node)));
    };
    let mut nodes: Vec<Node> = root.children().to_vec();
    if let Some(Node::Element(e)) = nodes.get(first) {
        if e.attribute(None, "ContentType") == Some(content_type) && rest.is_empty() {
            return Ok(package.clone());
        }
        let mut changed = Owned::open(e);
        changed.set_attr("ContentType", content_type);
        if let Some(slot) = nodes.get_mut(first) {
            *slot = Node::Element(Arc::new(changed.close()));
        }
    }
    let root = removed(&root.with_children(ooxml_xml::Children::from_vec(nodes)), rest);
    Ok(with_office_types(package, &root))
}

/// The declaration ooxml-edit's `content_types_with` writes before a retyped
/// `[Content_Types].xml` (`CONTENT_TYPES_DECLARATION`), as Office writes that part.
pub const OFFICE_CONTENT_TYPES_DECLARATION: &[u8] =
    b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";

/// `package` with `[Content_Types].xml` as `root` written by `content_types_with`: Office's
/// declaration, then the element (lxml's `tostring(root, encoding="UTF-8")`).
fn with_office_types(package: &Package, root: &Element) -> Package {
    let mut bytes = OFFICE_CONTENT_TYPES_DECLARATION.to_vec();
    bytes.extend_from_slice(&root.write());
    package.with_bytes(CONTENT_TYPES_PART, Arc::from(bytes))
}

/// ooxml-edit's `find_part_with_bytes`: the first part below `folder` (archive order) holding
/// exactly `data`; a part held as a tree (written by an edit) is not one (sizes are compared
/// before any bytes are read).
///
/// # Errors
/// When a part cannot be read.
pub fn part_with_bytes(package: &Package, data: &[u8], folder: &str) -> Result<Option<String>, OpcError> {
    let prefix = format!("{}/", normalize(folder).trim_end_matches('/'));
    let size = u64::try_from(data.len()).ok();
    for name in package.part_names() {
        if !name.starts_with(&prefix) || package.size(&name) != size {
            continue;
        }
        if package.read(&name)?.is_some_and(|bytes| *bytes == *data) {
            return Ok(Some(name));
        }
    }
    Ok(None)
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

/// The text nodes after the element at `at`: its tail.
fn tail_after(nodes: &[Node], at: usize) -> String {
    nodes
        .iter()
        .skip(at + 1)
        .map_while(|n| match n {
            Node::Text(text) => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

/// `parent` with `child` after the element at `at` (lxml's `addnext`, which leaves that
/// element's tail before the new one), then indented like it (ooxml-edit's `_match_tail`
/// for a child that is not the last: it takes the previous one's white-space tail).
fn inserted_after(parent: &Element, at: usize, child: Element) -> Element {
    let mut nodes: Vec<Node> = parent.children().to_vec();
    let tail = tail_after(&nodes, at);
    let end = at
        + 1
        + nodes
            .iter()
            .skip(at + 1)
            .take_while(|n| matches!(n, Node::Text(_)))
            .count();
    let mut added = vec![Node::Element(Arc::new(child))];
    let last = !nodes.iter().skip(end).any(|n| n.as_element().is_some());
    if !tail.is_empty() && tail.trim().is_empty() {
        if last {
            // the new element is the last: as `appended` indents one
            return appended(
                parent,
                match added.pop() {
                    Some(Node::Element(e)) => Arc::unwrap_or_clone(e),
                    _ => return parent.clone(),
                },
            );
        }
        added.push(Node::Text(Atom::from(tail.as_str())));
    }
    nodes.splice(end..end, added);
    parent.with_children(ooxml_xml::Children::from_vec(nodes))
}

/// `parent` with `child` first (lxml's `insert(0, ...)`: no indentation of its own).
fn inserted_first(parent: &Element, child: Element) -> Element {
    let mut nodes: Vec<Node> = parent.children().to_vec();
    let at = nodes
        .iter()
        .position(|n| n.as_element().is_some())
        .unwrap_or(nodes.len());
    nodes.insert(at, Node::Element(Arc::new(child)));
    parent.with_children(ooxml_xml::Children::from_vec(nodes))
}

/// `parent` without the elements at `at` (ooxml-edit's `_remove_keeping_layout`: the last
/// child's tail, the parent's closing indentation, handed to the one before; an element's own
/// tail gone with it).
fn removed(parent: &Element, at: &[usize]) -> Element {
    let mut nodes: Vec<Node> = parent.children().to_vec();
    for &index in at.iter().rev() {
        let tail = tail_after(&nodes, index);
        let end = index
            + 1
            + nodes
                .iter()
                .skip(index + 1)
                .take_while(|n| matches!(n, Node::Text(_)))
                .count();
        let last = !nodes.iter().skip(end).any(|n| n.as_element().is_some());
        let previous = nodes.iter().take(index).rposition(|n| n.as_element().is_some());
        nodes.drain(index..end);
        if let (true, Some(before)) = (last, previous) {
            let after = before + 1;
            let stop = after
                + nodes
                    .iter()
                    .skip(after)
                    .take_while(|n| matches!(n, Node::Text(_)))
                    .count();
            nodes.splice(
                after..stop,
                (!tail.is_empty()).then(|| Node::Text(Atom::from(tail.as_str()))),
            );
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

    /// A package of `types` and a PNG and a GIF under `ppt/media`.
    #[allow(clippy::unwrap_used)]
    fn media(types: &str) -> Package {
        use ooxml_zip::{Method, NewEntry, Writer};
        let mut w = Writer::new();
        for (name, data) in [
            ("[Content_Types].xml", types.as_bytes()),
            ("ppt/media/image1.png", b"\x89PNG one".as_slice()),
            ("ppt/media/image2.gif", b"GIF89a two".as_slice()),
        ] {
            let entry = NewEntry {
                name: name.into(),
                method: Method::Deflated,
                dos_time: 0,
                dos_date: 0x21,
                external_attr: 0,
                create_system: 0,
            };
            w.add(&entry, data).unwrap();
        }
        Package::open(Arc::from(w.finish(b"").unwrap()), &crate::Limits::default()).unwrap()
    }

    /// The content types as written.
    #[allow(clippy::unwrap_used)]
    fn types(package: &Package) -> String {
        let written = String::from_utf8(package.tree(CONTENT_TYPES_PART).unwrap().unwrap().write()).unwrap();
        written[written.find("<Types").unwrap()..].to_owned()
    }

    const NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_type_is_declared_as_ooxml_edit_declares_it() {
        let deck = media(&format!(
            "<Types xmlns=\"{NS}\">\n  <Default Extension=\"png\" ContentType=\"image/png\"/>\n  <Override PartName=\"/x.xml\" ContentType=\"a/b\"/>\n</Types>"
        ));
        // the extension's Default says it already: nothing
        let same = with_declared(&deck, "ppt/media/image9.png", "image/png").unwrap();
        assert_eq!(types(&same), types(&deck));
        // a new extension: a Default after the last one, indented like it
        let svg = with_declared(&deck, "ppt/media/image1.svg", "image/svg+xml").unwrap();
        assert_eq!(
            types(&svg),
            format!("<Types xmlns=\"{NS}\">\n  <Default Extension=\"png\" ContentType=\"image/png\"/>\n  <Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>\n  <Override PartName=\"/x.xml\" ContentType=\"a/b\"/>\n</Types>")
        );
        // an extension whose Default says otherwise: an Override, last
        let other = with_declared(&deck, "ppt/media/odd.png", "image/x-odd").unwrap();
        assert!(types(&other)
            .ends_with("<Override PartName=\"/ppt/media/odd.png\" ContentType=\"image/x-odd\"/>\n</Types>"));
        // a part's Override changed in place
        let changed = with_declared(&deck, "x.xml", "c/d").unwrap();
        assert!(types(&changed).contains("<Override PartName=\"/x.xml\" ContentType=\"c/d\"/>"));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_part_is_retyped_by_its_first_override_and_never_by_a_default() {
        let deck = media(&format!(
            "<Types xmlns=\"{NS}\">\n  <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n  <Override PartName=\"/x.xml\" ContentType=\"a/b\"/>\n  <Override PartName=\"/x.xml\" ContentType=\"a/c\"/>\n</Types>"
        ));
        // the first Override given the type, the second removed, the layout kept
        let changed = with_retyped(&deck, "x.xml", "c/d").unwrap();
        assert_eq!(
            types(&changed),
            format!("<Types xmlns=\"{NS}\">\n  <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n  <Override PartName=\"/x.xml\" ContentType=\"c/d\"/>\n</Types>")
        );
        assert_eq!(
            types(&with_retyped(&changed, "/x.xml", "c/d").unwrap()),
            types(&changed)
        );
        // a part with no Override gets one at the end, though the Default would say the type
        let added = with_retyped(&deck, "y.xml", "application/xml").unwrap();
        assert!(types(&added).ends_with("<Override PartName=\"/y.xml\" ContentType=\"application/xml\"/>\n</Types>"));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_retyped_part_is_written_with_offices_declaration_as_content_types_with_writes_it() {
        let deck = media(&format!(
            "<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<Types xmlns=\"{NS}\"><Override PartName=\"/x.xml\" ContentType=\"a/b\"/></Types>"
        ));
        let want = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Types xmlns=\"{NS}\"><Override PartName=\"/x.xml\" ContentType=\"c/d\"/></Types>"
        );
        let saved = |p: &Package| p.read(CONTENT_TYPES_PART).unwrap().unwrap().to_vec();
        assert_eq!(saved(&with_retyped(&deck, "x.xml", "c/d").unwrap()), want.as_bytes());
        // an Override added is written so too
        let added = String::from_utf8(saved(&with_retyped(&deck, "y.xml", "e/f").unwrap())).unwrap();
        assert!(added.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Types"));
        // unchanged where the type is already the part's: the bytes as they were
        assert_eq!(saved(&with_retyped(&deck, "x.xml", "a/b").unwrap()), saved(&deck));
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_part_is_found_by_its_bytes_below_a_folder() {
        let deck = media(&format!("<Types xmlns=\"{NS}\"/>"));
        assert_eq!(
            part_with_bytes(&deck, b"GIF89a two", "ppt/media").unwrap().as_deref(),
            Some("ppt/media/image2.gif")
        );
        assert_eq!(part_with_bytes(&deck, b"GIF89a two", "ppt/slides").unwrap(), None);
        assert_eq!(part_with_bytes(&deck, b"GIF89a tw", "ppt/media").unwrap(), None);
    }
}
