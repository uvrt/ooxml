//! Owns: dropping the relationships an edit stopped using and the parts nothing uses any
//! more, as ooxml-edit does (`OpcPackage.release`, `reap`, `remove_part`, `_prune_defaults`,
//! `_remove_keeping_layout`) -- a relationship goes only when no attribute of its part
//! holds its id; a relationships part left empty goes; a part goes with what only it leads
//! to once nothing outside that set relates to it, with its relationships part and its
//! content-type override, and an extension's `Default` once no part has that extension.
//! The one home for every format (Word's edits and a deck's).
//!
//! Package operations on one version: [`Released`] says which parts changed and which went,
//! so the caller writes them where its changes are committed.
//!
//! Must not: decide what an edit removed (the caller names the ids), or know a format's
//! parts.

use crate::content_types::{CONTENT_TYPES_NS, CONTENT_TYPES_PART};
use crate::name::{normalize, rels_for, rels_owner};
use crate::rels::RELS_NS;
use crate::{OpcError, Package};
use ooxml_xml::{Element, Node};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// A package after a release: the version, and the parts it changed or removed.
#[derive(Debug, Clone)]
pub struct Released {
    /// The package as the release left it.
    pub package: Package,
    /// Parts whose content changed (relationships, content types).
    pub changed: BTreeSet<String>,
    /// Parts removed.
    pub removed: BTreeSet<String>,
    /// The parts it asked whether anything still relates to (each part a dropped
    /// relationship led to, and what only those led to): whether one is kept or removed
    /// depends on every relationship to it, so an edit that commits the release has read
    /// which parts relate to each.
    pub unreferenced: BTreeSet<String>,
    /// The parts it read beside: `part` and its relationships, each relationships part that
    /// related to one of [`Released::unreferenced`], and theirs.
    pub read: BTreeSet<String>,
    /// The extensions (lower case) whose `Default` it kept or dropped as some part, or none,
    /// is still named with one: each of a part it removed that has a `Default`, but those of
    /// [`lasting_extensions`]. An edit that commits the release has read which parts are
    /// named with each.
    pub extensions: BTreeSet<String>,
}

/// The extensions (lower case) whose `Default` no release drops: those of the parts no
/// edit removes, the package's relationships part and its start part (`.rels`, and the
/// officeDocument target's, `.xml`). A decision that rests on one of their `Default`s
/// rests on nothing another edit changes.
#[must_use]
pub fn lasting_extensions(package: &Package) -> BTreeSet<String> {
    const START: &str = "/officeDocument";
    let start = package
        .relationships("")
        .ok()
        .and_then(|rels| {
            rels.iter()
                .find(|r| r.rel_type.ends_with(START) && !r.external)
                .and_then(|r| r.target_part.clone())
        })
        .unwrap_or_default();
    [rels_for(""), start].iter().filter_map(|p| extension_of(p)).collect()
}

/// `part`'s extension, lower case (`[Content_Types].xml`'s `Default` matches it so).
#[must_use]
pub fn extension_of(part: &str) -> Option<String> {
    let name = part.rsplit('/').next().unwrap_or(part);
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase())
}

/// Every attribute value in `root` (ooxml-edit's `referenced_values`: what a relationship
/// id is proved unused against).
fn values(root: &Element, out: &mut HashSet<String>) {
    for attribute in root.attributes() {
        out.insert(attribute.value.to_string());
    }
    for child in root.child_elements() {
        values(child, out);
    }
}

/// The values of every attribute of the relationships namespace in `root` (`r:id`,
/// `r:embed`, ...: pptx-agent's `_relationship_references`, what an edit's part refers to).
#[must_use]
pub fn references(root: &Element) -> BTreeSet<String> {
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    fn walk(element: &Element, out: &mut BTreeSet<String>) {
        for attribute in element.attributes() {
            if attribute.name.namespace() == Some(R) {
                out.insert(attribute.value.to_string());
            }
        }
        for child in element.child_elements() {
            walk(child, out);
        }
    }
    let mut out = BTreeSet::new();
    walk(root, &mut out);
    out
}

/// `package` with `part`'s relationships `ids` dropped where nothing in the part uses them,
/// then the parts they led to reaped.
///
/// # Errors
/// When a part is not XML.
pub fn release(package: &Package, part: &str, ids: &[String]) -> Result<Released, OpcError> {
    let part = normalize(part);
    let mut out = Released {
        package: package.clone(),
        changed: BTreeSet::new(),
        removed: BTreeSet::new(),
        unreferenced: BTreeSet::new(),
        read: BTreeSet::from([part.clone(), rels_for(&part)]),
        extensions: BTreeSet::new(),
    };
    let relationships = package.relationships(&part)?;
    let mut wanted: Vec<&String> = Vec::new();
    for id in ids {
        if relationships.get(id).is_some() && !wanted.contains(&id) {
            wanted.push(id);
        }
    }
    if wanted.is_empty() {
        return Ok(out);
    }
    let mut used = HashSet::new();
    if let Some(tree) = package.tree(&part)? {
        values(tree.root(), &mut used);
    }
    let rels = rels_for(&part);
    let mut targets = Vec::new();
    let mut gone: HashSet<&str> = HashSet::new();
    for id in wanted {
        if used.contains(id.as_str()) {
            continue;
        }
        gone.insert(id);
        if let Some(target) = relationships.get(id).and_then(|r| r.target_part.clone()) {
            targets.push(target);
        }
    }
    if gone.is_empty() {
        return Ok(out);
    }
    let tree = package.tree(&rels)?.ok_or_else(|| OpcError::NoPart(rels.clone()))?;
    let root = removed_keeping_layout(tree.root(), |e| {
        is(e, RELS_NS, "Relationship") && attr(e, "Id").is_some_and(|id| gone.contains(id))
    });
    if root.child_elements().any(|e| is(e, RELS_NS, "Relationship")) {
        out.package = out.package.with_tree(&rels, tree.with_root(Arc::new(root)))?;
        out.changed.insert(rels);
    } else {
        // Word writes no empty relationships part
        let current = out.package.clone();
        out.package = remove_part(&current, &rels, &mut out)?;
    }
    reap(&mut out, targets)?;
    Ok(out)
}

/// The parts relationships come from (a relationships part's owner; the package's).
fn owners(package: &Package) -> Vec<String> {
    package.part_names().iter().filter_map(|p| rels_owner(p)).collect()
}

/// Every relationship in the package to `target`, as `(source part, relationship id)` (the
/// package's own: source `""`) -- from any part, reached or not (ooxml-edit's
/// `relationship_sources`).
#[must_use]
pub fn relationship_sources(package: &Package, target: &str) -> Vec<(String, String)> {
    let target = normalize(target);
    let mut out = Vec::new();
    for owner in owners(package) {
        let Ok(rels) = package.relationships(&owner) else {
            continue;
        };
        for rel in rels.iter() {
            if rel.target_part.as_deref() == Some(target.as_str()) {
                out.push((owner.clone(), rel.id.clone()));
            }
        }
    }
    out
}

/// Remove the `candidates` -- and what only they lead to -- that nothing else uses.
fn reap(out: &mut Released, candidates: Vec<String>) -> Result<(), OpcError> {
    let package = out.package.clone();
    let mut doomed: BTreeSet<String> = BTreeSet::new();
    let mut pending: Vec<String> = candidates.iter().map(|c| normalize(c)).collect();
    while let Some(path) = pending.pop() {
        if doomed.contains(&path) || !package.has_part(&path) || path == CONTENT_TYPES_PART {
            continue;
        }
        if let Ok(rels) = package.relationships(&path) {
            pending.extend(rels.iter().filter_map(|r| r.target_part.clone()));
        }
        doomed.insert(path);
    }
    if doomed.is_empty() {
        return Ok(());
    }
    let mut incoming: HashMap<String, HashSet<String>> = doomed.iter().map(|p| (p.clone(), HashSet::new())).collect();
    for owner in owners(&package) {
        let Ok(rels) = package.relationships(&owner) else {
            continue;
        };
        for rel in rels.iter() {
            if let Some(sources) = rel.target_part.as_ref().and_then(|t| incoming.get_mut(t)) {
                sources.insert(owner.clone());
            }
        }
    }
    // what the decision rests on: which parts relate to each candidate (the relationships
    // parts that do, and each candidate's own, read; that no other does, by the candidate)
    for (path, sources) in &incoming {
        out.unreferenced.insert(path.clone());
        out.read.insert(rels_for(path));
        out.read.extend(sources.iter().map(|source| rels_for(source)));
    }
    loop {
        let keep: Vec<String> = doomed
            .iter()
            .filter(|p| {
                incoming
                    .get(*p)
                    .is_some_and(|s| s.iter().any(|source| !doomed.contains(source)))
            })
            .cloned()
            .collect();
        if keep.is_empty() {
            break;
        }
        for path in keep {
            doomed.remove(&path);
        }
    }
    let mut extensions = BTreeSet::new();
    for path in &doomed {
        if out.package.has_part(path) {
            let current = out.package.clone();
            out.package = remove_part(&current, path, out)?;
        }
        extensions.extend(extension_of(path));
    }
    prune_defaults(out, &extensions)
}

/// `package` without `path`, its relationships part and its content-type override.
fn remove_part(package: &Package, path: &str, out: &mut Released) -> Result<Package, OpcError> {
    let mut package = package.clone();
    let rels = rels_for(path);
    if rels != path && package.has_part(&rels) {
        package = remove_part(&package, &rels, out)?;
    }
    package = package.without(path)?;
    out.removed.insert(path.to_owned());
    out.changed.remove(path);
    edit_types(&package, out, |e| {
        is(e, CONTENT_TYPES_NS, "Override") && attr(e, "PartName").is_some_and(|p| normalize(p) == path)
    })
}

/// The `Default` of each of `extensions` no part has any more, removed; each of them with
/// a `Default` (but a lasting one) decided on, in [`Released::extensions`].
fn prune_defaults(out: &mut Released, extensions: &BTreeSet<String>) -> Result<(), OpcError> {
    let lasting = lasting_extensions(&out.package);
    let declared: HashSet<String> = match out.package.tree(CONTENT_TYPES_PART)? {
        Some(tree) => tree
            .root()
            .child_elements()
            .filter(|e| is(e, CONTENT_TYPES_NS, "Default"))
            .filter_map(|e| attr(e, "Extension").map(str::to_lowercase))
            .collect(),
        None => HashSet::new(),
    };
    out.extensions.extend(
        extensions
            .iter()
            .filter(|e| declared.contains(*e) && !lasting.contains(*e))
            .cloned(),
    );
    let in_use: HashSet<String> = out
        .package
        .part_names()
        .iter()
        .filter_map(|p| p.rsplit_once('.').map(|(_, e)| e.to_lowercase()))
        .collect();
    let unused: HashSet<&String> = extensions.iter().filter(|e| !in_use.contains(*e)).collect();
    if unused.is_empty() {
        return Ok(());
    }
    let package = out.package.clone();
    out.package = edit_types(&package, out, |e| {
        is(e, CONTENT_TYPES_NS, "Default") && unused.contains(&attr(e, "Extension").unwrap_or("").to_lowercase())
    })?;
    Ok(())
}

/// The content types without the elements `pick` chooses (each removed keeping the layout).
fn edit_types(package: &Package, out: &mut Released, pick: impl Fn(&Element) -> bool) -> Result<Package, OpcError> {
    let Some(tree) = package.tree(CONTENT_TYPES_PART)? else {
        return Ok(package.clone());
    };
    if !tree.root().child_elements().any(|e| pick(e)) {
        return Ok(package.clone());
    }
    let root = removed_keeping_layout(tree.root(), pick);
    out.changed.insert(CONTENT_TYPES_PART.to_owned());
    package.with_tree(CONTENT_TYPES_PART, tree.with_root(Arc::new(root)))
}

/// Whether `element` is `local` in `namespace`.
fn is(element: &Element, namespace: &str, local: &str) -> bool {
    element.name().namespace() == Some(namespace) && element.name().local() == local
}

/// `element`'s attribute `name` (no namespace).
fn attr<'e>(element: &'e Element, name: &str) -> Option<&'e str> {
    element
        .attributes()
        .iter()
        .find(|a| a.name.namespace().is_none() && a.name.local() == name)
        .map(|a| &*a.value)
}

/// `parent` without the child elements `pick` chooses, each removed as ooxml-edit's
/// `_remove_keeping_layout` removes one, in order: a last child hands its tail (the closing
/// indentation) to the one before; the node goes with its tail (lxml's `remove`).
#[must_use]
pub fn removed_keeping_layout(parent: &Element, pick: impl Fn(&Element) -> bool) -> Element {
    let mut nodes: Vec<Node> = parent.children().to_vec();
    let text_run = |nodes: &[Node], from: usize| {
        (from..nodes.len())
            .find(|&i| !matches!(nodes.get(i), Some(Node::Text(_))))
            .unwrap_or(nodes.len())
    };
    while let Some(at) = nodes.iter().position(|n| n.as_element().is_some_and(|e| pick(e))) {
        let end = text_run(&nodes, at + 1);
        let tail: Vec<Node> = nodes.get(at + 1..end).map(<[Node]>::to_vec).unwrap_or_default();
        let last = end == nodes.len();
        let previous = (0..at).rev().find(|&i| !matches!(nodes.get(i), Some(Node::Text(_))));
        nodes.drain(at..end);
        if let (true, Some(previous)) = (last, previous) {
            // the previous sibling's tail becomes the removed one's
            let until = text_run(&nodes, previous + 1);
            nodes.splice(previous + 1..until, tail);
        }
    }
    parent.with_children(ooxml_xml::Children::from_vec(nodes))
}

#[cfg(test)]
mod tests;
